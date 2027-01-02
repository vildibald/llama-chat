//! The window with the page of the server, and what this page may do.

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

use anyhow::Result;
use tauri::{
    AppHandle, Manager as _, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry,
    ipc::CapabilityBuilder,
    menu::MenuItem,
    webview::{DownloadEvent, NewWindowResponse},
};
use tauri_plugin_notification::NotificationExt as _;
use tauri_plugin_opener::OpenerExt as _;
use url::Url;

use crate::{in_background, local::Local};

pub const MAIN: &str = "main";
/// The button that takes the control back from a model, on Windows and macOS.
#[cfg(not(target_os = "linux"))]
pub const STOP: &str = "stop";
/// What the page of the server may call.
const PERMISSIONS: [&str; 10] = [
    "allow-state",
    "allow-pair",
    "allow-add-server",
    "allow-remove-server",
    "allow-set-disabled",
    "allow-login",
    "allow-change-server",
    "allow-close-window",
    "allow-set-control",
    "allow-show-window",
];
/// As if the page was left, so it says whether something would be lost.
const ASK_TO_CLOSE: &str = "window.__TAURI__.core.invoke('close_window', { lost: \
                            !window.dispatchEvent(new Event('beforeunload', { cancelable: true })) })";

/// In the menu of the tray.
pub struct StopItem(pub MenuItem<Wry>);

/// Whether the page was asked already. If it does not answer, the second try closes the window.
static IS_CLOSING: AtomicBool = AtomicBool::new(false);
static VIEWS: AtomicU32 = AtomicU32::new(0);
/// Only once for each start.
static GRANTED: Mutex<Option<String>> = Mutex::new(None);

/// Lets the page of this server, and no other, call the commands. Only in the main window.
pub fn grant(app: &AppHandle, server: &Url) -> Result<()> {
    let origin = server.origin().ascii_serialization();
    let mut granted = GRANTED.lock().unwrap_or_else(PoisonError::into_inner);
    if granted.as_ref() != Some(&origin) {
        app.add_capability(capability(&origin))?;
        *granted = Some(origin);
    }
    drop(granted);
    Ok(())
}

fn capability(origin: &str) -> CapabilityBuilder {
    let capability = CapabilityBuilder::new("server")
        .local(false)
        .window(MAIN)
        .remote(format!("{origin}/*"));
    PERMISSIONS
        .iter()
        .fold(capability, |all, one| all.permission(*one))
}

/// Opens the window, or brings it to the front.
pub fn show(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        in_background(&handle, false);
        if let Some(window) = handle.get_webview_window(MAIN) {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
            return;
        }
        if let Err(error) = open(&handle) {
            eprintln!("cannot open the window: {error:#}");
        }
    });
}

fn open(app: &AppHandle) -> Result<()> {
    IS_CLOSING.store(false, Ordering::Relaxed);
    // It goes on to the server.
    let start = WebviewUrl::App("index.html".into());
    let window = prepare(app, MAIN, start)
        .inner_size(1200.0, 850.0)
        .min_inner_size(360.0, 480.0)
        .build()?;
    let handle = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event
            && is_server(&handle)
            && !IS_CLOSING.swap(true, Ordering::Relaxed)
        {
            api.prevent_close();
            if handle.eval(ASK_TO_CLOSE).is_err() {
                let _ = handle.destroy();
            }
        }
    });
    Ok(())
}

/// Whether the menu in the tray can take the control back from a model.
pub fn show_stop(app: &AppHandle, is_possible: bool) {
    if let Some(item) = app.try_state::<StopItem>() {
        let _ = item.0.set_enabled(is_possible);
    }
}

/// The user does not want to close it after all.
pub fn stay_open() {
    IS_CLOSING.store(false, Ordering::Relaxed);
}

/// Whether the window shows the page of the server, and not that of a login.
fn is_server(window: &WebviewWindow) -> bool {
    let server = window.state::<Local>().address();
    let shown = window.url().ok();
    matches!((server, shown), (Some(a), Some(b)) if a.origin() == b.origin())
}

