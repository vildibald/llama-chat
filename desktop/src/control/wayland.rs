//! Wayland lets no program see the screen or press keys by itself. The portals of the desktop do it,
//! after the user has allowed it in a window of the system.

#![allow(
    clippy::default_trait_access,
    reason = "each call has options of its own, of which none matters here"
)]

use std::{
    os::fd::{AsRawFd as _, OwnedFd},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, bail};
use ashpd::desktop::{
    PersistMode, Session,
    remote_desktop::{Axis, DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions},
    screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType},
};
use futures_util::StreamExt as _;
use gstreamer::{self as gst, prelude::*};
use gstreamer_app::AppSink;
use image::RgbImage;
use tokio::{runtime::Handle, task::AbortHandle};
use tokio_util::sync::CancellationToken;

use self::clipboard::Clipboard;
use super::{Area, Button, Desktop, Key, Point, Stop, x11};

mod clipboard;

const FIRST_PICTURE: Duration = Duration::from_secs(5);
const PLUGIN: &str = "pipewiresrc";

pub struct Wayland {
    portal: RemoteDesktop,
    session: Arc<Session<RemoteDesktop>>,
    /// None if the user has not allowed it.
    clipboard: Option<Clipboard>,
    /// Of the stream with the screen.
    node: u32,
    /// As the portal counts places.
    size: (f64, f64),
    area: Option<Area>,
    pipeline: gst::Element,
    sink: AppSink,
    runtime: Handle,
    /// Waits for the end by the system.
    watch: AbortHandle,
    _connection: OwnedFd,
}

/// Why it cannot work on this desktop, if it cannot.
pub async fn check() -> Result<()> {
    let portal = RemoteDesktop::new().await;
    let portal = portal.context("This desktop has no portal for remote control")?;
    let devices = portal.available_device_types().await?;
    if !devices.contains(DeviceType::KEYBOARD | DeviceType::POINTER) {
        bail!("This desktop does not let apps use the mouse and the keyboard");
    }
    Screencast::new()
        .await
        .context("This desktop has no portal for the screen")?;
    gst::init()?;
    if gst::ElementFactory::find(PLUGIN).is_none() {
        bail!(
            "The plugin of GStreamer for PipeWire is missing. Install the package \
             gstreamer1.0-pipewire or pipewire-gstreamer"
        );
    }
    x11::check()
}

