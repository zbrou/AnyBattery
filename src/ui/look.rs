//! Colours and typefaces.

use crate::config::{Theme, Tint};
use crate::gfx::{Color, Font};
use crate::model::Power;
use crate::win::registry;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};

const PERSONALIZE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const ACCENT: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent";

#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    pub dark: bool,
    /// The user has a high contrast theme, with its own colours.
    pub contrast: bool,
    pub back: Color,
    /// Veil over the blurred background: with it, it is as dark or as light as the panels of Windows.
    pub glass: Color,
    pub text: Color,
    pub soft: Color,
    pub faint: Color,
    pub card: Color,
    pub edge: Color,
    pub control: Color,
    pub control_edge: Color,
    /// Bottom of a control that holds others.
    pub well: Color,
    pub hover: Color,
    pub press: Color,
    pub track: Color,
    pub tint: Color,
    /// Text on top of `tint`.
    pub on_tint: Color,
    pub good: Color,
    pub warning: Color,
    pub critical: Color,
    pub accent: Accent,
}

/// The colour chosen in Windows, for dark backgrounds and for light ones.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Accent {
    pub dark: Color,
    pub light: Color,
}

impl Accent {
    /// The one that Windows comes with.
    pub const FACTORY: Accent = Accent { dark: Color::rgb(0x4cc2ff), light: Color::rgb(0x0067c0) };

    fn of_windows() -> Self {
        registry::bytes(ACCENT, "AccentPalette").filter(|p| p.len() >= 28).map_or(Self::FACTORY, |p| Self::out_of(&p))
    }

    /// Windows keeps shades of four bytes, from light to dark. It uses the second one on dark backgrounds
    /// and the fifth one on light ones, but a battery drawn with some of them could not be seen: then
    /// it is the next one, or no colour at all.
    fn out_of(shades: &[u8]) -> Self {
        let find = |candidates: &[usize], theme: Theme, plain: u32| {
            let under = Color::rgb(palette(theme).card);
            let shade = |n: &usize| shades[n * 4..n * 4 + 3].iter().fold(0, |color, part| color << 8 | *part as u32);
            candidates.iter().map(|n| Color::rgb(shade(n))).find(|c| c.contrast(under) >= 3.0).unwrap_or(Color::rgb(plain))
        };
        Accent { dark: find(&[1, 0], Theme::Dark, 0xf2f2f2), light: find(&[4, 5, 6], Theme::Light, 0x3a3a3a) }
    }
}

/// Levels at which the colour changes.
pub const WARNING: u8 = 20;
pub const CRITICAL: u8 = 10;

/// The few colours that make a theme. Everything else comes out of them.
struct Palette {
    dark: bool,
    back: u32,
    card: u32,
    text: u32,
    /// Its own colour for a healthy battery. Without one, it is the one of Windows.
    tint: Option<u32>,
}

const fn palette(theme: Theme) -> Palette {
    let (dark, back, card, text, tint) = match theme {
        // The greys of Windows 11.
        Theme::Light => (false, 0xf3f3f3, 0xfbfbfb, 0x1b1b1b, None),
        Theme::System | Theme::Dark => (true, 0x202020, 0x2b2b2b, 0xffffff, None),
        Theme::Black => (true, 0x000000, 0x141414, 0xffffff, None),
        Theme::Midnight => (true, 0x0e1424, 0x1a2239, 0xf1f5ff, Some(0x73b7ff)),
        Theme::Forest => (true, 0x0f1a15, 0x1a2a22, 0xf0fbf4, Some(0x5fd395)),
        Theme::Plum => (true, 0x1c1326, 0x2a1e39, 0xfaf4ff, Some(0xc792ff)),
        Theme::Sand => (false, 0xf5eee1, 0xfffbf3, 0x33281a, Some(0xb0561a)),
        Theme::Rose => (false, 0xfcecf2, 0xfff9fb, 0x401a2a, Some(0xcf3a76)),
    };
    Palette { dark, back, card, text, tint }
}

impl Look {
    pub fn new(theme: Theme, tint: Tint) -> Self {
        Self::high_contrast().unwrap_or_else(|| Self::with(resolve(theme), tint, Accent::of_windows()))
    }

