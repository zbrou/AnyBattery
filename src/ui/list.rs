//! First page: the batteries, in the style the user likes.

use super::*;
use crate::i18n::with;

const HEADER: f32 = 58.0;
const GAP: f32 = 6.0;

/// Returns the height of the header and of everything.
pub fn draw(ui: &mut Ui, scene: &Scene, scroll: f32) -> (f32, f32) {
    header(ui, scene);
    ui.clip(HEADER, ui.height());
    let mut y = HEADER - scroll;
    y = if scene.rows.is_empty() {
        empty(ui, scene, y)
    } else {
        match scene.config.view {
            View::Bars => bars(ui, scene, y),
            View::Compact => compact(ui, scene, y),
            View::Rings => rings(ui, scene, y),
            View::Batteries => batteries(ui, scene, y),
            View::Fill => fill(ui, scene, y),
            View::Numbers => numbers(ui, scene, y),
        }
    };
    if scene.tip {
        y = tip(ui, scene, y + GAP);
    }
    let height = y + scroll + MARGIN;
    ui.scrollbar(HEADER, scroll, height);
    ui.clip(0.0, f32::MAX);
    (HEADER, height)
}

fn header(ui: &mut Ui, scene: &Scene) {
    let (look, texts) = (ui.look, scene.texts);
    ui.text(|f| &f.title, texts.batteries, Rect::new(18.0, 9.0, 220.0, 26.0), Align::Left, look.text);
    let low: Vec<&Row> = scene.rows.iter().filter(|r| r.is_low()).collect();
    let (status, color) = match (low.as_slice(), scene.rows.len()) {
        _ if !scene.ready => (texts.checking.to_string(), look.soft),
        ([one], _) => (with(texts.one_low, &one.name), look.warning),
        ([_, ..], _) => (with(texts.many_low, low.len()), look.warning),
        (_, 0) => (String::new(), look.soft),
        (_, 1) => (texts.one_device.to_string(), look.soft),
        (_, count) => (with(texts.many_devices, count), look.soft),
    };
    let hidden = with(texts.hidden_count, scene.all.iter().filter(|r| r.hidden).count());
    let status = match status.as_str() {
        _ if !low.is_empty() || !scene.ready || !scene.all.iter().any(|r| r.hidden) => status,
        "" => hidden,
        _ => format!("{status}  ·  {hidden}"),
    };
    ui.text(|f| &f.small, &status, Rect::new(18.0, 33.0, WIDTH - 18.0 - 90.0, 17.0), Align::Left, color);
    let color = if scene.busy { look.faint } else { look.text };
    ui.icon_button(WIDTH - MARGIN - 66.0, 13.0, symbol::REFRESH, texts.refresh, Action::Refresh, color);
    ui.icon_button(WIDTH - MARGIN - 32.0, 13.0, symbol::SETTINGS, texts.settings, Action::Settings(Tab::General), look.text);
}

/// Colours of one device.
struct Ink {
    text: Color,
    bar: Color,
    number: Color,
}

fn ink(ui: &Ui, row: &Row) -> Ink {
    let look = ui.look;
    if !row.online {
        return Ink { text: look.faint, bar: look.faint, number: look.faint };
    }
    let bar = look.level(row.level.unwrap_or(0), row.power);
    let speaks = row.level.is_some() && (row.is_low() || row.power != Power::OnBattery);
    Ink { text: look.text, bar, number: if speaks { bar } else { look.text } }
}

/// Declare a device as something that can be pressed.
fn press(ui: &mut Ui, r: Rect, radius: f32, row: &Row) {
    let mut spoken = format!("{}: {}", row.name, row.percent());
    if !row.caption.is_empty() {
        spoken = format!("{spoken}, {}", row.caption);
    }
    let mood = ui.region(r, Action::Device(row.id.clone()), Role::Menu, spoken);
    ui.feedback(r, radius, mood);
}

fn part(row: &Row) -> f32 {
    row.level.unwrap_or(0) as f32 / 100.0
}

/// Text under the name: a hint while the name is being typed.
fn caption<'a>(scene: &'a Scene, row: &'a Row) -> &'a str {
    if scene.edit.is_some_and(|(id, _)| id == row.id) { scene.texts.rename_hint } else { &row.caption }
}

