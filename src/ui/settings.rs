//! The options, in four tabs.

use super::*;
use crate::brand;
use crate::config::IconSource;
use crate::i18n::with;

const HEADER: f32 = 92.0;
const ROW: f32 = 42.0;
const GAP: f32 = 8.0;
const LEFT: f32 = MARGIN + 14.0;
const RIGHT: f32 = WIDTH - MARGIN - 12.0;

/// Returns the height of the header and of everything.
pub fn draw(ui: &mut Ui, scene: &Scene, tab: Tab, scroll: f32) -> (f32, f32) {
    let (look, texts) = (ui.look, scene.texts);
    ui.icon_button(MARGIN - 2.0, 10.0, symbol::BACK, texts.back, Action::Back, look.text);
    ui.text(|f| &f.title, texts.settings, Rect::new(50.0, 10.0, 240.0, 32.0), Align::Left, look.text);
    tabs(ui, scene, tab);

    ui.clip(HEADER, ui.height());
    let mut y = HEADER - scroll;
    match tab {
        Tab::Look => looks(ui, scene, &mut y),
        Tab::Icon => icons(ui, scene, &mut y),
        Tab::Devices => devices(ui, scene, &mut y),
        Tab::General => general(ui, scene, &mut y),
    }
    let height = y + scroll + MARGIN;
    ui.scrollbar(HEADER, scroll, height);
    ui.clip(0.0, f32::MAX);
    (HEADER, height)
}

fn tabs(ui: &mut Ui, scene: &Scene, current: Tab) {
    let bar = Rect::new(MARGIN, 50.0, INNER, 32.0);
    let look = ui.look;
    ui.fill(bar, CORNER, look.well);
    ui.stroke(bar, CORNER, 1.0, look.control_edge);
    let width = bar.w / 4.0;
    for (index, tab) in Tab::ALL.into_iter().enumerate() {
        let r = Rect::new(bar.x + index as f32 * width, bar.y, width, bar.h);
        let chosen = tab == current;
        let name = scene.texts.tabs[index];
        let mood = ui.region(r, Action::Settings(tab), Role::Choice(chosen), name);
        if chosen {
            ui.fill(r, CORNER, look.control);
            ui.stroke(r, CORNER, 1.0, look.control_edge);
            ui.fill(Rect::new(r.x + r.w / 2.0 - 8.0, r.bottom() - 4.0, 16.0, 3.0), 1.5, look.tint);
        }
        ui.feedback(r, CORNER, mood);
        ui.text(|f| &f.small, name, r, Align::Center, if chosen { look.text } else { look.soft });
    }
}

// ---- tabs

fn looks(ui: &mut Ui, scene: &Scene, y: &mut f32) {
    let (texts, config) = (scene.texts, scene.config);
    title(ui, y, texts.style);
    cells(ui, y, 3, 72.0, View::ALL, |ui, view, index, r| {
        let chosen = config.view == *view;
        let mood = ui.region(r, Action::Style(*view), Role::Choice(chosen), texts.styles[index]);
        ui.card(r);
        sketch(ui, *view, Rect::new(r.x + 14.0, r.y + 10.0, r.w - 28.0, 36.0));
        ui.text(
            |f| &f.small,
            texts.styles[index],
            Rect::new(r.x + 2.0, r.bottom() - 22.0, r.w - 4.0, 17.0),
            Align::Center,
            ui.look.text,
        );
        select(ui, r, CORNER, chosen, mood);
    });

    title(ui, y, texts.theme);
    cells(ui, y, 3, 34.0, Theme::ALL, |ui, theme, index, r| {
        let chosen = config.theme == *theme;
        let mood = ui.region(r, Action::Theme(*theme), Role::Choice(chosen), texts.themes[index]);
        // Painted with its own colours.
        let its = Look::with(look::resolve(*theme), Tint::Theme, ui.look.accent);
        ui.fill(r, CORNER, its.back);
        ui.stroke(r, CORNER, 1.0, ui.look.control_edge);
        let (cx, cy) = (r.x + 15.0, r.y + r.h / 2.0);
        if *theme == Theme::System {
            let dot = Rect::new(cx - 5.0, cy - 5.0, 10.0, 10.0);
            ui.fill(dot, 5.0, Color::rgb(0x202124));
            ui.fill_part(dot, 5.0, 0.5, Color::rgb(0xffffff));
            ui.stroke(dot, 5.0, 1.0, its.faint);
        } else {
            ui.dot(cx, cy, 5.0, its.tint);
        }
        ui.text(|f| &f.small, texts.themes[index], Rect::new(r.x + 26.0, r.y, r.w - 30.0, r.h), Align::Left, its.text);
        select(ui, r, CORNER, chosen, mood);
    });

    *y += 4.0;
    group(ui, *y, if scene.glass { 5 } else { 4 });
    tints(ui, y, scene);
    if scene.glass {
        switch(ui, y, texts.glass, config.glass, Switch::Glass);
    }
    choice(ui, y, texts.size, texts.sizes[config.size as usize], Pick::Size);
    choice(ui, y, texts.detail, texts.details[config.detail as usize], Pick::Detail);
    choice(ui, y, texts.order, texts.orders[config.order as usize], Pick::Order);
}

