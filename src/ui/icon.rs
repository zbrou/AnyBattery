//! The drawing next to the clock.

use super::{look, symbol};
use crate::config::{IconStyle, Theme, Tint};
use crate::gfx::{Align, Canvas, Color, Font, Rect, TextPainter};
use crate::model::{Kind, Power};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Everything the drawing depends on. Two equal ones give the same picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Glyph {
    pub style: IconStyle,
    pub level: Option<u8>,
    pub power: Power,
    pub kind: Kind,
    /// Side in pixels, as Windows asks for it.
    pub size: i32,
    pub light_taskbar: bool,
}

impl Glyph {
    fn ink(&self) -> Color {
        Color::rgb(if self.light_taskbar { 0x1b1b1b } else { 0xffffff })
    }

    /// The taskbar only gets colour when there is something to say.
    fn fill(&self) -> Color {
        let theme = if self.light_taskbar { Theme::Light } else { Theme::Dark };
        let look = look::Look { tint: self.ink(), ..look::Look::with(theme, Tint::Plain, look::Accent::FACTORY) };
        look.level(self.level.unwrap_or(100), self.power)
    }
}

pub fn draw(pen: &mut TextPainter, glyph: &Glyph) -> Option<Canvas> {
    let size = glyph.size.clamp(16, 128);
    let mut canvas = Canvas::new(size, size)?;
    canvas.clear(Color::CLEAR);
    match glyph.style {
        IconStyle::Battery => battery(&mut canvas, glyph),
        IconStyle::Number => number(&mut canvas, pen, glyph),
        IconStyle::Ring => ring(&mut canvas, glyph),
        IconStyle::Device => device(&mut canvas, pen, glyph),
    }
    Some(canvas)
}

fn battery(canvas: &mut Canvas, glyph: &Glyph) {
    let unit = canvas.width as f32 / 16.0;
    let snap = |v: f32| (v * unit).round();
    let line = unit.floor().max(1.0);
    // Almost empty: the whole battery changes colour, since what is left inside is too small to see.
    let alarm = glyph.power == Power::OnBattery && glyph.level.is_some_and(|l| l <= look::CRITICAL);
    let ink = if alarm { glyph.fill() } else { glyph.ink() };
    let body = Rect::new(0.0, snap(3.0), snap(14.0), snap(13.0) - snap(3.0));
    canvas.stroke(body, 2.6 * unit, line, ink);
    canvas.fill(
        Rect::new(body.right() + line * 0.4, snap(6.0), snap(16.0) - body.right() - line * 0.4, snap(10.0) - snap(6.0)),
        0.8 * unit,
        ink,
    );
    let inside = body.inset(line * 2.0);
    match glyph.level {
        Some(level) if level > 0 => {
            let width = (inside.w * level as f32 / 100.0).round().max(line * 2.0);
            canvas.fill(Rect::new(inside.x, inside.y, width, inside.h), 0.9 * unit, glyph.fill());
        }
        Some(_) => {}
        None => {
            // A dash: there is no level to show.
            let dash = Rect::new(
                (inside.x + inside.w / 2.0 - snap(2.0)).round(),
                (body.y + (body.h - line) / 2.0).floor(),
                snap(4.0),
                line,
            );
            canvas.fill(dash, 0.0, ink);
        }
    }
}

fn number(canvas: &mut Canvas, pen: &mut TextPainter, glyph: &Glyph) {
    let side = canvas.width as f32;
    let text = glyph.level.map_or("–".to_string(), |level| level.to_string());
    let height = if text.len() > 2 { 0.66 } else { 0.94 };
    let font = Font::new(&["Segoe UI Semibold", "Segoe UI"], (side * height).round() as i32, 600);
    let color = if glyph.level.is_some() { glyph.fill() } else { glyph.ink() };
    // A little wider than the icon, so that the letters are never cut with an ellipsis.
    let area = Rect::new(-side / 2.0, -side / 4.0, side * 2.0, side * 1.5);
    pen.line(canvas, &font, &text, area, Align::Center, color);
}

