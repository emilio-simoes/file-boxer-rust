use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{Error, Result};

/// Stops a long operation from another thread. Its clones are the same token.
///
/// The operation returns [`Error::Cancelled`] and leaves the disk as it was.
#[derive(Clone, Debug, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    /// Creates a token that was not cancelled.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks the operations that use the token to stop.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether [`cancel`](Self::cancel) was called.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// How far an operation is.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Progress {
    /// The path of what is being processed.
    pub current_item: String,
    /// The number of files that are done.
    pub completed_items: usize,
    /// The number of files.
    pub total_items: usize,
    /// The number of bytes that are done.
    pub completed_bytes: u64,
    /// The number of bytes.
    pub total_bytes: u64,
}

impl Progress {
    /// Describes how far an operation is by the bytes that are done.
    #[must_use]
    pub fn of_bytes(current_item: impl Into<String>, completed_bytes: u64, total_bytes: u64) -> Self {
        Self { current_item: current_item.into(), completed_items: 0, total_items: 0, completed_bytes, total_bytes }
    }

    /// The part that is done, from 0 to 1.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn fraction(&self) -> f64 {
        if self.total_bytes > 0 {
            (self.completed_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0)
        } else if self.total_items > 0 {
            (self.completed_items as f64 / self.total_items as f64).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
}

type ProgressListener<'a> = Box<dyn FnMut(&Progress) + 'a>;

/// Follows a long operation: receives its progress and can cancel it. Both are optional.
///
/// The disk is locked while the operation runs, so the function that receives the progress must not use the same disk.
///
/// ```
/// use fileboxer::{CancellationToken, Monitor};
///
/// let token = CancellationToken::new();
/// let mut monitor = Monitor::new()
///     .on_progress(|progress| println!("{:.0} %", progress.fraction() * 100.0))
///     .cancel_with(&token);
/// # let _ = &mut monitor;
/// ```
#[derive(Default)]
pub struct Monitor<'a> {
    progress: Option<ProgressListener<'a>>,
    cancellation: CancellationToken,
}

impl<'a> Monitor<'a> {
    /// Creates a monitor that does nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Calls a function each time there is progress: at the start and end of each file, and at each megabyte.
    #[must_use]
    pub fn on_progress(mut self, function: impl FnMut(&Progress) + 'a) -> Self {
        self.progress = Some(Box::new(function));
        self
    }

    /// Makes it possible to cancel the operation.
    #[must_use]
    pub fn cancel_with(mut self, token: &CancellationToken) -> Self {
        self.cancellation = token.clone();
        self
    }

    /// Fails if the operation was cancelled. Operations made of several others can use it between them.
    ///
    /// # Errors
    /// [`Error::Cancelled`] if it was.
    pub fn check(&self) -> Result<()> {
        if self.cancellation.is_cancelled() { Err(Error::Cancelled) } else { Ok(()) }
    }

    /// Reports the progress of an operation made of several others.
    pub fn report(&mut self, progress: &Progress) {
        if let Some(function) = &mut self.progress {
            function(progress);
        }
    }
}

impl fmt::Debug for Monitor<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Monitor").field("cancellation", &self.cancellation).finish_non_exhaustive()
    }
}

/// Counts what is done and reports it, but not too often.
pub(crate) struct Tracker<'m, 'a> {
    monitor: &'m mut Monitor<'a>,
    progress: Progress,
    last_report: u64,
}

impl<'m, 'a> Tracker<'m, 'a> {
    const INTERVAL: u64 = 1024 * 1024;

    pub fn new(monitor: &'m mut Monitor<'a>, total_items: usize, total_bytes: u64) -> Self {
        let progress =
            Progress { current_item: String::new(), completed_items: 0, total_items, completed_bytes: 0, total_bytes };
        Self { monitor, progress, last_report: 0 }
    }

    pub fn check(&self) -> Result<()> {
        self.monitor.check()
    }

    pub fn start(&mut self, item: impl Into<String>) {
        self.progress.current_item = item.into();
        self.report();
    }

    pub fn advance(&mut self, bytes: u64) {
        self.progress.completed_bytes += bytes;
        if self.progress.completed_bytes - self.last_report >= Self::INTERVAL {
            self.report();
        }
    }

    pub fn complete(&mut self) {
        self.progress.completed_items += 1;
        self.report();
    }

    fn report(&mut self) {
        self.last_report = self.progress.completed_bytes;
        self.monitor.report(&self.progress);
    }
}
