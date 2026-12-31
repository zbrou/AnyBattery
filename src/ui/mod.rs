//! The panel. Each frame is drawn from scratch by plain functions that also say
//! which areas can be pressed, so there is no widget tree to keep in sync.

pub mod icon;
mod list;
pub mod look;
mod settings;

use crate::config::{Config, IconStyle, Theme, Tint, View};
use crate::gfx::{Align, Canvas, Color, Font, Rect, TextPainter};
use crate::i18n::Texts;
use crate::model::{Kind, Power, Trust};
use look::{Fonts, Look};

/// Width of the panel. All measures here are in 1/96 inch and get scaled to the screen.
pub const WIDTH: f32 = 348.0;
const MARGIN: f32 = 12.0;
const INNER: f32 = WIDTH - 2.0 * MARGIN;

/// What the user can do with the mouse or the keyboard.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Action {
    Refresh,
    Settings(Tab),
    Back,
    /// Menu of a device.
    Device(String),
    /// Show or hide a device.
    Eye(String),
    /// List of values of an option.
    Pick(Pick),
    Flip(Switch),
    Style(View),
    Theme(Theme),
    Tint(Tint),
    Icon(IconStyle),
    Report,
    Website,
    CloseTip,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    Size,
    Detail,
    Order,
    IconSource,
    Low,
    Every,
    Language,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Switch {
    Glass,
    Full,
    Startup,
    /// The icon next to the clock.
    Beside,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Button,
    Switch(bool),
    Choice(bool),
    Menu,
}

/// Something that can be pressed.
#[derive(Clone, PartialEq, Debug)]
pub struct Region {
    pub area: Rect,
    pub action: Action,
    pub role: Role,
    /// What a screen reader says.
    pub name: String,
}

/// A device as the panel shows it.
#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub level: Option<u8>,
    pub trust: Trust,
    pub power: Power,
    /// Answered in the last check.
    pub online: bool,
    pub hidden: bool,
    pub caption: String,
}

impl Row {
    /// The percentage as text, with a sign in front when it is an approximation.
    pub fn percent(&self) -> String {
        match (self.level, self.trust) {
            (None, _) => "–".to_string(),
            (Some(level), Trust::Exact) => format!("{level} %"),
            (Some(level), Trust::Voltage | Trust::Steps) => format!("≈ {level} %"),
        }
    }

    /// Needs to be charged.
    pub fn is_low(&self) -> bool {
        self.online && self.power == Power::OnBattery && self.level.is_some_and(|l| l <= look::WARNING)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    General,
    Look,
    Icon,
    Devices,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::General, Tab::Look, Tab::Icon, Tab::Devices];
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    List,
    Settings(Tab),
}

/// Everything a frame depends on.
pub struct Scene<'a> {
    pub page: Page,
    /// Devices in the list.
    pub rows: &'a [Row],
    /// Those and the hidden ones.
    pub all: &'a [Row],
    pub config: &'a Config,
    pub texts: &'a Texts,
    /// A check is under way.
    pub busy: bool,
    /// The first check has finished.
    pub ready: bool,
    pub startup: bool,
    /// The icon is next to the clock. Nothing if this Windows does not let programs choose.
    pub beside: Option<bool>,
    /// This version of Windows can blur what is behind.
    pub glass: bool,
    pub light_taskbar: bool,
    /// Something to tell at the bottom of the list.
    pub tip: bool,
    /// Device being renamed and the name typed so far.
    pub edit: Option<(&'a str, &'a str)>,
}

/// Where the pointer and the keyboard are, as positions in the list of regions.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Pointer {
    pub hot: Option<usize>,
    pub down: Option<usize>,
    pub focus: Option<usize>,
}

/// Corners of what is inside the panel. Windows uses 4 there and 8 for the panel itself.
const CORNER: f32 = 4.0;

struct Ui<'a> {
    canvas: Option<&'a mut Canvas>,
    pen: &'a mut TextPainter,
    fonts: &'a Fonts,
    look: &'a Look,
    scale: f32,
    pointer: Pointer,
    regions: Vec<Region>,
}

/// Result of drawing a frame.
pub struct Frame {
    pub regions: Vec<Region>,
    /// Height of everything, also of what does not fit.
    pub height: f32,
    /// Height of the part that never scrolls.
    pub header: f32,
}

/// How to draw, apart from what.
pub struct Paper<'a> {
    pub fonts: &'a Fonts,
    pub look: &'a Look,
    pub scale: f32,
    pub pointer: Pointer,
    pub scroll: f32,
}

