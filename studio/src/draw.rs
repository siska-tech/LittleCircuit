//! Drawing helpers over the GUI kit: a small 5x7 ASCII face made for this
//! app, the system face for everything a person reads, and colour themes.
use core::fmt::{self, Write};
use littledors_gui::font::{FontProvider, draw_text, measure_text_px};
use littledors_gui::ldf1::Ldf1Font;
use littledors_gui::render::{Color, PixelBuffer, Rect};

/// Rows of 5 pixels, bit 4 leftmost, for ' '..='~'.
#[rustfmt::skip]
const SMALL: [[u8; 7]; 95] = [
    [0; 7], [4,4,4,4,4,0,4], [10,10,10,0,0,0,0], [10,10,31,10,31,10,10], [4,15,20,14,5,30,4], [24,25,2,4,8,19,3],
    [12,18,20,8,21,18,13], [4,4,8,0,0,0,0], [2,4,8,8,8,4,2], [8,4,2,2,2,4,8], [0,4,21,14,21,4,0], [0,4,4,31,4,4,0],
    [0,0,0,0,12,4,8], [0,0,0,31,0,0,0], [0,0,0,0,0,12,12], [0,1,2,4,8,16,0],
    [14,17,19,21,25,17,14], [4,12,4,4,4,4,14], [14,17,1,2,4,8,31], [31,2,4,2,1,17,14], [2,6,10,18,31,2,2],
    [31,16,30,1,1,17,14], [6,8,16,30,17,17,14], [31,1,2,4,8,8,8], [14,17,17,14,17,17,14], [14,17,17,15,1,2,12],
    [0,12,12,0,12,12,0], [0,12,12,0,12,4,8], [2,4,8,16,8,4,2], [0,0,31,0,31,0,0], [8,4,2,1,2,4,8], [14,17,1,2,4,0,4],
    [14,17,1,13,21,21,14],
    [14,17,17,31,17,17,17], [30,17,17,30,17,17,30], [14,17,16,16,16,17,14], [28,18,17,17,17,18,28], [31,16,16,30,16,16,31],
    [31,16,16,30,16,16,16], [14,17,16,23,17,17,15], [17,17,17,31,17,17,17], [14,4,4,4,4,4,14], [7,2,2,2,2,18,12],
    [17,18,20,24,20,18,17], [16,16,16,16,16,16,31], [17,27,21,21,17,17,17], [17,17,25,21,19,17,17], [14,17,17,17,17,17,14],
    [30,17,17,30,16,16,16], [14,17,17,17,21,18,13], [30,17,17,30,20,18,17], [15,16,16,14,1,1,30], [31,4,4,4,4,4,4],
    [17,17,17,17,17,17,14], [17,17,17,17,17,10,4], [17,17,17,21,21,21,10], [17,17,10,4,10,17,17], [17,17,17,10,4,4,4],
    [31,1,2,4,8,16,31],
    [14,8,8,8,8,8,14], [0,16,8,4,2,1,0], [14,2,2,2,2,2,14], [4,10,17,0,0,0,0], [0,0,0,0,0,0,31], [8,4,2,0,0,0,0],
    [0,0,14,1,15,17,15], [16,16,22,25,17,17,30], [0,0,14,16,16,17,14], [1,1,13,19,17,17,15], [0,0,14,17,31,16,14],
    [6,9,8,28,8,8,8], [0,15,17,17,15,1,14], [16,16,22,25,17,17,17], [4,0,12,4,4,4,14], [2,0,6,2,2,18,12],
    [16,16,18,20,24,20,18], [12,4,4,4,4,4,14], [0,0,26,21,21,17,17], [0,0,22,25,17,17,17], [0,0,14,17,17,17,14],
    [0,0,30,17,30,16,16], [0,0,13,19,15,1,1], [0,0,22,25,16,16,16], [0,0,14,16,14,1,30], [8,8,28,8,8,9,6],
    [0,0,17,17,17,19,13], [0,0,17,17,17,10,4], [0,0,17,17,21,21,10], [0,0,17,10,4,10,17], [0,0,17,17,15,1,14],
    [0,0,31,2,4,8,31],
    [2,4,4,8,4,4,2], [4,4,4,4,4,4,4], [8,4,4,2,4,4,8], [0,0,8,21,2,0,0],
];

