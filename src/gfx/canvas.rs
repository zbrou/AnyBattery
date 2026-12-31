use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Gdi::*;

/// Colour with straight alpha, written as 0xAARRGGBB.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Color(pub u32);

impl Color {
    pub const CLEAR: Color = Color(0);

    pub const fn rgb(value: u32) -> Self {
        Color(0xff00_0000 | value)
    }

    const fn channel(self, shift: u32) -> u32 {
        self.0 >> shift & 0xff
    }

    /// Whether dark text reads better than white text on top of it.
    pub fn is_light(self) -> bool {
        self.contrast(Color::rgb(0)) > self.contrast(Color::rgb(0xffffff))
    }

    /// Angle in the colour wheel, from 0 to 359. Red is 0 and orange is 30. Greys have none.
    pub fn hue(self) -> Option<i32> {
        let [r, g, b] = [16, 8, 0].map(|shift| self.channel(shift) as i32);
        let most = r.max(g).max(b);
        let range = most - r.min(g).min(b);
        if range == 0 || range * 4 < most {
            return None;
        }
        let angle = match most {
            _ if most == r => (g - b) * 60 / range,
            _ if most == g => 120 + (b - r) * 60 / range,
            _ => 240 + (r - g) * 60 / range,
        };
        Some(angle.rem_euclid(360))
    }

    /// How well two opaque colours can be told apart, from 1 to 21, as the WCAG defines it.
    pub fn contrast(self, other: Color) -> f32 {
        let light = |c: Color| {
            let part = |shift| {
                let v = c.channel(shift) as f32 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
        };
        let (a, b) = (light(self), light(other));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Same colour, `percent` as opaque.
    pub const fn fade(self, percent: u32) -> Self {
        Color(self.0 & 0x00ff_ffff | (self.channel(24) * percent / 100) << 24)
    }

    /// Blend towards `other`: 0 keeps this colour, 100 gives the other one.
    pub fn mix(self, other: Color, percent: u32) -> Self {
        let channel = |shift| (self.channel(shift) * (100 - percent) + other.channel(shift) * percent) / 100;
        Color(channel(24) << 24 | channel(16) << 16 | channel(8) << 8 | channel(0))
    }
}

/// Rectangle in device pixels. Fractions are allowed and get smooth edges.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn inset(&self, by: f32) -> Rect {
        Rect::new(self.x + by, self.y + by, self.w - 2.0 * by, self.h - 2.0 * by)
    }
}