fn icons(ui: &mut Ui, scene: &Scene, y: &mut f32) {
    let (texts, config) = (scene.texts, scene.config);
    title(ui, y, texts.icon);
    let taskbar = Color::rgb(if scene.light_taskbar { 0xeef1f6 } else { 0x1c1c1e });
    let sample = scene.rows.iter().find(|r| r.level.is_some());
    cells(ui, y, 4, 78.0, IconStyle::ALL, |ui, style, index, r| {
        let chosen = config.icon == *style;
        let mood = ui.region(r, Action::Icon(*style), Role::Choice(chosen), texts.icons[index]);
        ui.card(r);
        ui.fill(Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, 40.0), 5.0, taskbar);
        let glyph = icon::Glyph {
            style: *style,
            level: Some(sample.and_then(|r| r.level).unwrap_or(65)),
            power: Power::OnBattery,
            kind: sample.map_or(Kind::Mouse, |r| r.kind),
            size: 0,
            light_taskbar: scene.light_taskbar,
        };
        ui.tray_icon(r.x + r.w / 2.0, r.y + 28.0, 22.0, &glyph);
        ui.text(
            |f| &f.small,
            texts.icons[index],
            Rect::new(r.x + 2.0, r.bottom() - 23.0, r.w - 4.0, 17.0),
            Align::Center,
            ui.look.text,
        );
        select(ui, r, CORNER, chosen, mood);
    });
    *y += 4.0;
    group(ui, *y, 1 + usize::from(scene.beside.is_some()));
    let shown = match &config.icon_source {
        IconSource::Lowest => texts.icon_lowest,
        IconSource::Each => texts.icon_each,
        IconSource::Device(id) => scene.all.iter().find(|r| r.id == *id).map_or(texts.icon_lowest, |r| r.name.as_str()),
    };
    choice(ui, y, texts.icon_shows, shown, Pick::IconSource);
    match scene.beside {
        Some(on) => switch(ui, y, texts.beside, on, Switch::Beside),
        None => note(ui, y, texts.tip),
    }
}