/// The percentage at the right with a bolt in front when it is charging. Returns where they start.
fn percent(ui: &mut Ui, row: &Row, right: f32, y: f32, height: f32, ink: &Ink) -> f32 {
    let text = row.percent();
    let width = ui.width_of(|f| &f.strong, &text) + 2.0;
    ui.text(|f| &f.strong, &text, Rect::new(right - width, y, width, height), Align::Right, ink.number);
    let mut left = right - width;
    if row.power == Power::Charging && row.online {
        left -= 14.0;
        ui.text(|f| &f.bolt, symbol::BOLT, Rect::new(left - 1.0, y + 1.0, 14.0, height), Align::Center, ink.bar);
    }
    left
}

fn bars(ui: &mut Ui, scene: &Scene, mut y: f32) -> f32 {
    const HEIGHT: f32 = 64.0;
    for row in scene.rows {
        let r = Rect::new(MARGIN, y, INNER, HEIGHT);
        ui.card(r);
        press(ui, r, CORNER, row);
        let ink = ink(ui, row);
        let glyph = Rect::new(r.x + 10.0, y, 32.0, HEIGHT);
        ui.text(|f| &f.glyph, symbol::of(row.kind), glyph, Align::Center, ink.number);

        let (left, right) = (glyph.right() + 12.0, r.right() - 14.0);
        let limit = percent(ui, row, right, y + 8.0, 26.0, &ink) - 8.0;
        let caption = caption(scene, row);
        let (name_y, bar_y) = if caption.is_empty() { (y + 11.0, y + 43.0) } else { (y + 7.0, y + 49.0) };
        ui.name(scene, row, |f| &f.body, Rect::new(left, name_y, limit - left, 21.0), Align::Left, ink.text);
        ui.text(|f| &f.small, caption, Rect::new(left, y + 27.0, right - left, 16.0), Align::Left, ui.look.soft);
        let track = Rect::new(left, bar_y, right - left, 4.0);
        ui.fill(track, 2.0, ui.look.track);
        if part(row) > 0.0 {
            ui.fill(Rect::new(track.x, track.y, (track.w * part(row)).max(4.0), track.h), 2.0, ink.bar);
        }
        y += HEIGHT + GAP;
    }
    y - GAP
}

fn compact(ui: &mut Ui, scene: &Scene, y: f32) -> f32 {
    const HEIGHT: f32 = 38.0;
    let card = Rect::new(MARGIN, y, INNER, scene.rows.len() as f32 * HEIGHT + 6.0);
    ui.card(card);
    for (index, row) in scene.rows.iter().enumerate() {
        let r = Rect::new(MARGIN + 3.0, y + 3.0 + index as f32 * HEIGHT, INNER - 6.0, HEIGHT);
        press(ui, r, 6.0, row);
        let ink = ink(ui, row);
        ui.text(|f| &f.action, symbol::of(row.kind), Rect::new(r.x + 4.0, r.y, 34.0, HEIGHT), Align::Center, ink.text);
        let right = r.right() - 11.0;
        ui.text(|f| &f.label, &row.percent(), Rect::new(right - 50.0, r.y, 50.0, HEIGHT), Align::Right, ink.number);
        let body = Rect::new(right - 82.0, r.y + HEIGHT / 2.0 - 6.0, 24.0, 12.0);
        ui.stroke(body, 3.0, 1.0, ink.text.fade(60));
        ui.fill(Rect::new(body.right() + 1.0, body.y + 4.0, 1.5, 4.0), 0.75, ink.text.fade(60));
        if part(row) > 0.0 {
            let inside = body.inset(2.0);
            ui.fill(Rect::new(inside.x, inside.y, (inside.w * part(row)).max(2.0), inside.h), 1.5, ink.bar);
        }
        let name = Rect::new(r.x + 42.0, r.y + 8.0, body.x - r.x - 52.0, HEIGHT - 16.0);
        ui.name(scene, row, |f| &f.body, name, Align::Left, ink.text);
    }
    card.bottom()
}

/// How many squares go side by side without leaving a hole.
fn columns(count: usize, most: usize) -> usize {
    if count == 4 { 2 } else { count.clamp(1, most) }
}