    /// Without looking at the settings of Windows.
    pub fn with(theme: Theme, tint: Tint, accent: Accent) -> Self {
        let p = palette(theme);
        let (back, text) = (Color::rgb(p.back), Color::rgb(p.text));
        let (black, white) = (Color::rgb(0), Color::rgb(0xffffff));
        let tint = tint_color(tint, theme, accent);
        let pick = |on_dark: u32, on_light: u32| Color::rgb(if p.dark { on_dark } else { on_light });
        // A low battery is never of the colour of the healthy ones.
        let (orange, red) = (pick(0xffc35c, 0x9d5d00), pick(0xff7b78, 0xc42b1c));
        let (warning, critical) = match tint.hue() {
            Some(20..60) => (red, red),
            Some(..20 | 345..) => (orange, orange),
            _ => (orange, red),
        };
        Look {
            dark: p.dark,
            contrast: false,
            back,
            glass: back.fade(94),
            text,
            soft: text.fade(if p.dark { 77 } else { 74 }),
            faint: text.fade(if p.dark { 46 } else { 62 }),
            card: Color::rgb(p.card),
            edge: black.fade(if p.dark { 12 } else { 7 }),
            control: if p.dark { text.fade(7) } else { white.fade(70) },
            control_edge: text.fade(if p.dark { 9 } else { 14 }),
            well: black.fade(if p.dark { 15 } else { 4 }),
            hover: text.fade(5),
            press: text.fade(9),
            track: text.fade(if p.dark { 14 } else { 12 }),
            tint,
            on_tint: if tint.is_light() { Color::rgb(0x101114) } else { Color::rgb(0xffffff) },
            good: pick(0x6ccb5f, 0x0f7b0f),
            warning,
            critical,
            accent,
        }
    }

    /// The same on top of the blurred background, which shows through the cards too, as in Windows.
    pub fn on_glass(self) -> Self {
        let card = if self.dark { self.text.fade(5) } else { Color::rgb(0xffffff).fade(70) };
        Look { back: self.glass, card, ..self }
    }

    /// The colours of the high contrast theme, when there is one.
    fn high_contrast() -> Option<Self> {
        // SAFETY: the structure says its own size; the other call has no pointers.
        let color = unsafe {
            let mut state: HIGHCONTRASTW = std::mem::zeroed();
            state.cbSize = size_of::<HIGHCONTRASTW>() as u32;
            SystemParametersInfoW(SPI_GETHIGHCONTRAST, state.cbSize, (&raw mut state).cast(), 0);
            if state.dwFlags & HCF_HIGHCONTRASTON == 0 {
                return None;
            }
            |index| {
                let c = GetSysColor(index);
                Color::rgb((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff))
            }
        };
        let (back, text, mark) = (color(COLOR_WINDOW), color(COLOR_WINDOWTEXT), color(COLOR_HIGHLIGHT));
        let clear = mark.is_light() != back.is_light();
        let (tint, on_tint) = if clear { (mark, color(COLOR_HIGHLIGHTTEXT)) } else { (text, back) };
        Some(Look {
            dark: !back.is_light(),
            contrast: true,
            back,
            glass: back,
            text,
            soft: text,
            faint: color(COLOR_GRAYTEXT),
            card: back,
            edge: text,
            control: back,
            control_edge: text,
            well: back,
            hover: mark.fade(35),
            press: mark.fade(55),
            track: text.fade(35),
            tint,
            on_tint,
            good: tint,
            warning: text,
            critical: text,
            accent: Accent::FACTORY,
        })
    }

    /// Colour of a battery at this level.
    pub fn level(&self, percent: u8, power: Power) -> Color {
        match power {
            Power::Charging | Power::Full => self.good,
            Power::OnBattery if percent <= CRITICAL => self.critical,
            Power::OnBattery if percent <= WARNING => self.warning,
            Power::OnBattery => self.tint,
        }
    }
}

/// The theme that has to be drawn: "like Windows" becomes light or dark.
pub fn resolve(theme: Theme) -> Theme {
    if theme != Theme::System {
        return theme;
    }
    if registry::number(PERSONALIZE, "AppsUseLightTheme") == Some(0) { Theme::Dark } else { Theme::Light }
}