/// Premultiplied BGRA picture that GDI can also draw from.
pub struct Canvas {
    pub width: i32,
    pub height: i32,
    /// Rows that can be drawn on, see [`Canvas::clip`].
    top: i32,
    bottom: i32,
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        // SAFETY: every handle is checked and released in `drop`.
        unsafe {
            let info = bitmap_info(width, height);
            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                DeleteObject(bitmap);
                return None;
            }
            let previous = SelectObject(dc, bitmap);
            Some(Canvas { width, height, top: 0, bottom: height, dc, bitmap, previous, bits: bits.cast() })
        }
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub fn bitmap(&self) -> HBITMAP {
        self.bitmap
    }

    pub fn pixels(&self) -> &[u32] {
        // SAFETY: the DIB section holds width * height pixels and lives as long as `self`.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.width * self.height) as usize)
        }
    }

    pub fn pixels_mut(&mut self) -> &mut [u32] {
        // SAFETY: as above, and `&mut self` makes the access exclusive.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize)
        }
    }

    /// Leave everything outside these rows untouched from now on.
    pub fn clip(&mut self, top: i32, bottom: i32) {
        self.top = top.clamp(0, self.height);
        self.bottom = bottom.clamp(self.top, self.height);
    }

    /// Like [`Canvas::clip`], inside the rows that were left. Returns those.
    pub fn narrow(&mut self, top: i32, bottom: i32) -> (i32, i32) {
        let before = (self.top, self.bottom);
        self.clip(top.max(before.0), bottom.min(before.1));
        before
    }

    pub fn clear(&mut self, color: Color) {
        let value = premultiply(color, 255);
        self.pixels_mut().fill(value);
    }

    /// Copy to a window or another device context, transparency included.
    pub(crate) fn present(&self, target: HDC) {
        // SAFETY: both contexts are valid for the duration of the call.
        unsafe { BitBlt(target, 0, 0, self.width, self.height, self.dc, 0, 0, SRCCOPY) };
    }

    /// Run `coverage` for each pixel centre inside `area` and blend `color` with the result (0.0 to 1.0).
    fn shade(&mut self, area: Rect, color: Color, coverage: impl Fn(f32, f32) -> f32) {
        let width = self.width;
        let left = (area.x.floor() as i32 - 1).clamp(0, width);
        let right = (area.right().ceil() as i32 + 1).clamp(0, width);
        let top = (area.y.floor() as i32 - 1).clamp(self.top, self.bottom);
        let bottom = (area.bottom().ceil() as i32 + 1).clamp(self.top, self.bottom);
        let pixels = self.pixels_mut();
        for y in top..bottom {
            for x in left..right {
                let amount = coverage(x as f32 + 0.5, y as f32 + 0.5);
                if amount > 0.0 {
                    let level = (amount.min(1.0) * 255.0 + 0.5) as u32;
                    blend(&mut pixels[(y * width + x) as usize], color, level);
                }
            }
        }
    }

    /// Filled rectangle with round corners.
    pub fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        self.shade(r, color, |x, y| 0.5 - rounded_distance(r, radius, x, y));
    }

    /// Left part of a filled rectangle with round corners, cut straight at `until`.
    pub fn fill_until(&mut self, r: Rect, radius: f32, until: f32, color: Color) {
        self.shade(r, color, |x, y| (0.5 - rounded_distance(r, radius, x, y)).min(1.0) * (until - x + 0.5).clamp(0.0, 1.0));
    }

    /// Draw another picture on top.
    pub fn paste(&mut self, picture: &Canvas, left: i32, top: i32) {
        let (width, rows) = (self.width, top.max(self.top)..(top + picture.height).min(self.bottom));
        let columns = left.max(0)..(left + picture.width).min(width);
        let source = picture.pixels();
        let pixels = self.pixels_mut();
        for y in rows {
            for x in columns.clone() {
                let new = source[((y - top) * picture.width + x - left) as usize];
                cover(&mut pixels[(y * width + x) as usize], new);
            }
        }
    }

    /// Outline that stays inside the rectangle.
    pub fn stroke(&mut self, r: Rect, radius: f32, thickness: f32, color: Color) {
        self.shade(r, color, |x, y| {
            let distance = rounded_distance(r, radius, x, y);
            (0.5 - distance).clamp(0.0, 1.0) - (0.5 - distance - thickness).clamp(0.0, 1.0)
        });
    }

    /// Arc with round ends, clockwise from twelve o'clock. `turns` goes from 0.0 to 1.0.
    pub fn arc(&mut self, cx: f32, cy: f32, radius: f32, thickness: f32, turns: f32, color: Color) {
        let half = thickness / 2.0;
        let outer = radius + half;
        let area = Rect::new(cx - outer, cy - outer, outer * 2.0, outer * 2.0);
        if turns >= 1.0 {
            self.shade(area, color, |x, y| 0.5 - ((x - cx).hypot(y - cy) - radius).abs() + half);
            return;
        }
        // Work in a frame where the arc is symmetric around the vertical axis.
        let aperture = std::f32::consts::PI * turns.max(0.0);
        let (sin, cos) = aperture.sin_cos();
        self.shade(area, color, |x, y| {
            let (dx, dy) = (x - cx, cy - y);
            let across = (dx * cos - dy * sin).abs();
            let along = dx * sin + dy * cos;
            let distance = if cos * across > sin * along {
                (across - sin * radius).hypot(along - cos * radius)
            } else {
                (across.hypot(along) - radius).abs()
            };
            0.5 - distance + half
        });
    }

    /// Blend a picture of coverage values, as produced by the text painter.
    pub fn mask(&mut self, left: i32, top: i32, width: i32, height: i32, mask: impl Fn(i32, i32) -> u32, color: Color) {
        let canvas_width = self.width;
        let rows = top.max(self.top)..(top + height).min(self.bottom);
        let pixels = self.pixels_mut();
        for y in rows {
            for x in left.max(0)..(left + width).min(canvas_width) {
                let level = mask(x - left, y - top);
                if level > 0 {
                    blend(&mut pixels[(y * canvas_width + x) as usize], color, level);
                }
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: created in `new`, released once.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

pub(super) fn bitmap_info(width: i32, height: i32) -> BITMAPINFO {
    // SAFETY: plain data, all zero is valid.
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = -height; // top row first
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info
}

/// Signed distance from a point to a rounded rectangle: negative inside.
fn rounded_distance(r: Rect, radius: f32, x: f32, y: f32) -> f32 {
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let dx = (x - r.x - r.w / 2.0).abs() - r.w / 2.0 + radius;
    let dy = (y - r.y - r.h / 2.0).abs() - r.h / 2.0 + radius;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius
}

fn divide(value: u32) -> u32 {
    (value + 128 + ((value + 128) >> 8)) >> 8
}

fn premultiply(color: Color, coverage: u32) -> u32 {
    let alpha = divide(color.channel(24) * coverage);
    alpha << 24
        | divide(color.channel(16) * alpha) << 16
        | divide(color.channel(8) * alpha) << 8
        | divide(color.channel(0) * alpha)
}

fn blend(pixel: &mut u32, color: Color, coverage: u32) {
    cover(pixel, premultiply(color, coverage));
}

/// Put a premultiplied colour on top of a pixel.
fn cover(pixel: &mut u32, source: u32) {
    let keep = 255 - (source >> 24);
    if keep == 255 {
        return;
    }
    let old = *pixel;
    let channel = |shift: u32| divide((old >> shift & 0xff) * keep) << shift;
    *pixel = source + if keep == 0 { 0 } else { channel(24) | channel(16) | channel(8) | channel(0) };
}

// Silences the unused import on builds where GDI hands back null handles only.
const _: *const c_void = null();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_fill_is_exact() {
        let mut c = Canvas::new(8, 8).unwrap();
        c.clear(Color::CLEAR);
        c.fill(Rect::new(2.0, 2.0, 4.0, 4.0), 0.0, Color::rgb(0x336699));
        assert_eq!(c.pixels()[2 * 8 + 2], 0xff336699);
        assert_eq!(c.pixels()[5 * 8 + 5], 0xff336699);
        assert_eq!(c.pixels()[8 + 2], 0);
        assert_eq!(c.pixels()[2 * 8 + 6], 0);
    }

    #[test]
    fn blending_never_overflows() {
        let mut c = Canvas::new(1, 1).unwrap();
        c.clear(Color(0x80ffffff));
        for _ in 0..40 {
            c.fill(Rect::new(0.0, 0.0, 1.0, 1.0), 0.0, Color(0x40ffffff));
        }
        let p = c.pixels()[0];
        assert!(p >> 24 >= p & 0xff, "colour must stay within its alpha: {p:08x}");
    }

    #[test]
    fn arc_covers_the_right_side_first() {
        let mut c = Canvas::new(40, 40).unwrap();
        c.clear(Color::CLEAR);
        c.arc(20.0, 20.0, 15.0, 4.0, 0.25, Color::rgb(0xffffff));
        let at = |x: i32, y: i32| c.pixels()[(y * 40 + x) as usize] >> 24;
        assert!(at(30, 9) > 200, "upper right belongs to the first quarter");
        assert_eq!(at(9, 9), 0);
        assert_eq!(at(30, 30), 0);
    }
}
