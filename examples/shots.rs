//! Renders the panel with made-up devices, for the pictures of the readme and to check the design.
//!
//!     cargo run --example shots -- <folder> [language] [scale]
//!
//! Each picture is a line of text with its width and height, followed by the pixels in BGRA.
//! `assets/pictures.py` turns them into PNG files.

use anybattery::config::*;
use anybattery::gfx::{Canvas, Color, TextPainter};
use anybattery::i18n::{Language, with};
use anybattery::model::*;
use anybattery::ui::{self, icon, look::*, *};
use std::io::Write;

fn save(canvas: &Canvas, path: &str) {
    let mut data = format!("{} {}\n", canvas.width, canvas.height).into_bytes();
    canvas.pixels().iter().for_each(|p| data.extend_from_slice(&p.to_le_bytes()));
    std::fs::File::create(path).unwrap().write_all(&data).unwrap();
}

fn row(name: &str, kind: Kind, level: u8) -> Row {
    Row {
        id: name.into(),
        name: name.into(),
        kind,
        level: Some(level),
        trust: Trust::Exact,
        power: Power::OnBattery,
        online: true,
        hidden: false,
        caption: String::new(),
    }
}

fn main() {
    let argument = |n: usize| std::env::args().nth(n);
    let folder = argument(1).expect("folder");
    let texts = Language::from_code(&argument(2).unwrap_or("en".into())).expect("language").texts();
    let scale: f32 = argument(3).map_or(1.0, |s| s.parse().expect("scale"));
    let hours = |h: u32| texts.left(h * 3_600).unwrap();
    let devices = vec![
        Row { caption: hours(35), ..row("Razer Viper V3 Pro", Kind::Mouse, 62) },
        Row { caption: hours(20), ..row("Keychron K2 Max", Kind::Keyboard, 18) },
        Row { power: Power::Charging, caption: texts.charging.into(), ..row("SteelSeries Arctis Nova 7", Kind::Headset, 75) },
        Row { online: false, caption: with(texts.off_since, texts.ago(7_300)), ..row("DualSense", Kind::Gamepad, 80) },
    ];
    let mut all = devices.clone();
    all.push(Row { hidden: true, ..row("Logitech MX Master 3S", Kind::Mouse, 90) });

    let mut pen = TextPainter::new();
    let fonts = Fonts::new(scale);
    let mut shot = |name: String, page: Page, rows: &[Row], config: Config| {
        let look =
            Look::with(if config.theme == Theme::System { Theme::Dark } else { config.theme }, config.tint, Accent::FACTORY);
        let scene = Scene {
            page,
            rows,
            all: if rows.len() == devices.len() { &all } else { rows },
            config: &config,
            texts,
            busy: false,
            ready: true,
            startup: true,
            beside: Some(config.tip_seen),
            glass: true,
            light_taskbar: false,
            tip: !config.tip_seen,
            edit: None,
        };
        let paper = Paper { fonts: &fonts, look: &look, scale, pointer: Pointer::default(), scroll: 0.0 };
        let frame = ui::draw(None, &mut pen, &paper, &scene);
        let mut canvas = Canvas::new((WIDTH * scale) as i32, (frame.height * scale).round() as i32).unwrap();
        canvas.clear(look.back);
        ui::draw(Some(&mut canvas), &mut pen, &paper, &scene);
        save(&canvas, &format!("{folder}/{name}.raw"));
    };

    let base = Config { tip_seen: true, ..Config::default() };
    for view in View::ALL {
        for theme in Theme::ALL {
            let config = Config { view: *view, theme: *theme, ..base.clone() };
            shot(format!("{}-{}", view.code(), theme.code()), Page::List, &devices, config);
        }
    }
    for (index, tab) in Tab::ALL.into_iter().enumerate() {
        for theme in [Theme::Dark, Theme::Light] {
            shot(format!("settings-{index}-{}", theme.code()), Page::Settings(tab), &devices, Config { theme, ..base.clone() });
        }
    }
    shot("two".into(), Page::List, &devices[..2], base.clone());
    shot("tip".into(), Page::List, &devices[..2], Config { tip_seen: false, ..base.clone() });
    shot("none".into(), Page::List, &[], base.clone());

    // Icons of the taskbar, on both of its colours.
    for light in [false, true] {
        let mut sheet = Canvas::new(18 * 36, IconStyle::ALL.len() as i32 * 40).unwrap();
        sheet.clear(Color::rgb(if light { 0xeeeeee } else { 0x1c1c1c }));
        for (line, style) in IconStyle::ALL.iter().enumerate() {
            let levels = [Some(100), Some(63), Some(18), Some(5), Some(44), None];
            for (column, (size, level)) in [16, 24, 32].iter().flat_map(|s| levels.map(|l| (*s, l))).enumerate() {
                let power = if level == Some(44) { Power::Charging } else { Power::OnBattery };
                let glyph = icon::Glyph { style: *style, level, power, kind: Kind::Headset, size, light_taskbar: light };
                sheet.paste(&icon::draw(&mut pen, &glyph).unwrap(), column as i32 * 36 + 2, line as i32 * 40 + 4);
            }
        }
        save(&sheet, &format!("{folder}/icons-{}.raw", if light { "light" } else { "dark" }));
    }
}
