use super::canvas::bitmap_info;
use super::{Canvas, Color, Rect};
use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One size and weight of a typeface.
pub struct Font(HFONT);

impl Font {
    /// The first of `families` that is installed. `size` is in pixels.
    pub fn new(families: &[&str], size: i32, weight: i32) -> Self {
        // SAFETY: plain GDI calls on local data.
        unsafe {
            let mut wanted: LOGFONTW = std::mem::zeroed();
            wanted.lfHeight = -size;
            wanted.lfWeight = weight;
            wanted.lfCharSet = DEFAULT_CHARSET as _;
            wanted.lfQuality = CLEARTYPE_NATURAL_QUALITY as _;
            let dc = CreateCompatibleDC(null_mut());
            let mut font = null_mut();
            for (index, family) in families.iter().enumerate() {
                wanted.lfFaceName = [0; 32];
                for (slot, unit) in wanted.lfFaceName[..31].iter_mut().zip(family.encode_utf16()) {
                    *slot = unit;
                }
                font = CreateFontIndirectW(&wanted);
                // GDI silently substitutes missing fonts, so ask which one we got.
                let previous = SelectObject(dc, font);
                let mut face = [0u16; 64];
                let length = GetTextFaceW(dc, face.len() as i32, face.as_mut_ptr());
                SelectObject(dc, previous);
                // It can be longer than what fits in a LOGFONT.
                let got = String::from_utf16_lossy(&face[..(length.max(1) - 1).min(31) as usize]);
                if got.eq_ignore_ascii_case(family) || index + 1 == families.len() {
                    break;
                }
                DeleteObject(font);
            }
            DeleteDC(dc);
            Font(font)
        }
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: owned handle.
        unsafe { DeleteObject(self.0) };
    }
}

/// Draws text with GDI into a private bitmap and copies it with real transparency.
pub struct TextPainter {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}

impl TextPainter {
    pub fn new() -> Self {
        // SAFETY: a memory context without a bitmap is valid; `reserve` adds one.
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        let mut pen = TextPainter { dc, bitmap: null_mut(), previous: null_mut(), bits: null_mut(), width: 0, height: 0 };
        pen.reserve(1, 1);
        pen
    }

    fn reserve(&mut self, width: i32, height: i32) -> bool {
        if width <= self.width && height <= self.height {
            return !self.bits.is_null();
        }
        let (width, height) = (width.max(self.width), height.max(self.height));
        self.release();
        // SAFETY: the old bitmap was released above; the new one is checked.
        unsafe {
            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(self.dc, &bitmap_info(width, height), DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                return false;
            }
            self.previous = SelectObject(self.dc, bitmap);
            self.bitmap = bitmap;
            self.bits = bits.cast();
            (self.width, self.height) = (width, height);
            SetBkMode(self.dc, TRANSPARENT as _);
            SetTextColor(self.dc, 0x00ff_ffff);
        }
        true
    }

    fn release(&mut self) {
        if !self.bitmap.is_null() {
            // SAFETY: the bitmap is ours and is taken out of the context first.
            unsafe {
                SelectObject(self.dc, self.previous);
                DeleteObject(self.bitmap);
            }
            self.bitmap = null_mut();
            self.bits = null_mut();
            (self.width, self.height) = (0, 0);
        }
    }

    /// Size in pixels of one line of text.
    pub fn measure(&self, font: &Font, text: &str) -> (i32, i32) {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE { cx: 0, cy: 0 };
        // SAFETY: buffer and length match.
        unsafe {
            let previous = SelectObject(self.dc, font.0);
            GetTextExtentPoint32W(self.dc, units.as_ptr(), units.len() as i32, &mut size);
            SelectObject(self.dc, previous);
        }
        (size.cx, size.cy)
    }

    /// Height of a paragraph wrapped to `width`.
    pub fn measure_wrapped(&self, font: &Font, text: &str, width: i32) -> i32 {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        let mut area = RECT { left: 0, top: 0, right: width, bottom: 0 };
        // SAFETY: buffer and length match.
        unsafe {
            let previous = SelectObject(self.dc, font.0);
            DrawTextW(self.dc, units.as_mut_ptr(), units.len() as i32, &mut area, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(self.dc, previous);
        }
        area.bottom
    }

    /// One line, centred vertically, cut with an ellipsis when it does not fit.
    pub fn line(&mut self, canvas: &mut Canvas, font: &Font, text: &str, area: Rect, align: Align, color: Color) {
        let align = match align {
            Align::Left => DT_LEFT,
            Align::Center => DT_CENTER,
            Align::Right => DT_RIGHT,
        };
        self.draw(canvas, font, text, area, align | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX, color);
    }

    /// Several lines, wrapped to the width of `area` and cut with an ellipsis at its last whole line.
    pub fn paragraph(&mut self, canvas: &mut Canvas, font: &Font, text: &str, area: Rect, align: Align, color: Color) {
        let align = if align == Align::Center { DT_CENTER } else { DT_LEFT };
        self.draw(canvas, font, text, area, align | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS | DT_NOPREFIX, color);
    }

    fn draw(&mut self, canvas: &mut Canvas, font: &Font, text: &str, area: Rect, format: DRAW_TEXT_FORMAT, color: Color) {
        let (left, top) = (area.x.round() as i32, area.y.round() as i32);
        let (width, height) = (area.right().round() as i32 - left, area.bottom().round() as i32 - top);
        if text.is_empty() || width <= 0 || height <= 0 || !self.reserve(width, height) {
            return;
        }
        let mut units: Vec<u16> = text.encode_utf16().collect();
        let mut target = RECT { left: 0, top: 0, right: width, bottom: height };
        // SAFETY: the scratch bitmap is at least width x height; GdiFlush ends all drawing before we read it.
        let pixels = unsafe {
            let all = std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize);
            for row in all.chunks_exact_mut(self.width as usize).take(height as usize) {
                row[..width as usize].fill(0);
            }
            let previous = SelectObject(self.dc, font.0);
            DrawTextW(self.dc, units.as_mut_ptr(), units.len() as i32, &mut target, format);
            SelectObject(self.dc, previous);
            GdiFlush();
            &*all
        };
        let stride = self.width;
        // White letters on black: the three sub-pixels average into a smooth grey coverage value.
        canvas.mask(
            left,
            top,
            width,
            height,
            |x, y| {
                let p = pixels[(y * stride + x) as usize];
                ((p >> 16 & 0xff) + (p >> 8 & 0xff) + (p & 0xff)) / 3
            },
            color,
        );
    }
}

impl Default for TextPainter {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TextPainter {
    fn drop(&mut self) {
        self.release();
        // SAFETY: owned context.
        unsafe { DeleteDC(self.dc) };
    }
}