/// Colour of a healthy battery. Each one has a version for dark backgrounds and another one for light ones.
pub fn tint_color(tint: Tint, theme: Theme, accent: Accent) -> Color {
    let p = palette(theme);
    if let (Tint::Theme, Some(own)) = (tint, p.tint) {
        return Color::rgb(own);
    }
    let (on_dark, on_light) = match tint {
        Tint::Theme | Tint::Windows => return if p.dark { accent.dark } else { accent.light },
        Tint::Blue => (0x4cc2ff, 0x0067c0),
        Tint::Green => (0x5fd395, 0x107c41),
        Tint::Purple => (0xc792ff, 0x7a35d6),
        Tint::Pink => (0xff8fc7, 0xc2256e),
        Tint::Orange => (0xffa657, 0xb85400),
        Tint::Plain => (0xf2f2f2, 0x3a3a3a),
    };
    Color::rgb(if p.dark { on_dark } else { on_light })
}

/// Whether a theme has a colour of its own.
pub fn has_color(theme: Theme) -> bool {
    palette(theme).tint.is_some()
}

/// Whether the taskbar is light. It can differ from the rest of Windows.
pub fn light_taskbar() -> bool {
    match Look::high_contrast() {
        Some(look) => !look.dark,
        None => registry::number(PERSONALIZE, "SystemUsesLightTheme") == Some(1),
    }
}

/// Whether the user lets Windows draw see-through surfaces.
pub fn transparency() -> bool {
    registry::number(PERSONALIZE, "EnableTransparency") != Some(0)
}

/// Typefaces at one screen scale.
pub struct Fonts {
    pub title: Font,
    pub huge: Font,
    pub strong: Font,
    pub body: Font,
    pub small: Font,
    pub label: Font,
    pub glyph: Font,
    pub action: Font,
    pub bolt: Font,
    pub tiny: Font,
}

pub const TEXT: &[&str] = &["Segoe UI Variable Text", "Segoe UI"];
pub const SEMIBOLD: &[&str] = &["Segoe UI Variable Text Semibold", "Segoe UI Semibold", "Segoe UI"];
const DISPLAY: &[&str] = &["Segoe UI Variable Display Semib", "Segoe UI Semibold", "Segoe UI"];
/// Windows 11 has the first one and Windows 10 the second. Both use the same codes.
pub const SYMBOLS: &[&str] = &["Segoe Fluent Icons", "Segoe MDL2 Assets"];