/// Squares in rows of up to three, each with a drawing, the percentage and the name.
fn grid(ui: &mut Ui, scene: &Scene, y: f32, drawing: f32, paint: fn(&mut Ui, &Row, &Ink, f32, f32)) -> f32 {
    let columns = columns(scene.rows.len(), 3);
    let width = (INNER - GAP * (columns as f32 - 1.0)) / columns as f32;
    // All of them grow together if one of the names needs a second line.
    let long = scene.rows.iter().any(|r| ui.width_of(|f| &f.small, &r.name) > width - 16.0);
    let height = drawing + if long { 62.0 } else { 48.0 };
    for (index, row) in scene.rows.iter().enumerate() {
        let (column, line) = (index % columns, index / columns);
        let r = Rect::new(MARGIN + column as f32 * (width + GAP), y + line as f32 * (height + GAP), width, height);
        ui.card(r);
        press(ui, r, CORNER, row);
        let ink = ink(ui, row);
        let cx = r.x + r.w / 2.0;
        paint(ui, row, &ink, cx, r.y);
        let text = row.percent();
        let at = Rect::new(r.x + 4.0, r.y + drawing, r.w - 8.0, 22.0);
        ui.text(|f| &f.strong, &text, at, Align::Center, ink.number);
        if row.power == Power::Charging && row.online {
            let left = cx - ui.width_of(|f| &f.strong, &text) / 2.0;
            ui.text(|f| &f.bolt, symbol::BOLT, Rect::new(left - 15.0, at.y, 14.0, 23.0), Align::Center, ink.bar);
        }
        let label = Rect::new(r.x + 8.0, at.bottom(), r.w - 16.0, r.bottom() - at.bottom() - 4.0);
        if long && scene.edit.is_none_or(|(id, _)| id != row.id) {
            let whole = ui.height_of(|f| &f.small, &row.name, label.w) <= label.h;
            let name = if whole { &row.name } else { without_brand(&row.name) };
            ui.paragraph(|f| &f.small, name, label, Align::Center, ui.look.soft);
        } else {
            ui.name(scene, row, |f| &f.small, Rect { h: 18.0, ..label }, Align::Center, ui.look.soft);
        }
    }
    y + scene.rows.len().div_ceil(columns) as f32 * (height + GAP) - GAP
}

fn rings(ui: &mut Ui, scene: &Scene, y: f32) -> f32 {
    grid(ui, scene, y, 80.0, |ui, row, ink, cx, top| {
        let cy = top + 43.0;
        ui.ring(cx, cy, 28.0, 5.5, 1.0, ui.look.track);
        if part(row) > 0.0 {
            ui.ring(cx, cy, 28.0, 5.5, part(row).max(0.01), ink.bar);
        }
        ui.text(|f| &f.glyph, symbol::of(row.kind), Rect::new(cx - 20.0, cy - 20.0, 40.0, 40.0), Align::Center, ink.text);
    })
}

fn batteries(ui: &mut Ui, scene: &Scene, y: f32) -> f32 {
    grid(ui, scene, y, 88.0, |ui, row, ink, cx, top| {
        let body = Rect::new(cx - 20.0, top + 19.0, 40.0, 62.0);
        ui.fill(Rect::new(cx - 7.0, body.y - 6.0, 14.0, 4.0), 2.0, ui.look.track);
        ui.fill(body, 9.0, ui.look.track);
        let inside = body.inset(3.0);
        let line = inside.bottom() - inside.h * part(row);
        let glyph = Rect::new(cx - 20.0, body.y, 40.0, body.h);
        // The symbol has one colour above the charge and another one on top of it.
        let bottom = ui.height();
        ui.within(top, line, |ui| ui.text(|f| &f.glyph, symbol::of(row.kind), glyph, Align::Center, ink.text));
        ui.within(line, bottom, |ui| {
            ui.fill(inside, 6.5, ink.bar);
            let over =
                if ink.bar.is_light() || !row.online && !ui.look.contrast { Color::rgb(0x101114) } else { Color::rgb(0xffffff) };
            ui.text(|f| &f.glyph, symbol::of(row.kind), glyph, Align::Center, over);
        });
    })
}

/// The card itself is the bar.
fn fill(ui: &mut Ui, scene: &Scene, mut y: f32) -> f32 {
    const HEIGHT: f32 = 54.0;
    for row in scene.rows {
        let r = Rect::new(MARGIN, y, INNER, HEIGHT);
        let ink = ink(ui, row);
        ui.card(r);
        ui.fill_part(r, CORNER, part(row), ink.bar.fade(if ui.look.dark { 30 } else { 22 }));
        press(ui, r, CORNER, row);
        ui.text(|f| &f.glyph, symbol::of(row.kind), Rect::new(r.x + 8.0, y, 40.0, HEIGHT), Align::Center, ink.text);
        let left = r.x + 56.0;
        let limit = percent(ui, row, r.right() - 14.0, y + 14.0, 26.0, &ink) - 8.0;
        let caption = caption(scene, row);
        let name_y = if caption.is_empty() { y + 16.0 } else { y + 8.0 };
        ui.name(scene, row, |f| &f.body, Rect::new(left, name_y, limit - left, 21.0), Align::Left, ink.text);
        ui.text(|f| &f.small, caption, Rect::new(left, y + 28.0, limit - left, 16.0), Align::Left, ui.look.soft);
        y += HEIGHT + GAP;
    }
    y - GAP
}