fn devices(ui: &mut Ui, scene: &Scene, y: &mut f32) {
    const HEIGHT: f32 = 50.0;
    let (look, texts) = (ui.look, scene.texts);
    note(ui, y, texts.devices_hint);
    if !scene.all.is_empty() {
        let card = Rect::new(MARGIN, *y, INNER, scene.all.len() as f32 * HEIGHT + 6.0);
        ui.card(card);
        *y += 3.0;
        for row in scene.all {
            let r = Rect::new(MARGIN + 3.0, *y, INNER - 6.0 - 44.0, HEIGHT);
            let ink = if row.hidden { look.faint } else { look.text };
            let mood = ui.region(r, Action::Device(row.id.clone()), Role::Menu, &*row.name);
            ui.feedback(r, 6.0, mood);
            ui.text(|f| &f.glyph, symbol::of(row.kind), Rect::new(r.x + 4.0, r.y, 38.0, HEIGHT), Align::Center, ink);
            let name = Rect::new(r.x + 50.0, r.y + 7.0, r.w - 56.0, 20.0);
            ui.name(scene, row, |f| &f.body, name, Align::Left, ink);
            let caption = if scene.edit.is_some_and(|(id, _)| id == row.id) {
                texts.rename_hint.to_string()
            } else if row.hidden {
                texts.hidden.to_string()
            } else if row.caption.is_empty() {
                row.percent()
            } else {
                format!("{}  ·  {}", row.percent(), row.caption)
            };
            ui.text(|f| &f.small, &caption, Rect::new(name.x, r.y + 27.0, name.w, 16.0), Align::Left, look.soft);
            let (glyph, action) =
                if row.hidden { (symbol::HIDDEN, texts.show_device) } else { (symbol::SHOWN, texts.hide_device) };
            let color = if row.hidden { look.faint } else { look.tint };
            ui.icon_button(r.right() + 6.0, r.y + 9.0, glyph, &with(action, &row.name), Action::Eye(row.id.clone()), color);
            *y += HEIGHT;
        }
        *y += 3.0 + GAP;
    }
    group(ui, *y, 1);
    let width = ui.width_of(|f| &f.small, texts.report) + 24.0;
    let r = Rect::new(RIGHT - width, *y + 7.0, width, 28.0);
    label(ui, *y, texts.missing, r.x);
    let mood = ui.region(r, Action::Report, Role::Button, format!("{} {}", texts.missing, texts.report));
    control(ui, r, mood);
    ui.text(|f| &f.small, texts.report, r, Align::Center, look.text);
    *y += ROW;
}

fn general(ui: &mut Ui, scene: &Scene, y: &mut f32) {
    let (texts, config) = (scene.texts, scene.config);
    group(ui, *y, 3);
    switch(ui, y, texts.startup, scene.startup, Switch::Startup);
    choice(ui, y, texts.every, &texts.every_value(config.every), Pick::Every);
    let language = config.language.map_or(texts.like_windows, |l| l.texts().language);
    choice(ui, y, texts.language_label, language, Pick::Language);

    title(ui, y, texts.alerts);
    group(ui, *y, 2);
    choice(ui, y, texts.low, &texts.low_value(config.low), Pick::Low);
    switch(ui, y, texts.full, config.full, Switch::Full);

    let link = Rect::new(MARGIN, *y + 10.0, INNER, 28.0);
    let mood = ui.region(link, Action::Website, Role::Button, texts.website);
    ui.feedback(link, 6.0, mood);
    let text = format!("{} {}  ·  {}", brand::NAME, brand::VERSION, texts.website);
    ui.text(|f| &f.small, &text, link, Align::Center, ui.look.soft);
    *y = link.bottom() - 4.0;
}

// ---- pieces

fn title(ui: &mut Ui, y: &mut f32, text: &str) {
    ui.text(|f| &f.label, text, Rect::new(LEFT - 8.0, *y + 5.0, INNER, 20.0), Align::Left, ui.look.soft);
    *y += 29.0;
}

/// Loose text between two blocks.
fn note(ui: &mut Ui, y: &mut f32, text: &str) {
    let width = INNER - 12.0;
    let height = ui.height_of(|f| &f.small, text, width);
    ui.paragraph(|f| &f.small, text, Rect::new(MARGIN + 6.0, *y + 4.0, width, height + 2.0), Align::Left, ui.look.soft);
    *y += height + 16.0;
}

/// Things to choose from by how they look, in rows of `columns`.
fn cells<T>(ui: &mut Ui, y: &mut f32, columns: usize, height: f32, all: &[T], paint: impl Fn(&mut Ui, &T, usize, Rect)) {
    let width = (INNER - GAP * (columns as f32 - 1.0)) / columns as f32;
    for (index, value) in all.iter().enumerate() {
        let (column, line) = ((index % columns) as f32, (index / columns) as f32);
        paint(ui, value, index, Rect::new(MARGIN + column * (width + GAP), *y + line * (height + GAP), width, height));
    }
    *y += all.len().div_ceil(columns) as f32 * (height + GAP);
}

