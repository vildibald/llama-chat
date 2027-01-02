//! The screen, mouse and keyboard of Windows and macOS.

use anyhow::{Context as _, Result, bail};
use enigo::{Coordinate, Enigo, Mouse as _, Settings};
use image::{DynamicImage, RgbImage};
use xcap::Monitor;

use super::{Area, Button, Desktop, Key, Point, input};

pub struct Native {
    monitor: Monitor,
    /// Of the primary screen, as the system counts places for the mouse. It begins at 0.
    size: (f64, f64),
    input: Enigo,
}

impl Native {
    pub fn open() -> Result<Self> {
        // macOS asks the user for both rights when a program needs them for the first time.
        let input = Enigo::new(&Settings::default())
            .context("the system does not allow the use of mouse and keyboard yet")?;
        let (width, height) = input.main_display()?;
        let mut monitors = Monitor::all()?.into_iter();
        let primary = monitors.find(|monitor| monitor.is_primary().unwrap_or(false));
        Ok(Self {
            monitor: primary.context("there is no primary screen")?,
            size: (width.into(), height.into()),
            input,
        })
    }
}

impl Desktop for Native {
    /// The window for the border finds it itself.
    fn area(&self) -> Option<Area> {
        None
    }

    fn screenshot(&mut self) -> Result<RgbImage> {
        let screen = self.monitor.capture_image();
        let screen = screen.context("the system does not allow pictures of the screen")?;
        if screen.width() == 0 {
            bail!("the picture of the screen is empty");
        }
        Ok(DynamicImage::ImageRgba8(screen).into_rgb8())
    }

    #[allow(clippy::cast_possible_truncation, reason = "no screen is that large")]
    fn move_to(&mut self, to: Point) -> Result<()> {
        let place = |part: f64, side: f64| (part * side).min(side - 1.0) as i32;
        let (x, y) = (place(to.x, self.size.0), place(to.y, self.size.1));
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
