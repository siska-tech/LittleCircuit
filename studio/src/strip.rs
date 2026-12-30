//! Eight painted rows. The display takes one full-width row per transfer;
//! painting the scene once per eight rows instead of once per row saves
//! most of the work.
use crate::{Fonts, Studio, World, paint};
use littledors_gui::render::{Color, PixelBuffer, Rect, Transform2D};
use littledors_sdk::display::Format;

const ROWS: i32 = 8;

pub struct Strip {
    bytes: [u8; 320 * 2 * ROWS as usize],
    area: Rect,
}

impl Strip {
    pub const fn new() -> Self {
        Self { bytes: [0; 320 * 2 * ROWS as usize], area: Rect::new(0, 0, 0, 0) }
    }

    /// Forget the rows. Required whenever a display region is finished:
    /// later changes always start a new region.
    pub fn clear(&mut self) {
        self.area = Rect::new(0, 0, 0, 0);
    }

    /// Paint `band` into `pb` (screen coordinates).
    pub fn band(&mut self, s: &Studio, w: &World, fonts: &Fonts, pb: &mut PixelBuffer, band: Rect) {
        if band.h as i32 >= ROWS / 2 {
            return paint(s, w, fonts, pb, band);
        }
        if self.area.intersect(band) != band {
            let rows = ROWS.min(320 - band.y as i32) as i16;
            self.area = Rect::new(band.x, band.y, band.w, rows);
            let len = band.w as usize * 2 * rows as usize;
            let Ok(mut own) = PixelBuffer::new(&mut self.bytes[..len], Format::Rgb565, band.w as u16, rows as u16) else { return };
            own.set_transform(Transform2D::translate(-band.x, -band.y));
            paint(s, w, fonts, &mut own, self.area);
        }
        let stride = self.area.w as usize * 2;
        for y in band.y..band.y + band.h {
            let from = (y - self.area.y) as usize * stride + (band.x - self.area.x) as usize * 2;
            let row = &self.bytes[from..from + band.w as usize * 2];
            // Rows are mostly long runs of one colour.
            let mut start = 0;
            while let Some(first) = row.get(start * 2..start * 2 + 2) {
                let value = u16::from_le_bytes([first[0], first[1]]);
                let mut n = 1;
                while row.get((start + n) * 2..(start + n) * 2 + 2).is_some_and(|p| u16::from_le_bytes([p[0], p[1]]) == value) {
                    n += 1;
                }
                let c = Color::from_rgb565(value);
                pb.fill_rect(Rect::new(band.x + start as i16, y, n as i16, 1), c);
                start += n;
            }
        }
    }
}

impl Default for Strip {
    fn default() -> Self {
        Self::new()
    }
}