/// Bitmap of a character; anything outside ASCII shows as a question mark.
pub fn glyph(ch: u8) -> &'static [u8; 7] {
    &SMALL[if (32..127).contains(&ch) { ch as usize - 32 } else { 31 }]
}

/// Advance and height of the small face.
pub const SMALL_W: i32 = 6;
pub const SMALL_H: i32 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub back: u16,
    pub grid: u16,
    /// Component outlines and canvas text.
    pub line: u16,
    pub dim: u16,
    pub high: u16,
    pub low: u16,
    pub unknown: u16,
    pub float: u16,
    pub bus: u16,
    pub alarm: u16,
    pub accent: u16,
    pub panel: u16,
    pub text: u16,
    pub bar: u16,
    pub bar_text: u16,
}

const fn rgb(c: u32) -> u16 {
    ((c >> 8 & 0xf800) | (c >> 5 & 0x07e0) | (c >> 3 & 0x1f)) as u16
}

#[rustfmt::skip]
pub const THEMES: [Theme; 5] = [
    Theme { name: "Dark", back: rgb(0x0a1420), grid: rgb(0x22344a), line: rgb(0xd0dcea), dim: rgb(0x7088a0), high: rgb(0x40e870),
        low: rgb(0x3878b8), unknown: rgb(0xf0a030), float: rgb(0xc070e0), bus: rgb(0x50d0e0), alarm: rgb(0xff4848), accent: rgb(0xffd840),
        panel: rgb(0x142438), text: rgb(0xe8f0f8), bar: rgb(0x1c3450), bar_text: rgb(0xe8f0f8) },
    Theme { name: "Light", back: rgb(0xfbfaf4), grid: rgb(0xd8d8cc), line: rgb(0x202830), dim: rgb(0x708088), high: rgb(0x0a8a30),
        low: rgb(0x5878a8), unknown: rgb(0xc06800), float: rgb(0x9030b0), bus: rgb(0x007888), alarm: rgb(0xd01818), accent: rgb(0xd04800),
        panel: rgb(0xeceade), text: rgb(0x182028), bar: rgb(0x345068), bar_text: rgb(0xffffff) },
    Theme { name: "Retro", back: rgb(0x001000), grid: rgb(0x003808), line: rgb(0x38e050), dim: rgb(0x189028), high: rgb(0xb0ffb0),
        low: rgb(0x188830), unknown: rgb(0xd8e040), float: rgb(0x60b0a0), bus: rgb(0x70ffa0), alarm: rgb(0xffb020), accent: rgb(0xe8ffe8),
        panel: rgb(0x002808), text: rgb(0x68f078), bar: rgb(0x004010), bar_text: rgb(0xa0ffa0) },
    Theme { name: "Contrast", back: 0x0000, grid: rgb(0x404040), line: 0xffff, dim: rgb(0xb0b0b0), high: rgb(0xffff00),
        low: rgb(0x00c8ff), unknown: rgb(0xff9000), float: rgb(0xff60ff), bus: rgb(0x00ffc0), alarm: rgb(0xff3030), accent: rgb(0xffff00),
        panel: 0x0000, text: 0xffff, bar: 0xffff, bar_text: 0x0000 },
    // Only black and white, for E-paper; every state differs in shape.
    Theme { name: "Mono", back: 0xffff, grid: 0xffff, line: 0x0000, dim: 0x0000, high: 0x0000, low: 0x0000, unknown: 0x0000,
        float: 0x0000, bus: 0x0000, alarm: 0x0000, accent: 0x0000, panel: 0xffff, text: 0x0000, bar: 0x0000, bar_text: 0xffff },
];