/// Frame around the chosen one.
fn select(ui: &mut Ui, r: Rect, radius: f32, chosen: bool, mood: Mood) {
    if chosen {
        ui.stroke(r, radius, 2.0, ui.look.tint);
    }
    ui.feedback(r, radius, mood);
}

/// Background of a block of `rows` options.
fn group(ui: &mut Ui, y: f32, rows: usize) {
    ui.card(Rect::new(MARGIN, y, INNER, rows as f32 * ROW));
    for line in 1..rows {
        let top = ((y + line as f32 * ROW) * ui.scale).round() / ui.scale;
        ui.fill(Rect::new(LEFT, top, RIGHT - LEFT, 1.0 / ui.scale), 0.0, ui.look.track.fade(60));
    }
}

fn label(ui: &mut Ui, y: f32, text: &str, right: f32) {
    ui.text(|f| &f.body, text, Rect::new(LEFT, y, right - LEFT - 8.0, ROW), Align::Left, ui.look.text);
}

fn control(ui: &mut Ui, r: Rect, mood: Mood) {
    ui.fill(r, CORNER, ui.look.control);
    ui.stroke(r, CORNER, 1.0, ui.look.control_edge);
    ui.feedback(r, 5.0, mood);
}

fn choice(ui: &mut Ui, y: &mut f32, name: &str, value: &str, pick: Pick) {
    let width = (ui.width_of(|f| &f.small, value) + 38.0).clamp(64.0, 178.0);
    let r = Rect::new(RIGHT - width, *y + 7.0, width, 28.0);
    label(ui, *y, name, r.x);
    let mood = ui.region(r, Action::Pick(pick), Role::Menu, format!("{name}: {value}"));
    control(ui, r, mood);
    ui.text(|f| &f.small, value, Rect::new(r.x + 10.0, r.y, r.w - 34.0, r.h), Align::Left, ui.look.text);
    ui.text(|f| &f.tiny, symbol::DOWN, Rect::new(r.right() - 24.0, r.y, 18.0, r.h), Align::Center, ui.look.soft);
    *y += ROW;
}

fn switch(ui: &mut Ui, y: &mut f32, name: &str, on: bool, which: Switch) {
    let r = Rect::new(RIGHT - 40.0, *y + 11.0, 40.0, 20.0);
    label(ui, *y, name, r.x);
    let mood = ui.region(r.inset(-6.0), Action::Flip(which), Role::Switch(on), name);
    let look = ui.look;
    if on {
        ui.fill(r, 10.0, look.tint);
    } else {
        ui.fill(r, 10.0, look.control);
        ui.stroke(r, 10.0, 1.0, look.soft);
    }
    let x = if on { r.right() - 10.0 } else { r.x + 10.0 };
    ui.dot(x, r.y + 10.0, if mood.hot { 7.0 } else { 6.0 }, if on { look.on_tint } else { look.soft });
    if mood.focus {
        ui.stroke(r.inset(-3.0), 13.0, 2.0, look.text);
    }
    *y += ROW;
}

fn tints(ui: &mut Ui, y: &mut f32, scene: &Scene) {
    const STEP: f32 = 25.0;
    let theme = look::resolve(scene.config.theme);
    // In a theme without a colour of its own, its colour is the one of Windows: one of the two is enough.
    let own = look::has_color(theme);
    let all: Vec<(Tint, &str)> =
        Tint::ALL.iter().copied().zip(scene.texts.tints).filter(|(t, _)| own || *t != Tint::Theme).collect();
    let start = RIGHT - all.len() as f32 * STEP + 3.0;
    label(ui, *y, scene.texts.color, start);
    let current = if !own && scene.config.tint == Tint::Theme { Tint::Windows } else { scene.config.tint };
    for (index, (tint, name)) in all.into_iter().enumerate() {
        let chosen = tint == current;
        let (cx, cy) = (start + index as f32 * STEP + STEP / 2.0, *y + ROW / 2.0);
        let area = Rect::new(cx - STEP / 2.0, cy - 14.0, STEP, 28.0);
        let wanted = if !own && tint == Tint::Windows { Tint::Theme } else { tint };
        let mood = ui.region(area, Action::Tint(wanted), Role::Choice(chosen), name);
        let color = look::tint_color(tint, theme, ui.look.accent);
        ui.dot(cx, cy, if mood.hot { 8.5 } else { 7.5 }, color);
        let over = if color.is_light() { Color::rgb(0x202124) } else { Color::rgb(0xffffff) };
        match tint {
            // These two follow something else: the theme and the colour chosen in Windows.
            Tint::Theme => ui.dot(cx, cy, 2.5, over),
            Tint::Windows => ui.panes(cx, cy, over),
            _ => {}
        }
        if chosen || mood.focus {
            ui.stroke(Rect::new(cx - 11.0, cy - 11.0, 22.0, 22.0), 11.0, 1.0, if mood.focus { ui.look.text } else { color });
        }
    }
    *y += ROW;
}

