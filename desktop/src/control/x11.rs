//! The screen, mouse and keyboard of X11, and what Wayland shares with it.

use anyhow::{Context as _, Result, bail};
use enigo::{Coordinate, Enigo, Mouse as _, Settings};
use image::RgbImage;
use x11rb::{
    connection::Connection as _,
    protocol::{
        randr::ConnectionExt as _,
        xproto::{ConnectionExt as _, ImageFormat, Window},
    },
    rust_connection::RustConnection,
};

use super::{Area, Button, Desktop, Key, Point, input};

pub struct X11 {
    connection: RustConnection,
    root: Window,
    area: Area,
    input: Enigo,
}

/// Whether there is an X server, which the border needs on Wayland as well.
pub fn check() -> Result<()> {
    x11rb::connect(None).context("There is no X server, also not XWayland")?;
    Ok(())
}

pub fn root(connection: &RustConnection, screen: usize) -> Result<Window> {
    let screen = connection.setup().roots.get(screen);
    Ok(screen.context("the X server has no screen")?.root)
}

/// The monitors, the primary one first.
pub fn monitors(connection: &RustConnection, root: Window) -> Result<Vec<Area>> {
    let mut monitors = connection.randr_get_monitors(root, true)?.reply()?.monitors;
    monitors.sort_by_key(|monitor| !monitor.primary);
    let areas = monitors.into_iter().map(|monitor| Area {
        x: monitor.x.into(),
        y: monitor.y.into(),
        width: monitor.width.into(),
        height: monitor.height.into(),
    });
    Ok(areas.collect())
}

/// The monitor that Wayland has at this place. Its pixels can be larger.
pub fn area_of(place: Option<(i32, i32)>, size: (i32, i32)) -> Option<Area> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let monitors = monitors(&connection, root(&connection, screen).ok()?).ok()?;
    matching(&monitors, place, size)
}

fn matching(monitors: &[Area], place: Option<(i32, i32)>, size: (i32, i32)) -> Option<Area> {
    if let [only] = monitors {
        return Some(*only);
    }
    let (x, y) = place?;
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    let is_same = |monitor: &&Area| {
        let scale = f64::from(monitor.width) / width;
        let is_near = |a: f64, b: f64| (a - b).abs() <= 3.0;
        is_near(f64::from(monitor.height), height * scale)
            && is_near(f64::from(monitor.x), f64::from(x) * scale)
            && is_near(f64::from(monitor.y), f64::from(y) * scale)
    };
    monitors.iter().find(is_same).copied()
}

/// From pixels with blue, green, red and a byte without a meaning.
pub fn picture(width: u32, height: u32, pixels: &[u8]) -> Result<RgbImage> {
    let (pixels, _) = pixels.as_chunks::<4>();
    let rgb = pixels.iter().flat_map(|&[b, g, r, _]| [r, g, b]).collect();
    RgbImage::from_raw(width, height, rgb).context("the picture is too small")
}

/// The number of a key in the protocol.
#[allow(clippy::cast_possible_wrap, reason = "characters are far smaller")]
pub const fn keysym(key: Key) -> i32 {
    match key {
        Key::Char(c) => match c as u32 {
            code @ (0x20..=0x7e | 0xa0..=0xff) => code as i32,
            code => 0x0100_0000 + code as i32,
        },
        Key::Control => 0xffe3,
        Key::Shift => 0xffe1,
        Key::Alt => 0xffe9,
        Key::Meta => 0xffeb,
        Key::Enter => 0xff0d,
        Key::Escape => 0xff1b,
        Key::Tab => 0xff09,
        Key::Backspace => 0xff08,
        Key::Delete => 0xffff,
        Key::Insert => 0xff63,
        Key::Home => 0xff50,
        Key::End => 0xff57,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::Up => 0xff52,
        Key::Down => 0xff54,
        Key::Left => 0xff51,
        Key::Right => 0xff53,
        Key::Function(number) => 0xffbd + number as i32,
    }
}

impl X11 {
    pub fn open() -> Result<Self> {
        let (connection, screen) = x11rb::connect(None).context("there is no X server")?;
        let root = root(&connection, screen)?;
        let monitors = monitors(&connection, root)?;
        Ok(Self {
            area: *monitors.first().context("there is no monitor")?,
            input: Enigo::new(&Settings::default())?,
            connection,
            root,
        })
    }
}

impl Desktop for X11 {
    fn area(&self) -> Option<Area> {
        Some(self.area)
    }

    fn screenshot(&mut self) -> Result<RgbImage> {
        let Area {
            x,
            y,
            width,
            height,
        } = self.area;
        let image = self.connection.get_image(
            ImageFormat::Z_PIXMAP,
            self.root,
            x.try_into()?,
            y.try_into()?,
            width.try_into()?,
            height.try_into()?,
            u32::MAX,
        )?;
        let image = image.reply()?;
        if !matches!(image.depth, 24 | 32) {
            bail!("screens with {} bits are not supported", image.depth);
        }
        picture(width, height, &image.data)
    }

    #[allow(clippy::cast_possible_truncation, reason = "no screen is that large")]
    fn move_to(&mut self, to: Point) -> Result<()> {
        let place = |start: i32, part: f64, side: u32| {
            start + (part * f64::from(side)).min(f64::from(side) - 1.0) as i32
        };
        let (x, y) = (
            place(self.area.x, to.x, self.area.width),
            place(self.area.y, to.y, self.area.height),
        );
        Ok(self.input.move_mouse(x, y, Coordinate::Abs)?)
    }

    fn button(&mut self, button: Button, is_down: bool) -> Result<()> {
        input::button(&mut self.input, button, is_down)
    }

    fn scroll(&mut self, x: i32, y: i32) -> Result<()> {
        input::scroll(&mut self.input, x, y)
    }

    fn key(&mut self, key: Key, is_down: bool) -> Result<()> {
        input::key(&mut self.input, key, is_down)
    }

    fn letter(&mut self, letter: char) -> Result<()> {
        input::letter(&mut self.input, letter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn finds_the_monitor_of_wayland() {
        let only = area(0, 0, 3840, 2160);
        assert_eq!(matching(&[only], None, (1920, 1080)), Some(only));
        // With a scale of 2, all is twice as large for X11.
        let both = [area(3840, 0, 3840, 2160), area(0, 0, 3840, 2160)];
        let find = |place| matching(&both, Some(place), (1920, 1080));
        assert_eq!(find((0, 0)), Some(both[1]));
        assert_eq!(find((1920, 0)), Some(both[0]));
        assert_eq!(find((100, 0)), None);
    }

    #[test]
    fn colors_and_letters_are_right() {
        let picture = picture(1, 1, &[1, 2, 3, 0]).unwrap();
        assert_eq!(picture.as_raw(), &[3, 2, 1]);
        for (letter, number) in [
            ('a', 0x61),
            ('é', 0xe9),
            ('č', 0x0100_010d),
            ('€', 0x0100_20ac),
        ] {
            assert_eq!(keysym(Key::Char(letter)), number);
        }
        assert_eq!(keysym(Key::Function(12)), 0xffc9);
    }
}