fn prepare<'a>(
    app: &'a AppHandle,
    label: &str,
    url: WebviewUrl,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    let handle = app.clone();
    WebviewWindowBuilder::new(app, label, url)
        .title("llama-chat")
        // The page takes dropped files itself.
        .disable_drag_drop_handler()
        .on_document_title_changed(|window, title| {
            // A picture has none.
            let title = if title.is_empty() {
                "llama-chat"
            } else {
                &title
            };
            let _ = window.set_title(title);
        })
        .on_new_window(move |url, _| {
            open_link(&handle, url);
            NewWindowResponse::Deny
        })
        .on_download(|webview, event| {
            download(webview.app_handle(), event);
            true
        })
}

/// Pictures and files need the session, so they open here, in a window that may call nothing. All
/// else is for the browser.
fn open_link(app: &AppHandle, url: Url) {
    let server = app.state::<Local>().address();
    if server.is_some_and(|server| server.origin() == url.origin()) {
        let handle = app.clone();
        // Not inside of the event of the other window.
        tauri::async_runtime::spawn(async move {
            let number = VIEWS.fetch_add(1, Ordering::Relaxed);
            let label = format!("view-{number}");
            let view = prepare(&handle, &label, WebviewUrl::External(url));
            if let Err(error) = view.inner_size(900.0, 700.0).build() {
                eprintln!("cannot open a window: {error}");
            }
        });
    } else if matches!(url.scheme(), "http" | "https" | "mailto") {
        let _ = app.opener().open_url(url, None::<&str>);
    }
}

fn download(app: &AppHandle, event: DownloadEvent) {
    /// macOS does not say where a finished one is.
    static RUNNING: Mutex<Vec<(Url, PathBuf)>> = Mutex::new(Vec::new());
    let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    match event {
        DownloadEvent::Requested { url, destination } => {
            let dir = dirs::download_dir().or_else(dirs::home_dir);
            if let Some(dir) = dir {
                let taken = |path: &Path| {
                    path.exists() || running.iter().any(|(_, running)| running == path)
                };
                *destination = free_path(&dir, destination, taken);
            }
            running.push((url, destination.clone()));
        }
        DownloadEvent::Finished { url, success, .. } => {
            let Some(at) = running.iter().position(|(one, _)| *one == url) else {
                return;
            };
            let (_, path) = running.remove(at);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let text = if success {
                format!("{name} is in your downloads.")
            } else {
                format!("{name} could not be downloaded.")
            };
            let note = app.notification().builder();
            let _ = note.title("llama-chat").body(text).show();
        }
        _ => {}
    }
    drop(running);
}

/// A path in the folder that overwrites nothing.
fn free_path(dir: &Path, wanted: &Path, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let name = Path::new(wanted.file_name().unwrap_or_else(|| "download".as_ref()));
    let first = dir.join(name);
    if !taken(&first) {
        return first;
    }
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let extension = name
        .extension()
        .map(|end| format!(".{}", end.to_string_lossy()));
    let extension = extension.unwrap_or_default();
    (1..10_000)
        .map(|number| dir.join(format!("{stem} ({number}){extension}")))
        .find(|path| !taken(path))
        .unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_overwrite_nothing() {
        let dir = Path::new("/d");
        let taken = |path: &Path| {
            ["/d/a.b.png", "/d/a.b (1).png", "/d/c"]
                .map(Path::new)
                .contains(&path)
        };
        for (wanted, expected) in [
            ("/x/new.png", "/d/new.png"),
            ("a.b.png", "/d/a.b (2).png"),
            ("/d/c", "/d/c (1)"),
            ("../../etc/passwd", "/d/passwd"),
            ("/", "/d/download"),
        ] {
            let free = free_path(dir, Path::new(wanted), taken);
            assert_eq!(free, Path::new(expected), "{wanted}");
        }
    }
}