impl Fonts {
    pub fn new(scale: f32) -> Self {
        let size = |points: f32| (points * scale).round() as i32;
        Fonts {
            title: Font::new(DISPLAY, size(17.0), 600),
            huge: Font::new(DISPLAY, size(30.0), 600),
            strong: Font::new(SEMIBOLD, size(16.0), 600),
            body: Font::new(TEXT, size(14.0), 400),
            small: Font::new(TEXT, size(12.0), 400),
            label: Font::new(SEMIBOLD, size(12.0), 600),
            glyph: Font::new(SYMBOLS, size(20.0), 400),
            action: Font::new(SYMBOLS, size(16.0), 400),
            bolt: Font::new(SYMBOLS, size(12.0), 400),
            tiny: Font::new(SYMBOLS, size(10.0), 400),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_levels_change_colour_unless_charging() {
        let look = Look::with(Theme::Dark, Tint::Blue, Accent::FACTORY);
        assert_eq!(look.level(21, Power::OnBattery), look.tint);
        assert_eq!(look.level(20, Power::OnBattery), look.warning);
        assert_eq!(look.level(10, Power::OnBattery), look.critical);
        assert_eq!(look.level(3, Power::Charging), look.good);
    }

    /// A colour that lets part of the one under it through.
    fn over(color: Color, under: Color) -> Color {
        Color::rgb(color.0 & 0xff_ffff).mix(under, 100 - (color.0 >> 24) * 100 / 255)
    }

    #[test]
    fn everything_can_be_read_in_every_theme() {
        for theme in Theme::ALL {
            for tint in Tint::ALL {
                let look = Look::with(*theme, *tint, Accent::FACTORY);
                for under in [look.back, look.card] {
                    assert!(over(look.text, under).contrast(under) > 7.0, "{theme:?} text");
                    assert!(over(look.soft, under).contrast(under) > 4.5, "{theme:?} soft");
                    for (name, color) in
                        [("tint", look.tint), ("good", look.good), ("warning", look.warning), ("critical", look.critical)]
                    {
                        assert!(color.contrast(under) > 3.6, "{theme:?} {tint:?} {name} {}", color.contrast(under));
                    }
                }
                assert!(look.on_tint.contrast(look.tint) > 4.0, "{theme:?} {tint:?} on tint");
            }
        }
    }

    #[test]
    fn everything_can_be_read_on_the_blurred_background() {
        for theme in Theme::ALL {
            let look = Look::with(*theme, Tint::default(), Accent::FACTORY).on_glass();
            // Measured in Windows 11 with a black window behind and with a white one.
            for behind in if look.dark { [0x3a3a3a, 0x929292] } else { [0x858585, 0xfdfdfd] } {
                let back = over(look.back, Color::rgb(behind));
                // As dark or as light as without it. What is behind can only be guessed, as in Windows.
                let solid = Color::rgb(palette(*theme).back);
                for shift in [16, 8, 0] {
                    let part = |c: Color| (c.0 >> shift & 0xff) as u8;
                    assert!(part(back).abs_diff(part(solid)) <= 10, "{theme:?} {behind:06x} {:06x}", back.0);
                }
                for under in [back, over(look.card, back)] {
                    assert!(over(look.text, under).contrast(under) > 7.0, "{theme:?} {behind:06x} text");
                    assert!(over(look.soft, under).contrast(under) > 4.5, "{theme:?} {behind:06x} soft");
                    for color in [look.tint, look.good, look.warning, look.critical] {
                        assert!(color.contrast(under) > 3.0, "{theme:?} {behind:06x} {:06x}", color.0);
                    }
                }
            }
        }
    }

    /// Eight shades made out of a colour in the way of Windows, more or less.
    fn shades(color: u32) -> Vec<u8> {
        let (color, white, black) = (Color::rgb(color), Color::rgb(0xffffff), Color::rgb(0));
        let all = [color.mix(white, 60), color.mix(white, 40), color.mix(white, 20), color];
        let all = all.into_iter().chain([color.mix(black, 20), color.mix(black, 40), color.mix(black, 60), color]);
        all.flat_map(|c| [(c.0 >> 16) as u8, (c.0 >> 8) as u8, c.0 as u8, 0]).collect()
    }

    #[test]
    fn takes_the_shades_that_windows_uses() {
        let blue = [0x99ebff, 0x4cc2ff, 0x0091f8, 0x0078d4, 0x0067c0, 0x003e92, 0x001a68, 0xf7630c];
        let blue: Vec<u8> = blue.iter().flat_map(|c: &u32| [(c >> 16) as u8, (c >> 8) as u8, *c as u8, 0]).collect();
        assert_eq!(Accent::out_of(&blue), Accent::FACTORY);
    }

    #[test]
    fn any_colour_of_windows_can_be_seen_and_is_not_an_alarm() {
        for color in (0..0x1000000).step_by(4_099).chain([0, 0xffffff, 0xbfbfbf, 0xe81123, 0xff8c00, 0xffb900]) {
            let accent = Accent::out_of(&shades(color));
            for theme in [Theme::Light, Theme::Dark] {
                let look = Look::with(theme, Tint::default(), accent);
                assert!(look.tint.contrast(look.card) >= 3.0, "{color:06x} {theme:?}");
                assert!(look.on_tint.contrast(look.tint) > 4.0, "{color:06x} {theme:?} {}", look.on_tint.contrast(look.tint));
                if let Some(hue) = look.tint.hue() {
                    for low in [look.warning, look.critical] {
                        let apart = (low.hue().unwrap() - hue).rem_euclid(360);
                        assert!(apart.min(360 - apart) >= 14, "{color:06x} {theme:?}: {hue} and {:?}", low.hue());
                    }
                }
            }
        }
    }
}