fn ring(canvas: &mut Canvas, glyph: &Glyph) {
    let side = canvas.width as f32;
    let thickness = (side * 0.17).max(2.0);
    let radius = side / 2.0 - thickness / 2.0 - 0.25;
    canvas.arc(side / 2.0, side / 2.0, radius, thickness, 1.0, glyph.ink().fade(32));
    if let Some(level) = glyph.level.filter(|l| *l > 0) {
        canvas.arc(side / 2.0, side / 2.0, radius, thickness, level as f32 / 100.0, glyph.fill());
    }
}

fn device(canvas: &mut Canvas, pen: &mut TextPainter, glyph: &Glyph) {
    let side = canvas.width as f32;
    let unit = side / 16.0;
    let snap = |v: f32| (v * unit).round();
    let font = Font::new(look::SYMBOLS, snap(13.0) as i32, 400);
    let area = Rect::new(-side / 2.0, -snap(0.8), side * 2.0, snap(15.0));
    pen.line(canvas, &font, symbol::of(glyph.kind), area, Align::Center, glyph.ink());
    let track = Rect::new(snap(1.0), side - snap(2.0), side - 2.0 * snap(1.0), snap(2.0));
    canvas.fill(track, unit, glyph.ink().fade(32));
    if let Some(level) = glyph.level.filter(|l| *l > 0) {
        canvas.fill(Rect::new(track.x, track.y, (track.w * level as f32 / 100.0).max(snap(2.0)), track.h), unit, glyph.fill());
    }
}

/// Turn a drawing into an icon. The caller destroys it.
pub fn to_handle(canvas: &Canvas) -> Option<HICON> {
    let (width, height) = (canvas.width, canvas.height);
    // Icons want the plain colour next to the transparency, not multiplied by it.
    let mut plain = Canvas::new(width, height)?;
    for (target, source) in plain.pixels_mut().iter_mut().zip(canvas.pixels()) {
        let alpha = source >> 24;
        let channel = |shift: u32| ((source >> shift & 0xff) * 255 + alpha / 2).checked_div(alpha).unwrap_or(0).min(255) << shift;
        *target = alpha << 24 | channel(16) | channel(8) | channel(0);
    }
    plain.pixels(); // finishes pending drawing
    // An all-zero mask: the real transparency is in the colour bitmap.
    let mask_bits = vec![0u8; ((width as usize).div_ceil(16) * 2) * height as usize];
    // SAFETY: the mask covers width x height at one bit per pixel; both bitmaps are copied by the call.
    unsafe {
        let mask = CreateBitmap(width, height, 1, 1, mask_bits.as_ptr().cast());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: plain.bitmap() };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask);
        (!icon.is_null()).then_some(icon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx};

    #[test]
    fn half_transparent_icons_keep_their_colour() {
        let mut picture = Canvas::new(16, 16).unwrap();
        picture.clear(Color(0x80ffffff));
        let icon = to_handle(&picture).unwrap();
        let mut target = Canvas::new(16, 16).unwrap();
        target.clear(Color::rgb(0));
        // SAFETY: valid icon and context.
        unsafe {
            DrawIconEx(target.dc(), 0, 0, icon, 16, 16, 0, std::ptr::null_mut(), DI_NORMAL);
            DestroyIcon(icon);
        }
        let level = target.pixels()[8 * 16 + 8] & 0xff;
        assert!((0x7e..=0x82).contains(&level), "Windows blended to {level:02x}");
    }

    #[test]
    fn every_style_draws_something_at_every_size() {
        let mut pen = TextPainter::new();
        for style in IconStyle::ALL {
            for size in [16, 20, 24, 32, 48] {
                for level in [None, Some(0), Some(7), Some(100)] {
                    let glyph =
                        Glyph { style: *style, level, power: Power::OnBattery, kind: Kind::Mouse, size, light_taskbar: false };
                    let picture = draw(&mut pen, &glyph).unwrap();
                    assert!(picture.pixels().iter().any(|p| p >> 24 > 60), "{glyph:?}");
                }
            }
        }
    }
}