/// Draw `scene`. Without a canvas it only measures.
pub fn draw(canvas: Option<&mut Canvas>, pen: &mut TextPainter, paper: &Paper, scene: &Scene) -> Frame {
    let mut ui =
        Ui { canvas, pen, fonts: paper.fonts, look: paper.look, scale: paper.scale, pointer: paper.pointer, regions: Vec::new() };
    let (header, height) = match scene.page {
        Page::List => list::draw(&mut ui, scene, paper.scroll),
        Page::Settings(tab) => settings::draw(&mut ui, scene, tab, paper.scroll),
    };
    Frame { regions: ui.regions, height, header }
}

/// How a region looks right now.
#[derive(Clone, Copy, Debug)]
struct Mood {
    hot: bool,
    down: bool,
    focus: bool,
}

type Face = fn(&Fonts) -> &Font;

impl Ui<'_> {
    /// From layout units to whole pixels, so that straight edges stay sharp.
    fn px(&self, r: Rect) -> Rect {
        let snap = |v: f32| (v * self.scale).round();
        let (x, y) = (snap(r.x), snap(r.y));
        Rect::new(x, y, snap(r.right()) - x, snap(r.bottom()) - y)
    }

    fn hairline(&self) -> f32 {
        self.scale.floor().max(1.0)
    }

    fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        let (r, radius) = (self.px(r), radius * self.scale);
        if let Some(canvas) = &mut self.canvas {
            canvas.fill(r, radius, color);
        }
    }

    /// Left part of a shape: `part` goes from 0.0 to 1.0.
    fn fill_part(&mut self, r: Rect, radius: f32, part: f32, color: Color) {
        let (r, radius) = (self.px(r), radius * self.scale);
        if let Some(canvas) = &mut self.canvas {
            canvas.fill_until(r, radius, r.x + (r.w * part).round(), color);
        }
    }

    fn dot(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        self.fill(Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0), radius, color);
    }

    fn stroke(&mut self, r: Rect, radius: f32, thickness: f32, color: Color) {
        let (r, radius, line) = (self.px(r), radius * self.scale, thickness * self.hairline());
        if let Some(canvas) = &mut self.canvas {
            canvas.stroke(r, radius, line, color);
        }
    }

    fn ring(&mut self, cx: f32, cy: f32, radius: f32, thickness: f32, turns: f32, color: Color) {
        let s = self.scale;
        if let Some(canvas) = &mut self.canvas {
            canvas.arc(cx * s, cy * s, radius * s, thickness * s, turns, color);
        }
    }

    fn text(&mut self, font: Face, text: &str, r: Rect, align: Align, color: Color) {
        let r = self.px(r);
        if let Some(canvas) = &mut self.canvas {
            self.pen.line(canvas, font(self.fonts), text, r, align, color);
        }
    }

    /// Text in several lines, cut with an ellipsis if it needs more than the area.
    fn paragraph(&mut self, font: Face, text: &str, r: Rect, align: Align, color: Color) {
        let area = self.px(r);
        if let Some(canvas) = &mut self.canvas {
            self.pen.paragraph(canvas, font(self.fonts), text, area, align, color);
        }
    }

    /// Height of a text in several lines.
    fn height_of(&self, font: Face, text: &str, width: f32) -> f32 {
        self.pen.measure_wrapped(font(self.fonts), text, (width * self.scale) as i32) as f32 / self.scale
    }

    fn width_of(&self, font: Face, text: &str) -> f32 {
        self.pen.measure(font(self.fonts), text).0 as f32 / self.scale
    }

    /// Only draw between these two heights from now on.
    fn clip(&mut self, top: f32, bottom: f32) {
        let (top, bottom) = ((top * self.scale).round() as i32, (bottom * self.scale).round() as i32);
        if let Some(canvas) = &mut self.canvas {
            canvas.clip(top, bottom);
        }
    }

    /// Draw something only between two heights, inside the part that is visible already.
    fn within(&mut self, top: f32, bottom: f32, work: impl FnOnce(&mut Self)) {
        let snap = |v: f32| (v * self.scale).round().clamp(0.0, 1e6) as i32;
        let (top, bottom) = (snap(top), snap(bottom));
        let before = self.canvas.as_mut().map(|c| c.narrow(top, bottom));
        work(self);
        if let (Some(canvas), Some((top, bottom))) = (&mut self.canvas, before) {
            canvas.clip(top, bottom);
        }
    }

    fn height(&self) -> f32 {
        self.canvas.as_ref().map_or(f32::MAX, |c| c.height as f32 / self.scale)
    }

    /// Declare an area that can be pressed.
    fn region(&mut self, area: Rect, action: Action, role: Role, name: impl Into<String>) -> Mood {
        let index = Some(self.regions.len());
        self.regions.push(Region { area, action, role, name: name.into() });
        Mood { hot: self.pointer.hot == index, down: self.pointer.down == index, focus: self.pointer.focus == index }
    }

    /// Highlight under the pointer and frame of the keyboard focus.
    fn feedback(&mut self, r: Rect, radius: f32, mood: Mood) {
        if mood.down && mood.hot {
            self.fill(r, radius, self.look.press);
        } else if mood.hot {
            self.fill(r, radius, self.look.hover);
        }
        if mood.focus {
            self.stroke(r, radius, 2.0, self.look.text);
        }
    }

    fn icon_button(&mut self, x: f32, y: f32, glyph: &str, name: &str, action: Action, color: Color) {
        let r = Rect::new(x, y, 32.0, 32.0);
        let mood = self.region(r, action, Role::Button, name);
        self.feedback(r, 6.0, mood);
        self.text(|f| &f.action, glyph, r, Align::Center, color);
    }

    fn card(&mut self, r: Rect) {
        self.fill(r, CORNER, self.look.card);
        self.stroke(r, CORNER, 1.0, self.look.edge);
    }

    /// Name of a device, or the box to type a new one.
    fn name(&mut self, scene: &Scene, row: &Row, font: Face, r: Rect, align: Align, ink: Color) {
        let Some((_, typed)) = scene.edit.filter(|(id, _)| *id == row.id) else {
            let fits = self.width_of(font, &row.name) <= r.w;
            return self.text(font, if fits { &row.name } else { without_brand(&row.name) }, r, align, ink);
        };
        let look = self.look;
        let frame = Rect::new(r.x - 5.0, r.y - 1.0, r.w + 10.0, r.h + 2.0);
        self.fill(frame, 3.0, look.control);
        self.fill(Rect::new(frame.x + 1.0, frame.bottom() - 2.0, frame.w - 2.0, 2.0), 1.0, look.tint);
        // Keep the end in sight when it does not fit.
        let mut shown = format!("{typed}\u{258f}");
        while self.width_of(font, &shown) > r.w && shown.chars().count() > 2 {
            shown.remove(0);
        }
        self.text(font, &shown, r, align, look.text);
    }

    /// The four panes of Windows, always on whole pixels.
    fn panes(&mut self, cx: f32, cy: f32, color: Color) {
        let side = (3.0 * self.scale).round();
        let gap = self.hairline();
        let (left, top) = ((cx * self.scale - side - gap / 2.0).round(), (cy * self.scale - side - gap / 2.0).round());
        if let Some(canvas) = &mut self.canvas {
            for (column, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                canvas.fill(Rect::new(left + column * (side + gap), top + row * (side + gap), side, side), 0.0, color);
            }
        }
    }

    /// Picture of the icon next to the clock.
    fn tray_icon(&mut self, cx: f32, cy: f32, size: f32, glyph: &icon::Glyph) {
        let side = (size * self.scale).round() as i32;
        if let Some(canvas) = &mut self.canvas
            && let Some(picture) = icon::draw(self.pen, &icon::Glyph { size: side, ..*glyph })
        {
            let corner = |center: f32| (center * self.scale) as i32 - side / 2;
            canvas.paste(&picture, corner(cx), corner(cy));
        }
    }

    /// Thumb that shows how far the list has moved. Only drawn when something is out of sight.
    fn scrollbar(&mut self, top: f32, scroll: f32, content: f32) {
        let view = self.height();
        if content > view + 0.5 && view < f32::MAX {
            let track = view - top - 8.0;
            let size = (track * view / content).max(28.0);
            let at = top + (track - size) * scroll / (content - view);
            self.fill(Rect::new(WIDTH - 6.0, at, 3.0, size), 1.5, self.look.faint);
        }
    }
}