fn numbers(ui: &mut Ui, scene: &Scene, y: f32) -> f32 {
    const HEIGHT: f32 = 84.0;
    let columns = columns(scene.rows.len(), 2);
    let width = (INNER - GAP * (columns as f32 - 1.0)) / columns as f32;
    for (index, row) in scene.rows.iter().enumerate() {
        let (column, line) = (index % columns, index / columns);
        let r = Rect::new(MARGIN + column as f32 * (width + GAP), y + line as f32 * (HEIGHT + GAP), width, HEIGHT);
        ui.card(r);
        press(ui, r, CORNER, row);
        let ink = ink(ui, row);
        let left = r.x + 14.0;
        let number = row.level.map_or("–".to_string(), |l| l.to_string());
        let wide = ui.width_of(|f| &f.huge, &number) + 2.0;
        ui.text(|f| &f.huge, &number, Rect::new(left, r.y + 8.0, wide, 42.0), Align::Left, ink.bar);
        if row.level.is_some() {
            let sign = if row.trust == Trust::Exact { "%" } else { "% ≈" };
            ui.text(|f| &f.body, sign, Rect::new(left + wide + 2.0, r.y + 21.0, 40.0, 24.0), Align::Left, ui.look.soft);
        }
        let corner = Rect::new(r.right() - 40.0, r.y + 8.0, 30.0, 28.0);
        let glyph = if row.power == Power::Charging && row.online { symbol::BOLT } else { symbol::of(row.kind) };
        ui.text(|f| &f.action, glyph, corner, Align::Center, if row.power == Power::OnBattery { ui.look.soft } else { ink.bar });
        ui.name(scene, row, |f| &f.small, Rect::new(left, r.y + 56.0, r.w - 28.0, 18.0), Align::Left, ink.text);
    }
    y + scene.rows.len().div_ceil(columns) as f32 * (HEIGHT + GAP) - GAP
}

fn empty(ui: &mut Ui, scene: &Scene, y: f32) -> f32 {
    let (look, texts) = (ui.look, scene.texts);
    let r = Rect::new(MARGIN, y, INNER, 90.0);
    ui.card(r);
    if !scene.ready {
        ui.text(|f| &f.body, texts.searching, r, Align::Center, look.soft);
        return r.bottom();
    }
    ui.text(|f| &f.body, texts.nothing, Rect::new(r.x + 8.0, y + 21.0, r.w - 16.0, 22.0), Align::Center, look.text);
    ui.text(|f| &f.small, texts.nothing_hint, Rect::new(r.x + 8.0, y + 45.0, r.w - 16.0, 18.0), Align::Center, look.soft);
    r.bottom()
}

fn tip(ui: &mut Ui, scene: &Scene, y: f32) -> f32 {
    let (look, texts) = (ui.look, scene.texts);
    let (text, buttons): (_, &[_]) = match scene.beside {
        None => (texts.tip, &[(Action::CloseTip, texts.understood)]),
        Some(_) => (texts.tip_ask, &[(Action::Flip(Switch::Beside), texts.yes), (Action::CloseTip, texts.not_now)]),
    };
    let lines = ui.height_of(|f| &f.small, text, INNER - 28.0);
    let r = Rect::new(MARGIN, y, INNER, lines + 56.0);
    ui.card(r);
    let area = Rect::new(MARGIN + 14.0, y + 11.0, INNER - 28.0, lines + 2.0);
    ui.paragraph(|f| &f.small, text, area, Align::Left, look.soft);
    let widths: Vec<f32> = buttons.iter().map(|(_, name)| ui.width_of(|f| &f.small, name) + 28.0).collect();
    let mut x = r.right() - 4.0 - widths.iter().map(|w| w + 8.0).sum::<f32>();
    for (index, ((action, name), width)) in buttons.iter().zip(widths).enumerate() {
        let button = Rect::new(x, r.bottom() - 37.0, width, 26.0);
        let (back, front) = if index == 0 { (look.tint, look.on_tint) } else { (look.control, look.text) };
        let mood = ui.region(button, action.clone(), Role::Button, *name);
        ui.fill(button, 5.0, back);
        ui.feedback(button, 5.0, mood);
        ui.text(|f| &f.small, name, button, Align::Center, front);
        x += width + 8.0;
    }
    r.bottom()
}