/// Tiny drawing of each style.
fn sketch(ui: &mut Ui, view: View, r: Rect) {
    let (tint, track, soft) = (ui.look.tint, ui.look.track, ui.look.soft);
    let cy = r.y + r.h / 2.0;
    match view {
        View::Bars => {
            for (index, part) in [0.75, 0.4].into_iter().enumerate() {
                let y = r.y + 1.0 + index as f32 * 19.0;
                ui.fill(Rect::new(r.x + 2.0, y + 2.0, 11.0, 11.0), 3.0, soft);
                ui.fill(Rect::new(r.x + 21.0, y + 2.0, 26.0, 3.0), 1.5, soft);
                let bar = Rect::new(r.x + 21.0, y + 9.0, r.w - 21.0, 3.0);
                ui.fill(bar, 1.5, track);
                ui.fill(Rect { w: bar.w * part, ..bar }, 1.5, tint);
            }
        }
        View::Compact => {
            for (index, part) in [0.8, 0.5, 0.3].into_iter().enumerate() {
                let y = r.y + 3.0 + index as f32 * 12.0;
                ui.fill(Rect::new(r.x + 2.0, y + 1.5, 36.0, 3.0), 1.5, soft);
                let body = Rect::new(r.right() - 16.0, y, 14.0, 6.0);
                ui.fill(body, 2.0, track);
                ui.fill(Rect { w: body.w * part, ..body }, 2.0, tint);
            }
        }
        View::Rings => {
            for (index, part) in [0.75, 0.35].into_iter().enumerate() {
                let cx = r.x + r.w / 2.0 + (index as f32 - 0.5) * 36.0;
                ui.ring(cx, cy, 13.0, 3.5, 1.0, track);
                ui.ring(cx, cy, 13.0, 3.5, part, tint);
            }
        }
        View::Batteries => {
            for (index, part) in [0.8, 0.45, 0.25].into_iter().enumerate() {
                let cx = r.x + r.w / 2.0 + (index as f32 - 1.0) * 24.0;
                ui.fill(Rect::new(cx - 3.0, cy - 17.0, 6.0, 2.0), 1.0, track);
                let body = Rect::new(cx - 8.0, cy - 14.0, 16.0, 30.0);
                ui.fill(body, 4.0, track);
                let inside = body.inset(2.0);
                let height = inside.h * part;
                ui.fill(Rect::new(inside.x, inside.bottom() - height, inside.w, height), 2.5, tint);
            }
        }
        View::Fill => {
            for (index, part) in [0.7, 0.35].into_iter().enumerate() {
                let card = Rect::new(r.x, r.y + 1.0 + index as f32 * 19.0, r.w, 15.0);
                ui.fill(card, 4.0, track);
                ui.fill_part(card, 4.0, part, tint.fade(70));
                ui.fill(Rect::new(card.x + 6.0, card.y + 6.0, 20.0, 3.0), 1.5, ui.look.text);
            }
        }
        View::Numbers => {
            for (index, number) in ["82", "35"].into_iter().enumerate() {
                let side = Rect::new(r.x + index as f32 * (r.w / 2.0), r.y - 2.0, r.w / 2.0, 28.0);
                ui.text(|f| &f.title, number, side, Align::Center, tint);
                ui.fill(Rect::new(side.x + side.w / 2.0 - 10.0, r.bottom() - 7.0, 20.0, 3.0), 1.5, soft);
            }
        }
    }
}
