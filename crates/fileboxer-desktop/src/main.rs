//! Starts the desktop application.

// Without this, Windows would open a console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{path::PathBuf, rc::Rc};

use fileboxer_desktop::{
    application::Application,
    commands,
    dialogs::ErrorReportDialog,
    services::Services,
    settings::Settings,
    texts, unexpected,
    views::{self, Assets, MainView, WindowDialogs},
};
use futures_channel::mpsc;
use futures_util::StreamExt as _;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, WindowBounds, WindowDecorations, WindowOptions, component::TitleBar, px, size,
};

/// Identifies the application in the desktop. The packages use the same.
const APP_ID: &str = "io.github.emilio_simoes.FileBoxer";

fn main() {
    unexpected::watch();
    let (sender, mut requests) = mpsc::unbounded();
    let application = gpui_kit::application().with_assets(Assets);
    // macOS does not use arguments to say which files to open, and may ask for more while the application is running.
    application.on_open_urls(move |urls| {
        let _ = sender.unbounded_send(urls);
    });
    application.run(move |cx| {
        gpui_kit::init(cx);
        views::apply_theme(None, cx);
        commands::bind_keys(cx);

        let dialogs = Rc::new(WindowDialogs::default());
        let settings = Settings::default_folder().join("settings.json");
        let services =
            Services::new(Rc::new(dialogs.clone()), settings, fileboxer_shell::file_association().into(), cx);
        texts::set_language(services.settings.read(cx).current().language);
        let model = cx.new(|cx| Application::new(services, cx));

        cx.spawn(async move |cx| {
            let opening = cx.update(|cx| open_window(model.clone(), dialogs, cx));
            if let Err(error) = opening.await {
                eprintln!("FileBoxer cannot open its window: {error:#}");
                std::process::exit(1);
            }
            let arguments = std::env::args_os().skip(1).filter(|argument| !argument.to_string_lossy().starts_with('-'));
            let files: Vec<_> = arguments.map(PathBuf::from).collect();
            model.update(cx, |model, cx| model.request(files, cx)).await;
            if let Some(error) = unexpected::take() {
                let services = model.read_with(cx, |model, _| model.services().clone());
                ErrorReportDialog::offer(error, &services, cx).await;
            }
            while let Some(urls) = requests.next().await {
                let files = urls.iter().filter_map(|url| file_of(url));
                model.update(cx, |model, cx| model.request(files, cx)).await;
            }
        })
        .detach();
    });
}

fn open_window(
    model: Entity<Application>,
    dialogs: Rc<WindowDialogs>,
    cx: &mut App,
) -> gpui_kit::Task<gpui_kit::Result<()>> {
    let settings = model.read(cx).settings(cx);
    let size = size(px(settings.window_width), px(settings.window_height)).max(&views::MINIMUM_SIZE);
    let bounds = Bounds::centered(None, size, cx);
    let options = WindowOptions {
        window_bounds: Some(if settings.is_window_maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        }),
        window_min_size: Some(views::MINIMUM_SIZE),
        app_id: Some(APP_ID.into()),
        // The title bar has the menus, so on Linux the desktop must not add another one.
        window_decorations: Some(WindowDecorations::Client),
        ..TitleBar::window_options()
    };
    let opening = gpui_kit::open_window(options, cx, move |window, cx| {
        dialogs.attach(window.window_handle());
        views::apply_theme(Some(window), cx);
        cx.new(|cx| MainView::new(model, window, cx))
    });
    cx.spawn(async move |cx| {
        opening.await?;
        cx.update(|cx| cx.activate(true));
        Ok(())
    })
}

/// The path of an address such as `file:///home/user/My%20disk.fbox`.
fn file_of(url: &str) -> Option<PathBuf> {
    let path = url.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let [first, others @ ..] = rest {
        let code = others.get(..2).and_then(|code| u8::from_str_radix(std::str::from_utf8(code).ok()?, 16).ok());
        match code.filter(|_| *first == b'%') {
            Some(byte) => {
                bytes.push(byte);
                rest = &others[2..];
            }
            None => {
                bytes.push(*first);
                rest = others;
            }
        }
    }
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_files_become_paths() {
        assert_eq!(file_of("file:///home/user/My%20disk.fbox"), Some(PathBuf::from("/home/user/My disk.fbox")));
        assert_eq!(file_of("file:///100%.fbox"), Some(PathBuf::from("/100%.fbox")));
        assert_eq!(file_of("https://example.com"), None);
    }
}
