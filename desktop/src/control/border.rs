//! The golden border on Linux. Wayland lets no normal window choose its place, so these are windows
//! of X11 that no window manager touches. Wayland shows them through `XWayland`.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use anyhow::{Context as _, Result};
use x11rb::{
    connection::Connection as _,
    protocol::{
        Event,
        shape::{ConnectionExt as _, SK, SO},
        xproto::{
            ClipOrdering, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux,
            EventMask, ImageFormat, StackMode, Window, WindowClass,
        },
    },
    rust_connection::RustConnection,
};

use super::{Area, GOLD, Stop, x11};

/// How often to look whether the button was pressed.
const LOOK: Duration = Duration::from_millis(50);
/// The height of a screen for which the button and the border have their normal size.
const NORMAL_HEIGHT: u32 = 1080;
const THICKNESS: u32 = 5;
const MAX_SCALE: u32 = 2;
/// For each scale.
const BUTTONS: [&[u8]; 2] = [
    include_bytes!("../../icons/stop.png"),
    include_bytes!("../../icons/stop@2x.png"),
];

/// On the screen as long as it lives.
pub struct Border {
    is_over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Border {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Button {
    window: Window,
    width: u16,
    height: u16,
    /// As the X server wants them.
    pixels: Vec<u8>,
}

impl Border {
    /// Around this area, or around all screens if it is not known.
    pub fn show(area: Option<Area>, stop: &Stop) -> Result<Self> {
        let (connection, screen) = x11rb::connect(None).context("there is no X server")?;
        let root = x11::root(&connection, screen)?;
        let areas = match area {
            Some(area) => vec![area],
            None => x11::monitors(&connection, root)?,
        };
        let mut windows = Vec::new();
        let mut buttons = Vec::new();
        for area in areas {
            let scale = (area.height / NORMAL_HEIGHT).clamp(1, MAX_SCALE);
            for side in sides(area, THICKNESS * scale) {
                let window = open(&connection, root, side, EventMask::EXPOSURE)?;
                // Clicks go through.
                let shape = (SO::SET, SK::INPUT, ClipOrdering::UNSORTED);
                connection.shape_rectangles(shape.0, shape.1, shape.2, window, 0, 0, &[])?;
                windows.push(window);
            }
            buttons.push(button(&connection, root, area, scale)?);
        }
        windows.extend(buttons.iter().map(|button| button.window));
        for window in &windows {
            connection.map_window(*window)?.check()?;
        }
        raise(&connection, &windows)?;

        let is_over = Arc::new(AtomicBool::new(false));
        let (over, stop) = (Arc::clone(&is_over), Stop::clone(stop));
        let thread = thread::spawn(move || {
            while !over.load(Ordering::Relaxed) {
                // Without the server, there is no border any more, so nobody would see the control.
                if watch(&connection, &windows, &buttons, &stop).is_err() {
                    stop();
                    return;
                }
                thread::sleep(LOOK);
            }
        });
        Ok(Self {
            is_over,
            thread: Some(thread),
        })
    }
}

fn watch(
    connection: &RustConnection,
    windows: &[Window],
    buttons: &[Button],
    stop: &Stop,
) -> Result<()> {
    while let Some(event) = connection.poll_for_event()? {
        match event {
            Event::ButtonPress(_) => stop(),
            Event::Expose(event) => {
                let exposed = buttons.iter().find(|one| one.window == event.window);
                if let Some(button) = exposed {
                    draw(connection, button)?;
                }
            }
            _ => {}
        }
    }
    // Another window of this kind, such as a menu, can have covered it.
    raise(connection, windows)
}

fn raise(connection: &RustConnection, windows: &[Window]) -> Result<()> {
    for window in windows {
        let above = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
        connection.configure_window(*window, &above)?;
    }
    Ok(connection.flush()?)
}

const fn sides(area: Area, thickness: u32) -> [Area; 4] {
    let (right, bottom) = (area.width - thickness, area.height - thickness);
    let (top, left) = (
        Area {
            height: thickness,
            ..area
        },
        Area {
            width: thickness,
            ..area
        },
    );
    [
        top,
        left,
        Area {
            y: area.y + bottom.cast_signed(),
            ..top
        },
        Area {
            x: area.x + right.cast_signed(),
            ..left
        },
    ]
}

fn open(
    connection: &RustConnection,
    root: Window,
    area: Area,
    events: EventMask,
) -> Result<Window> {
    let window = connection.generate_id()?;
    let settings = CreateWindowAux::new()
        .override_redirect(1)
        .background_pixel(u32::from_be_bytes([0, GOLD[0], GOLD[1], GOLD[2]]))
        .event_mask(events);
    let created = connection.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        window,
        root,
        area.x.try_into()?,
        area.y.try_into()?,
        area.width.try_into()?,
        area.height.try_into()?,
        0,
        WindowClass::INPUT_OUTPUT,
        x11rb::COPY_FROM_PARENT,
        &settings,
    )?;
    created.check()?;
    Ok(window)
}

/// In the middle of the lower edge, where the fewest programs have something.
fn button(connection: &RustConnection, root: Window, area: Area, scale: u32) -> Result<Button> {
    let picture = BUTTONS[usize::from(scale > 1)];
    let picture = image::load_from_memory(picture)?.into_rgb8();
    let (width, height) = picture.dimensions();
    let pixels = picture.pixels().flat_map(|pixel| {
        let [r, g, b] = pixel.0;
        [b, g, r, 0]
    });
    let pixels = pixels.collect();
    let place = Area {
        x: area.x + (area.width.saturating_sub(width) / 2).cast_signed(),
        y: area.y + area.height.saturating_sub(height).cast_signed(),
        width,
        height,
    };
    let events = EventMask::EXPOSURE | EventMask::BUTTON_PRESS;
    Ok(Button {
        window: open(connection, root, place, events)?,
        width: width.try_into()?,
        height: height.try_into()?,
        pixels,
    })
}

fn draw(connection: &RustConnection, button: &Button) -> Result<()> {
    let context = connection.generate_id()?;
    connection.create_gc(context, button.window, &CreateGCAux::new())?;
    connection.put_image(
        ImageFormat::Z_PIXMAP,
        button.window,
        context,
        button.width,
        button.height,
        0,
        0,
        0,
        24,
        &button.pixels,
    )?;
    connection.free_gc(context)?;
    Ok(connection.flush()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_is_inside_of_the_screen() {
        let area = Area {
            x: 1920,
            y: 100,
            width: 1000,
            height: 500,
        };
        let sides = sides(area, 10);
        let places = sides.map(|side| (side.x, side.y, side.width, side.height));
        assert_eq!(
            places,
            [
                (1920, 100, 1000, 10),
                (1920, 100, 10, 500),
                (1920, 590, 1000, 10),
                (2910, 100, 10, 500),
            ]
        );
    }

    #[test]
    fn the_button_has_a_picture_for_each_scale() {
        let size = |at: usize| {
            let picture = image::load_from_memory(BUTTONS[at]).unwrap();
            (picture.width(), picture.height())
        };
        let (width, height) = size(0);
        assert_eq!(size(1), (width * 2, height * 2));
    }
}
