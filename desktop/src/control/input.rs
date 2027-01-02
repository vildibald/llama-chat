//! Mouse and keyboard where programs may use them without asking a portal.

use anyhow::Result;
use enigo::{Axis, Direction, Enigo, Keyboard as _, Mouse as _};

use super::{Button, Key};

const fn direction(is_down: bool) -> Direction {
    if is_down {
        Direction::Press
    } else {
        Direction::Release
    }
}

pub fn button(input: &mut Enigo, button: Button, is_down: bool) -> Result<()> {
    let button = match button {
        Button::Left => enigo::Button::Left,
        Button::Right => enigo::Button::Right,
        Button::Middle => enigo::Button::Middle,
        // macOS has no such buttons.
        #[cfg(target_os = "macos")]
        Button::Back | Button::Forward => anyhow::bail!("this system does not have this button"),
        #[cfg(not(target_os = "macos"))]
        Button::Back => enigo::Button::Back,
        #[cfg(not(target_os = "macos"))]
        Button::Forward => enigo::Button::Forward,
    };
    Ok(input.button(button, direction(is_down))?)
}

pub fn scroll(input: &mut Enigo, x: i32, y: i32) -> Result<()> {
    for (axis, steps) in [(Axis::Horizontal, x), (Axis::Vertical, y)] {
        if steps != 0 {
            input.scroll(steps, axis)?;
        }
    }
    Ok(())
}

pub fn key(input: &mut Enigo, key: Key, is_down: bool) -> Result<()> {
    let key = match key {
        Key::Char(c) => enigo::Key::Unicode(c),
        Key::Control => enigo::Key::Control,
        Key::Shift => enigo::Key::Shift,
        Key::Alt => enigo::Key::Alt,
        Key::Meta => enigo::Key::Meta,
        Key::Enter => enigo::Key::Return,
        Key::Escape => enigo::Key::Escape,
        Key::Tab => enigo::Key::Tab,
        Key::Backspace => enigo::Key::Backspace,
        Key::Delete => enigo::Key::Delete,
        #[cfg(target_os = "macos")]
        Key::Insert => anyhow::bail!("this system does not have the key Insert"),
        #[cfg(not(target_os = "macos"))]
        Key::Insert => enigo::Key::Insert,
        Key::Home => enigo::Key::Home,
        Key::End => enigo::Key::End,
        Key::PageUp => enigo::Key::PageUp,
        Key::PageDown => enigo::Key::PageDown,
        Key::Up => enigo::Key::UpArrow,
        Key::Down => enigo::Key::DownArrow,
        Key::Left => enigo::Key::LeftArrow,
        Key::Right => enigo::Key::RightArrow,
        Key::Function(number) => match number {
            1 => enigo::Key::F1,
            2 => enigo::Key::F2,
            3 => enigo::Key::F3,
            4 => enigo::Key::F4,
            5 => enigo::Key::F5,
            6 => enigo::Key::F6,
            7 => enigo::Key::F7,
            8 => enigo::Key::F8,
            9 => enigo::Key::F9,
            10 => enigo::Key::F10,
            11 => enigo::Key::F11,
            _ => enigo::Key::F12,
        },
    };
    Ok(input.key(key, direction(is_down))?)
}

pub fn letter(input: &mut Enigo, letter: char) -> Result<()> {
    Ok(input.text(letter.encode_utf8(&mut [0; 4]))?)
}
