//! Runs long operations without stopping the interface.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use fileboxer::{CancellationToken, Error, Monitor};
use futures_channel::oneshot;
use futures_util::future::{Either, select};
use gpui_kit::{AppContext as _, AsyncApp, Context, Entity};

use crate::{
    dialogs::ErrorReportDialog,
    errors::describe,
    services::Services,
    texts::{tr, tr_with},
    unexpected::{self, UnexpectedError},
};

const REPORT_INTERVAL: Duration = Duration::from_millis(50);

/// An operation in progress.
pub struct Running {
    /// What it does.
    pub description: String,
    /// What it is working on.
    pub current_item: String,
    /// How much is done, from 0 to 100.
    pub percentage: f32,
    cancellation: CancellationToken,
}

/// Runs one operation at a time.
pub struct Operations {
    services: Services,
    running: Option<Running>,
    waiting: Vec<oneshot::Sender<()>>,
}

enum Failure {
    Error(Error),
    Unexpected,
}

impl Operations {
    /// Creates a runner that is not running anything.
    pub fn new(services: Services) -> Self {
        Self { services, running: None, waiting: Vec::new() }
    }

    /// The operation in progress.
    pub fn running(&self) -> Option<&Running> {
        self.running.as_ref()
    }

    /// Whether there is an operation in progress.
    pub fn is_busy(&self) -> bool {
        self.running.is_some()
    }

    /// Asks the operation in progress to stop.
    pub fn cancel(&self) {
        if let Some(running) = &self.running {
            running.cancellation.cancel();
        }
    }

    /// Stops the operation in progress and waits for its end.
    pub async fn stop(this: &Entity<Self>, cx: &mut AsyncApp) {
        let end = this.update(cx, |this, _| {
            this.running.as_ref().map(|running| {
                running.cancellation.cancel();
                let (sender, receiver) = oneshot::channel();
                this.waiting.push(sender);
                receiver
            })
        });
        if let Some(end) = end {
            let _ = end.await;
        }
    }

    /// Runs an operation, and shows its error if it fails. Nothing is returned if it fails or is cancelled.
    pub async fn run<T: Send + 'static>(
        this: &Entity<Self>,
        description: &str,
        operation: impl FnOnce(&mut Monitor<'_>) -> Result<T, Error> + Send + 'static,
        cx: &mut AsyncApp,
    ) -> Option<T> {
        match Self::execute(this, description, operation, cx).await {
            Ok(value) => Some(value),
            Err(failure) => {
                Self::explain(this, description, failure, cx).await;
                None
            }
        }
    }

    /// Runs an operation that must not replace anything without asking. If the user agrees, it runs again with `true`.
    pub async fn run_with_confirmation(
        this: &Entity<Self>,
        description: &str,
        operation: impl Fn(bool, &mut Monitor<'_>) -> Result<(), Error> + Send + Sync + 'static,
        cx: &mut AsyncApp,
    ) -> bool {
        let operation = Arc::new(operation);
        let first = operation.clone();
        let conflict = match Self::execute(this, description, move |monitor| first(false, monitor), cx).await {
            Ok(()) => return true,
            Err(Failure::Error(error @ (Error::AlreadyExists(_) | Error::HostFileExists(_) | Error::ReadOnly(_)))) => {
                error
            }
            Err(failure) => {
                Self::explain(this, description, failure, cx).await;
                return false;
            }
        };

        let question =
            if matches!(conflict, Error::ReadOnly(_)) { tr("ConfirmReadOnly") } else { tr("ConfirmReplace") };
        let services = this.read_with(cx, |this, _| this.services.clone());
        services.confirm(description, format!("{} {question}", describe(&conflict)), cx).await
            && Self::run(this, description, move |monitor| operation(true, monitor), cx).await.is_some()
    }

    async fn explain(this: &Entity<Self>, description: &str, failure: Failure, cx: &mut AsyncApp) {
        let services = this.read_with(cx, |this, _| this.services.clone());
        match failure {
            Failure::Error(Error::Cancelled) => {
                let message = tr_with("OperationCancelled", &[&description]);
                services.log.update(cx, |log, cx| log.add(message, cx));
            }
            Failure::Error(error) => services.error(&error, cx).await,
            Failure::Unexpected => {
                if let Some(error) = unexpected::take() {
                    ErrorReportDialog::offer(error, &services, cx).await;
                }
            }
        }
    }

    async fn execute<T: Send + 'static>(
        this: &Entity<Self>,
        description: &str,
        operation: impl FnOnce(&mut Monitor<'_>) -> Result<T, Error> + Send + 'static,
        cx: &mut AsyncApp,
    ) -> Result<T, Failure> {
        let cancellation = CancellationToken::new();
        let is_free = this.update(cx, |this, cx| {
            if this.is_busy() {
                return false;
            }
            this.running = Some(Running {
                description: description.to_owned(),
                current_item: String::new(),
                percentage: 0.0,
                cancellation: cancellation.clone(),
            });
            this.services.log.update(cx, |log, cx| log.add(description, cx));
            cx.notify();
            true
        });
        if !is_free {
            return Err(Failure::Error(Error::InvalidOperation("Another operation is in progress.".into())));
        }

        let latest = Arc::new(Mutex::new(None));
        let reports = latest.clone();
        let mut task = Box::pin(cx.background_executor().spawn(async move {
            let mut last_report: Option<Instant> = None;
            let mut monitor = Monitor::new()
                .on_progress(|progress| {
                    if last_report.is_none_or(|last| last.elapsed() >= REPORT_INTERVAL) {
                        last_report = Some(Instant::now());
                        let report = (progress.current_item.clone(), progress.fraction());
                        *reports.lock().expect("no report fails") = Some(report);
                    }
                })
                .cancel_with(&cancellation);
            catch_unwind(AssertUnwindSafe(|| operation(&mut monitor)))
        }));
        let result = loop {
            let timer = cx.background_executor().timer(REPORT_INTERVAL);
            match select(task, Box::pin(timer)).await {
                Either::Left((result, _)) => break result,
                Either::Right(((), unfinished)) => task = unfinished,
            }
            let report = latest.lock().expect("no report fails").take();
            if let Some((item, fraction)) = report {
                this.update(cx, |this, cx| {
                    if let Some(running) = &mut this.running {
                        running.current_item = item;
                        running.percentage = (fraction * 100.0) as f32;
                        cx.notify();
                    }
                });
            }
        };
        this.update(cx, |this, cx| this.finish(cx));
        match result {
            Ok(result) => result.map_err(Failure::Error),
            Err(_) => Err(Failure::Unexpected),
        }
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.running = None;
        for waiting in self.waiting.drain(..) {
            let _ = waiting.send(());
        }
        cx.notify();
    }
}

impl ErrorReportDialog {
    /// Shows the dialog for an unexpected error, unless the user does not want reports.
    pub async fn offer(error: UnexpectedError, services: &Services, cx: &mut AsyncApp) {
        services.log.update(cx, |log, cx| log.add(&error.details, cx));
        let settings = services.settings.clone();
        let (is_wanted, folder) = settings
            .read_with(cx, |store, _| (store.current().offer_error_reports, store.current().log_folder.clone()));
        if !is_wanted {
            return;
        }
        let dialog = cx.new(|_| Self::new(error, folder));
        services.show(dialog.clone(), cx).await;
        if dialog.read_with(cx, |dialog, _| dialog.do_not_ask_again) {
            settings.update(cx, |store, cx| store.update(|settings| settings.offer_error_reports = false, cx));
        }
    }
}