/// `token` is what the system has given for the last consent. `keep` gets the next one.
pub fn open(
    token: Option<&str>,
    keep: impl FnOnce(&str),
    abort: &CancellationToken,
    stop: &Stop,
) -> Result<Wayland> {
    // The portals keep a connection for all sessions, so its runtime must not end with one of them.
    let runtime = tauri::async_runtime::handle().inner().clone();
    let opened = runtime.block_on(async {
        tokio::select! {
            opened = ask(token, keep) => opened,
            () = abort.cancelled() => Err(anyhow!("it was stopped")),
        }
    });
    let Asked {
        portal,
        session,
        node,
        place,
        size,
        connection,
        has_clipboard,
    } = opened?;

    // The system has a button to end it as well.
    let stop = Stop::clone(stop);
    let session = Arc::new(session);
    let watched = Arc::clone(&session);
    let watch = runtime.spawn(async move {
        if let Ok(mut closed) = watched.receive_closed().await
            && closed.next().await.is_some()
        {
            stop();
        }
    });

    let clipboard = if has_clipboard {
        let clipboard = runtime.block_on(Clipboard::open(Arc::clone(&session)));
        Some(clipboard?)
    } else {
        None
    };

    gst::init()?;
    let pipeline = gst::parse::launch(&format!(
        "{PLUGIN} fd={} path={node} always-copy=true ! video/x-raw,format=BGRx ! \
         appsink name=sink max-buffers=1 drop=true sync=false",
        connection.as_raw_fd()
    ))?;
    let sink = pipeline
        .downcast_ref::<gst::Bin>()
        .and_then(|bin| bin.by_name("sink"))
        .and_then(|sink| sink.downcast::<AppSink>().ok())
        .context("GStreamer has no output")?;
    let wayland = Wayland {
        portal,
        session,
        clipboard,
        node,
        size: (f64::from(size.0), f64::from(size.1)),
        area: x11::area_of(place, size),
        pipeline,
        sink,
        runtime,
        watch: watch.abort_handle(),
        _connection: connection,
    };
    wayland.pipeline.set_state(gst::State::Playing)?;
    let begin = Instant::now();
    while wayland.sample().is_none() {
        if begin.elapsed() > FIRST_PICTURE || abort.is_cancelled() {
            bail!("the system sends no picture of the screen");
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(wayland)
}

struct Asked {
    portal: RemoteDesktop,
    session: Session<RemoteDesktop>,
    node: u32,
    place: Option<(i32, i32)>,
    size: (i32, i32),
    connection: OwnedFd,
    has_clipboard: bool,
}

async fn ask(token: Option<&str>, keep: impl FnOnce(&str)) -> Result<Asked> {
    let portal = RemoteDesktop::new().await?;
    let screens = Screencast::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let devices = SelectDevicesOptions::default()
        .set_devices(DeviceType::KEYBOARD | DeviceType::POINTER)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(token);
    portal.select_devices(&session, devices).await?;
    let sources = SelectSourcesOptions::default()
        .set_cursor_mode(CursorMode::EMBEDDED)
        .set_sources(SourceType::MONITOR)
        .set_multiple(false);
    screens.select_sources(&session, sources).await?;
    // Without it, only letters of the keyboard can be written.
    let _ = clipboard::request(&session).await;
    let started = portal.start(&session, None, Default::default()).await?;
    let started = started
        .response()
        .context("it was not allowed in the window of the system")?;
    if !started
        .devices()
        .contains(DeviceType::KEYBOARD | DeviceType::POINTER)
    {
        bail!(
            "the mouse and the keyboard were not allowed in the window of the system. In \
             GNOME, switch on Allow Remote Interaction there"
        );
    }
    let stream = started
        .streams()
        .first()
        .context("no screen was chosen in the window of the system")?;
    // Only now: with less than that, the system would not ask again, and it would never work.
    if let Some(token) = started.restore_token() {
        keep(token);
    }
    let connection = screens
        .open_pipe_wire_remote(&session, Default::default())
        .await?;
    Ok(Asked {
        node: stream.pipe_wire_node_id(),
        place: stream.position(),
        size: stream.size().context("the size of the screen is missing")?,
        connection,
        has_clipboard: started.is_clipboard_enabled(),
        portal,
        session,
    })
}

impl Wayland {
    fn sample(&self) -> Option<gst::Sample> {
        self.sink.property("last-sample")
    }

    fn keysym(&self, keysym: i32, is_down: bool) -> Result<()> {
        let sent = self.portal.notify_keyboard_keysym(
            &self.session,
            keysym,
            state(is_down),
            Default::default(),
        );
        Ok(self.runtime.block_on(sent)?)
    }

    fn letter_down_and_up(&self, letter: char) -> Result<()> {
        let keysym = x11::keysym(Key::Char(letter));
        self.keysym(keysym, true)?;
        self.keysym(keysym, false)
    }
}

const fn state(is_down: bool) -> KeyState {
    if is_down {
        KeyState::Pressed
    } else {
        KeyState::Released
    }
}

impl Desktop for Wayland {
    fn area(&self) -> Option<Area> {
        self.area
    }

    fn screenshot(&mut self) -> Result<RgbImage> {
        let sample = self.sample().context("there is no picture of the screen")?;
        let format = sample.caps().and_then(|caps| caps.structure(0));
        let format = format.context("the picture has no format")?;
        let side = |name| anyhow::Ok(u32::try_from(format.get::<i32>(name)?)?);
        let (width, height) = (side("width")?, side("height")?);
        let buffer = sample.buffer().context("the picture is empty")?;
        let pixels = buffer.map_readable()?;
        x11::picture(width, height, &pixels)
    }

    fn move_to(&mut self, to: Point) -> Result<()> {
        // The last pixel still is on the screen.
        let (x, y) = (
            (to.x * self.size.0).min(self.size.0 - 1.0),
            (to.y * self.size.1).min(self.size.1 - 1.0),
        );
        let moved = self.portal.notify_pointer_motion_absolute(
            &self.session,
            self.node,
            x,
            y,
            Default::default(),
        );
        Ok(self.runtime.block_on(moved)?)
    }

    fn button(&mut self, button: Button, is_down: bool) -> Result<()> {
        // From linux/input-event-codes.h.
        let code = match button {
            Button::Left => 0x110,
            Button::Right => 0x111,
            Button::Middle => 0x112,
            Button::Back => 0x113,
            Button::Forward => 0x114,
        };
        let pressed = self.portal.notify_pointer_button(
            &self.session,
            code,
            state(is_down),
            Default::default(),
        );
        Ok(self.runtime.block_on(pressed)?)
    }

    fn scroll(&mut self, x: i32, y: i32) -> Result<()> {
        for (axis, steps) in [(Axis::Horizontal, x), (Axis::Vertical, y)] {
            if steps != 0 {
                let scrolled = self.portal.notify_pointer_axis_discrete(
                    &self.session,
                    axis,
                    steps,
                    Default::default(),
                );
                self.runtime.block_on(scrolled)?;
            }
        }
        Ok(())
    }

    fn key(&mut self, key: Key, is_down: bool) -> Result<()> {
        self.keysym(x11::keysym(key), is_down)
    }

    fn letter(&mut self, letter: char) -> Result<()> {
        self.letter_down_and_up(letter)
    }

    /// GNOME leaves out the letters that the keyboard of the user does not have.
    fn paste(&mut self, line: &str) -> Option<Result<()>> {
        let Some(clipboard) = &self.clipboard else {
            return Some(Err(anyhow!(
                "{line:?} has letters that may not be on the keyboard, and the user has not \
                 allowed the clipboard. Nothing of it was typed"
            )));
        };
        let press = || {
            self.keysym(x11::keysym(Key::Control), true)?;
            let pressed = self.letter_down_and_up('v');
            self.keysym(x11::keysym(Key::Control), false)?;
            pressed
        };
        Some(clipboard.paste(&self.runtime, line, press))
    }
}

impl Drop for Wayland {
    fn drop(&mut self) {
        self.watch.abort();
        let _ = self.pipeline.set_state(gst::State::Null);
        let _ = self.runtime.block_on(self.session.close());
    }
}
