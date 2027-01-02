//! The computer that the app runs on.

use std::any::Any;
#[cfg(target_os = "linux")]
use std::sync::Arc;

use anyhow::Result;
use llama_chat_connect::files::Files;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Manager as _};
use tokio_util::sync::CancellationToken;

#[cfg(not(target_os = "linux"))]
use super::native::Native;
use super::{Area, Desktop, Place, Stop};
#[cfg(target_os = "linux")]
use super::{border::Border, wayland, x11, x11::X11};
use crate::{in_background, window};

const FILE: &str = "control.json";

/// What the user has allowed, in a file that only they can read.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Allowed {
    pub enabled: bool,
    /// With it, Wayland does not ask the user again.
    token: Option<String>,
}

impl Allowed {
    pub fn load(files: &Files) -> Self {
        let value = files.load(FILE).ok().flatten();
        let allowed = value.and_then(|value| serde_json::from_value(value).ok());
        allowed.unwrap_or_default()
    }

    pub fn save(&self, files: &Files) -> Result<()> {
        files.save(FILE, &json!(self))
    }

    /// The system asks again, so that the user can choose something else.
    pub fn forget_screen(files: &Files) -> Result<()> {
        let mut allowed = Self::load(files);
        if allowed.token.take().is_some() {
            allowed.save(files)?;
        }
        Ok(())
    }
}

pub struct Computer {
    pub app: AppHandle,
    /// For what Wayland gives after the consent of the user.
    #[cfg(target_os = "linux")]
    pub files: Arc<Files>,
}

/// Why no model can control this computer, if so.
#[cfg(target_os = "linux")]
pub async fn check() -> Result<()> {
    if is_wayland() {
        wayland::check().await
    } else {
        x11::check()
    }
}

#[cfg(not(target_os = "linux"))]
#[allow(clippy::unused_async, reason = "Linux has to wait")]
pub async fn check() -> Result<()> {
    Ok(())
}

#[cfg(target_os = "linux")]
fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty())
}

impl Place for Computer {
    #[cfg(target_os = "linux")]
    fn open(&self, abort: &CancellationToken, stop: &Stop) -> Result<Box<dyn Desktop>> {
        if !is_wayland() {
            return Ok(Box::new(X11::open()?));
        }
        let token = Allowed::load(&self.files).token;
        // Each one works once.
        let keep = |token: &str| {
            let allowed = Allowed {
                token: Some(token.to_owned()),
                ..Allowed::load(&self.files)
            };
            if let Err(error) = allowed.save(&self.files) {
                eprintln!("the system will ask again: {error:#}");
            }
        };
        let desktop = wayland::open(token.as_deref(), keep, abort, stop)?;
        Ok(Box::new(desktop))
    }

    #[cfg(not(target_os = "linux"))]
    fn open(&self, _: &CancellationToken, _: &Stop) -> Result<Box<dyn Desktop>> {
        Ok(Box::new(Native::open()?))
    }

    #[cfg(target_os = "linux")]
    fn show_border(&self, area: Option<Area>, stop: &Stop) -> Result<Box<dyn Any>> {
        Ok(Box::new(Border::show(area, stop)?))
    }

    /// The button calls a command, see `commands.rs`.
    #[cfg(not(target_os = "linux"))]
    fn show_border(&self, _: Option<Area>, _: &Stop) -> Result<Box<dyn Any>> {
        Ok(Box::new(overlay::Overlay::show(&self.app)?))
    }

    fn hide_window(&self) -> bool {
        let app = self.app.clone();
        let was_visible = on_main(&self.app, move || {
            let mut was_visible = false;
            if let Some(window) = app.get_webview_window(window::MAIN) {
                was_visible = window.is_visible().unwrap_or(true);
                // Wayland cannot bring a minimized window back, but a hidden one.
                let _ = window.hide();
            }
            in_background(&app, true);
            window::show_stop(&app, true);
            was_visible
        });
        was_visible.unwrap_or(true)
    }

    fn show_window(&self) {
        let app = self.app.clone();
        on_main(&self.app, move || {
            window::show_stop(&app, false);
            // It can have been closed before.
            if let Some(window) = app.get_webview_window(window::MAIN) {
                let _ = window.show();
                in_background(&app, false);
            }
        });
    }
}

/// Returns after it is done, so that nothing is clicked before.
fn on_main<T: Send + 'static>(
    app: &AppHandle,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (done, is_done) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = done.send(work());
    })
    .ok()?;
    is_done.recv_timeout(std::time::Duration::from_secs(5)).ok()
}

#[cfg(not(target_os = "linux"))]
mod overlay {
    //! The golden border on Windows and macOS: a window that is transparent inside, and lets clicks
    //! through. It is not in the screenshots.

    use anyhow::{Context as _, Result};
    use tauri::{
        AppHandle, LogicalPosition, LogicalSize, Manager as _, WebviewUrl, WebviewWindowBuilder,
    };

    use super::on_main;
    use crate::window::STOP;

    const BORDER: &str = "border";
    const STOP_SIZE: (f64, f64) = (304.0, 34.0);

    pub struct Overlay(AppHandle);

    impl Overlay {
        pub fn show(app: &AppHandle) -> Result<Self> {
            let handle = app.clone();
            // Also closes what there is if only one of the two can be opened.
            let overlay = Self(app.clone());
            let opened = on_main(app, move || open(&handle));
            opened.context("the app does not answer")??;
            Ok(overlay)
        }
    }

    impl Drop for Overlay {
        fn drop(&mut self) {
            let app = self.0.clone();
            on_main(&self.0, move || {
                for label in [BORDER, STOP] {
                    if let Some(window) = app.get_webview_window(label) {
                        let _ = window.destroy();
                    }
                }
            });
        }
    }

    fn open(app: &AppHandle) -> Result<()> {
        let screen = app.primary_monitor()?.context("there is no screen")?;
        let scale = screen.scale_factor();
        let place: LogicalPosition<f64> = screen.position().to_logical(scale);
        let size: LogicalSize<f64> = screen.size().to_logical(scale);
        let prepare = |label: &str, page: &str| {
            WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
                .title("llama-chat")
                .decorations(false)
                .shadow(false)
                .resizable(false)
                .always_on_top(true)
                .visible_on_all_workspaces(true)
                .skip_taskbar(true)
                .focused(false)
                .focusable(false)
                .content_protected(true)
        };
        let border = prepare(BORDER, "border.html")
            .transparent(true)
            .position(place.x, place.y)
            .inner_size(size.width, size.height)
            .build()?;
        border.set_ignore_cursor_events(true)?;
        let (width, height) = STOP_SIZE;
        prepare(STOP, "stop.html")
            .position(place.x + (size.width - width) / 2.0, place.y)
            .inner_size(width, height)
            .build()?;
        Ok(())
    }
}