/// Text assembled on the stack.
pub struct Buf<const N: usize> {
    b: [u8; N],
    n: usize,
}
impl<const N: usize> Buf<N> {
    pub const fn new() -> Self {
        Self { b: [0; N], n: 0 }
    }
    /// Text that does not fit is cut at a character boundary.
    pub fn of(args: fmt::Arguments) -> Self {
        let mut b = Self::new();
        let _ = b.write_fmt(args);
        b
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("")
    }
}
impl<const N: usize> Default for Buf<N> {
    fn default() -> Self {
        Self::new()
    }
}
impl<const N: usize> Write for Buf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            let mut u = [0; 4];
            let u = c.encode_utf8(&mut u).as_bytes();
            let Some(d) = self.b.get_mut(self.n..self.n + u.len()) else { return Err(fmt::Error) };
            d.copy_from_slice(u);
            self.n += u.len();
        }
        Ok(())
    }
}

/// The system face, if the volume has one.
pub struct Fonts<'a> {
    pub face: Option<Ldf1Font<'a>>,
}

/// A pixel buffer showing the part of the 320x320 screen in `area`.
pub struct Gfx<'p, 'b, 'f> {
    pub pb: &'p mut PixelBuffer<'b>,
    pub area: Rect,
    pub fonts: &'f Fonts<'f>,
    pub theme: &'static Theme,
}

pub fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    let c = |v: i32| v.clamp(-8000, 8000) as i16;
    Rect::new(c(x), c(y), c(w), c(h))
}

impl Gfx<'_, '_, '_> {
    /// Draw only inside `r`; false if none of it is visible.
    pub fn clip(&mut self, r: Rect) -> bool {
        let r = r.intersect(self.area);
        self.pb.set_clip(self.pb.transform().apply_rect(r));
        !r.is_empty()
    }
    pub fn visible(&self, x: i32, y: i32, w: i32, h: i32) -> bool {
        let a = self.area;
        x < a.right() && x + w > a.x as i32 && y < a.bottom() && y + h > a.y as i32
    }
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        if w > 0 && h > 0 && self.visible(x, y, w, h) {
            self.pb.fill_rect(rect(x, y, w, h), Color::from_rgb565(c));
        }
    }
    pub fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        self.fill(x, y, w, 1, c);
        self.fill(x, y + h - 1, w, 1, c);
        self.fill(x, y, 1, h, c);
        self.fill(x + w - 1, y, 1, h, c);
    }
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: u16) {
        if x0 == x1 || y0 == y1 {
            self.fill(x0.min(x1), y0.min(y1), (x1 - x0).abs() + 1, (y1 - y0).abs() + 1, c);
        } else if self.visible(x0.min(x1), y0.min(y1), (x1 - x0).abs() + 1, (y1 - y0).abs() + 1) {
            self.pb.draw_line(x0 as i16, y0 as i16, x1 as i16, y1 as i16, Color::from_rgb565(c));
        }
    }
    /// A disc (`fill`) or circle around a pixel.
    pub fn disc(&mut self, x: i32, y: i32, r: i32, fill: bool, c: u16) {
        if !self.visible(x - r, y - r, 2 * r + 1, 2 * r + 1) {
            return;
        }
        let half = |dy: i32| (0..=r).rev().find(|dx| dx * dx + dy * dy <= r * r + r).unwrap_or(0);
        for dy in -r..=r {
            let (w, next) = (half(dy), if dy.abs() == r { 0 } else { half(dy.abs() + 1) });
            if fill {
                self.fill(x - w, y + dy, 2 * w + 1, 1, c);
            } else {
                let n = (w - next).max(1);
                self.fill(x - w, y + dy, n, 1, c);
                self.fill(x + w - n + 1, y + dy, n, 1, c);
                if dy.abs() == r {
                    self.fill(x - w, y + dy, 2 * w + 1, 1, c);
                }
            }
        }
    }
    pub fn small(&mut self, mut x: i32, y: i32, s: &str, c: u16) -> i32 {
        for ch in s.bytes() {
            if self.visible(x, y, 5, 7) {
                let rows = glyph(ch).map(|r| r << 3);
                self.pb.draw_bitmap_1bpp(x as i16, y as i16, 5, 7, &rows, Color::from_rgb565(c), None);
            }
            x += SMALL_W;
        }
        x
    }
    pub fn small_centered(&mut self, x: i32, y: i32, s: &str, c: u16) {
        self.small(x - (s.len() as i32 * SMALL_W - 1) / 2, y - SMALL_H / 2, s, c);
    }
    /// One line in the system face, 16 pixels high; cut at `w`.
    pub fn text(&mut self, x: i32, y: i32, w: i32, s: &str, c: u16) {
        if !self.visible(x, y, w, 16) {
            return;
        }
        match &self.fonts.face {
            Some(f) => {
                let top = y + (16 - f.height() as i32) / 2;
                draw_text(self.pb, f, rect(x, top, w, f.height() as i32), s, Color::from_rgb565(c), None, false);
            }
            None => {
                self.small(x, y + 4, s.get(..(w / SMALL_W) as usize).unwrap_or(s), c);
            }
        }
    }
    pub fn text_width(&self, s: &str) -> i32 {
        self.fonts.face.as_ref().map_or(s.len() as i32 * SMALL_W, |f| measure_text_px(f, s) as i32)
    }
    /// Text over several lines of 16 pixels.
    pub fn paragraph(&mut self, x: i32, y: i32, w: i32, h: i32, s: &str, c: u16) {
        match &self.fonts.face {
            Some(f) => {
                // Break before a word that does not fit; Japanese breaks anywhere.
                let (mut line, mut rest) = (y, s);
                while !rest.is_empty() && line + 16 <= y + h {
                    let cut = break_at(f, rest, w);
                    let (now, later) = rest.split_at(cut);
                    if self.area.y as i32 <= line + 16 && line <= self.area.bottom() {
                        draw_text(self.pb, f, rect(x, line, w, 16), now.trim_end(), Color::from_rgb565(c), None, false);
                    }
                    rest = later.strip_prefix('\n').unwrap_or(later).trim_start_matches(' ');
                    line += 16;
                }
            }
            None => {
                let per = (w / SMALL_W) as usize;
                for (i, l) in s.as_bytes().chunks(per.max(1)).enumerate() {
                    self.small(x, y + i as i32 * 9, core::str::from_utf8(l).unwrap_or("?"), c);
                }
            }
        }
    }
}