/// "Logitech G PRO X SUPERLIGHT 2" says more without its first word than without the last one.
fn without_brand(name: &str) -> &str {
    const BRANDS: &[&str] =
        &["Logitech", "Razer", "SteelSeries", "Corsair", "HyperX", "ASUS", "Glorious", "Redragon", "Keychron"];
    BRANDS.iter().find_map(|b| name.strip_prefix(b)?.strip_prefix(' ')).unwrap_or(name)
}

/// Codes of the symbol typeface.
mod symbol {
    use crate::model::Kind;

    pub const REFRESH: &str = "\u{e72c}";
    pub const SETTINGS: &str = "\u{e713}";
    pub const BACK: &str = "\u{e72b}";
    pub const DOWN: &str = "\u{e70d}";
    pub const BOLT: &str = "\u{e945}";
    pub const SHOWN: &str = "\u{e7b3}";
    pub const HIDDEN: &str = "\u{ed1a}";

    pub fn of(kind: Kind) -> &'static str {
        match kind {
            Kind::Mouse => "\u{e962}",
            Kind::Keyboard => "\u{e765}",
            Kind::Headset => "\u{e7f6}",
            Kind::Gamepad => "\u{e7fc}",
            Kind::Other => "\u{e702}",
            Kind::Computer => "\u{e7f8}",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    fn rows(count: usize) -> Vec<Row> {
        (0..count)
            .map(|i| Row {
                id: i.to_string(),
                name: format!("Device with a rather long name {i}"),
                kind: Kind::ALL[i % 6],
                level: (i % 4 != 3).then_some((i * 13 % 101) as u8),
                trust: Trust::Voltage,
                power: if i % 3 == 0 { Power::Charging } else { Power::OnBattery },
                online: i % 5 != 4,
                hidden: false,
                caption: if i % 2 == 0 { String::new() } else { "A caption".into() },
            })
            .collect()
    }

    /// Runs `check` with every page, language and screen scale. It gets the measured frame
    /// and, if `paint` is on, the drawn one.
    fn everywhere(paint: bool, check: impl Fn(&Scene, &Frame, Option<&Frame>, f32)) {
        let mut pen = TextPainter::new();
        for scale in [1.0, 1.25, 1.5, 2.6] {
            let fonts = Fonts::new(scale);
            let look = Look::with(Theme::Dark, Tint::Theme, look::Accent::FACTORY);
            for language in Language::ALL {
                let lists = View::ALL.iter().flat_map(|v| [0, 1, 5, 12].map(|n| (Page::List, *v, n)));
                let settings = Tab::ALL.iter().map(|t| (Page::Settings(*t), View::Bars, 5));
                for (page, view, count) in lists.chain(settings) {
                    let config = Config { view, ..Config::default() };
                    let mut all = rows(count);
                    let shown = all.clone();
                    all.extend(rows(1).into_iter().map(|r| Row { id: "hidden".into(), hidden: true, ..r }));
                    let scene = Scene {
                        page,
                        rows: &shown,
                        all: &all,
                        config: &config,
                        texts: language.texts(),
                        busy: false,
                        ready: true,
                        startup: true,
                        beside: [None, Some(false)][scale as usize % 2],
                        glass: true,
                        light_taskbar: false,
                        tip: count == 1,
                        edit: (count == 5).then_some(("1", "typing")),
                    };
                    let paper = Paper { fonts: &fonts, look: &look, scale, pointer: Pointer::default(), scroll: 0.0 };
                    let measured = draw(None, &mut pen, &paper, &scene);
                    let drawn = paint.then(|| {
                        let mut canvas = Canvas::new((WIDTH * scale) as i32, (measured.height * scale) as i32).unwrap();
                        draw(Some(&mut canvas), &mut pen, &paper, &scene)
                    });
                    check(&scene, &measured, drawn.as_ref(), scale);
                }
            }
        }
    }

    #[test]
    fn long_names_lose_the_brand_and_not_the_model() {
        assert_eq!(without_brand("Logitech G PRO X SUPERLIGHT 2"), "G PRO X SUPERLIGHT 2");
        assert_eq!(without_brand("Corsair"), "Corsair");
        assert_eq!(without_brand("Razerblade"), "Razerblade");
    }

    #[test]
    fn measuring_and_drawing_agree() {
        everywhere(true, |_, measured, drawn, _| {
            let drawn = drawn.unwrap();
            assert_eq!(measured.regions, drawn.regions);
            assert_eq!(measured.height, drawn.height);
        });
    }

    #[test]
    fn everything_that_can_be_pressed_is_inside_and_apart() {
        everywhere(false, |scene, frame, _, scale| {
            for (i, a) in frame.regions.iter().enumerate() {
                let r = a.area;
                assert!(r.x >= 0.0 && r.right() <= WIDTH && r.y >= 0.0 && r.bottom() <= frame.height, "{a:?} at {scale}");
                assert!(!a.name.is_empty(), "screen readers need a name: {a:?}");
                for b in &frame.regions[i + 1..] {
                    let apart =
                        r.right() <= b.area.x || b.area.right() <= r.x || r.bottom() <= b.area.y || b.area.bottom() <= r.y;
                    assert!(apart, "{:?} is on top of {:?} in {} at {scale}", b.name, a.name, scene.texts.language);
                }
            }
        });
    }
}
