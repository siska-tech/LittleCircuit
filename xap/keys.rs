//! LittleDOrS input events -> application keys, with key repeat.
//!
//! Native PicoCalc codes and USB HID usages are both accepted. PicoCalc
//! reaches F6..F10 only with Shift, so every action also has a letter or
//! Ctrl binding (see CONTROLS.md).
use littlecircuit_studio::{Key, KeyEvent};

pub const CTRL: u8 = 0x11;
pub const SHIFT: u8 = 0x22;

fn native(code: u16, ctrl: bool) -> Option<Key> {
    Some(match code {
        // Ctrl+letter may arrive as a control character.
        1..=26 if ctrl => Key::Char((b'a' + code as u8 - 1) as char),
        8 | 127 => Key::Backspace,
        9 => Key::Tab,
        10 | 13 => Key::Enter,
        27 | 0xb1 => Key::Esc,
        0xb4 => Key::Left,
        0xb5 => Key::Up,
        0xb6 => Key::Down,
        0xb7 => Key::Right,
        0x81..=0x89 => Key::F((code - 0x80) as u8),
        0x90 => Key::F(10),
        0xd2 => Key::Home,
        0xd4 => Key::Delete,
        0xd5 => Key::End,
        0xd6 => Key::PageUp,
        0xd7 => Key::PageDown,
        32..=126 => Key::Char(code as u8 as char),
        _ => return None,
    })
}

fn usage(code: u16, shift: bool) -> Option<Key> {
    Some(match code {
        4..=29 => Key::Char((if shift { b'A' } else { b'a' } + code as u8 - 4) as char),
        30..=39 => Key::Char(if shift { b"!@#$%^&*()" } else { b"1234567890" }[(code - 30) as usize] as char),
        0x28 => Key::Enter,
        0x29 => Key::Esc,
        0x2a => Key::Backspace,
        0x2b => Key::Tab,
        0x2c => Key::Char(' '),
        0x2d..=0x38 => Key::Char(if shift { b"_+{}||:\"~<>?" } else { b"-=[]\\\\;'`,./" }[(code - 0x2d) as usize] as char),
        0x3a..=0x43 => Key::F((code - 0x39) as u8),
        0x4a => Key::Home,
        0x4b => Key::PageUp,
        0x4c => Key::Delete,
        0x4d => Key::End,
        0x4e => Key::PageDown,
        0x4f => Key::Right,
        0x50 => Key::Left,
        0x51 => Key::Down,
        0x52 => Key::Up,
        _ => return None,
    })
}

pub fn translate(code: u16, modifiers: u8, is_usage: bool, down: bool) -> Option<KeyEvent> {
    let ctrl = modifiers & CTRL != 0;
    let key = if is_usage { usage(code, modifiers & SHIFT != 0)? } else { native(code, ctrl)? };
    Some(KeyEvent { key, down, ctrl })
}

/// Repeat for cursor and delete keys: the PicoCalc keyboard sends none.
pub struct Repeat {
    held: Option<(KeyEvent, u64)>,
}

impl Repeat {
    const DELAY_US: u64 = 350_000;
    const RATE_US: u64 = 50_000;

    pub const fn new() -> Self {
        Self { held: None }
    }
    pub fn event(&mut self, e: KeyEvent, now: u64, own: bool) {
        let moves = matches!(
            e.key,
            Key::Up | Key::Down | Key::Left | Key::Right | Key::PageUp | Key::PageDown | Key::Home | Key::End | Key::Backspace
        );
        if e.down && moves && !own {
            self.held = Some((e, now + Self::DELAY_US));
        } else if own || self.held.is_some_and(|(h, _)| h.key == e.key) {
            self.held = None;
        }
    }
    pub fn clear(&mut self) {
        self.held = None;
    }
    pub fn tick(&mut self, now: u64) -> Option<KeyEvent> {
        let (e, due) = self.held.as_mut()?;
        if now < *due {
            return None;
        }
        // Slow frames must not pile up repeats.
        *due = now + Self::RATE_US;
        Some(*e)
    }
}