fn break_at(f: &Ldf1Font, s: &str, w: i32) -> usize {
    let mut x = 0;
    let mut space = None;
    for (i, c) in s.char_indices() {
        if c == '\n' {
            return i;
        }
        if c == ' ' {
            space = Some(i + 1);
        }
        x += f.glyph_size(c).map_or(8, |g| g.0 as i32);
        if x > w {
            return if c.is_ascii() || c < '\u{2e80}' { space.unwrap_or(i) } else { i }.max(1);
        }
    }
    s.len()
}

/// Virtual time in a readable unit: `85ns`, `1.25us`, `3.004ms`.
pub struct Time(pub u64);
impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (unit, name) = match self.0 {
            0..1_000 => return write!(f, "{}ns", self.0),
            1_000..1_000_000 => (1_000, "us"),
            1_000_000..1_000_000_000 => (1_000_000, "ms"),
            _ => (1_000_000_000, "s"),
        };
        let part = self.0 % unit * 1000 / unit;
        write!(f, "{}", self.0 / unit)?;
        match part {
            0 => {}
            p if p % 100 == 0 => write!(f, ".{}", p / 100)?,
            p if p % 10 == 0 => write!(f, ".{:02}", p / 10)?,
            p => write!(f, ".{p:03}")?,
        }
        f.write_str(name)
    }
}

/// Frequency from millihertz.
pub struct Hertz(pub u64);
impl fmt::Display for Hertz {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (unit, name) = match self.0 {
            0..1_000_000 => (1_000, "Hz"),
            1_000_000..1_000_000_000 => (1_000_000, "kHz"),
            _ => (1_000_000_000, "MHz"),
        };
        write!(f, "{}.{:02}{name}", self.0 / unit, self.0 % unit * 100 / unit)
    }
}
