//! The state: options, readings, and what comes out of them.

use super::panel::Sheet;
use super::tray::{self, Tray, Wanted};
use super::{CHECK, SCANNED, TRAY, TRAY_AGAIN};
use crate::config::{Config, Detail, IconSource, IconStyle, Known, Order};
use crate::gfx::TextPainter;
use crate::i18n::{Language, Texts, with};
use crate::model::{Kind, Power, Reading, Trust};
use crate::scan;
use crate::trend::Trend;
use crate::ui::icon::Glyph;
use crate::ui::look::{self, Look};
use crate::ui::{Page, Pointer, Region, Row};
use crate::win::{fingerprint, now, wide};
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::System::SystemInformation::{GetTickCount, GetTickCount64};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Seconds between checks while the panel is open.
const OPEN_INTERVAL: u32 = 20;
/// Seconds without touching the mouse or the keyboard after which the user is taken as gone.
const AWAY: u32 = 60;

pub struct App {
    pub window: HWND,
    pub config: Config,
    saved: Config,
    saved_at: u64,
    pub texts: &'static Texts,
    pub look: Look,
    pub light_taskbar: bool,
    /// The icon is next to the clock. See [`super::beside`].
    pub beside: Option<bool>,
    /// The panel lets what is behind show through.
    pub see_through: bool,
    pub tray: Tray,
    pub pen: TextPainter,
    pub sheet: Option<Sheet>,

    readings: Vec<Reading>,
    /// Devices in the list.
    pub rows: Vec<Row>,
    /// Those and the hidden or missing ones.
    pub all: Vec<Row>,
    /// Devices whose low battery was already announced.
    pub warned: Vec<String>,
    /// Same for those that are full.
    praised: Vec<String>,
    pub busy: bool,
    again: bool,
    pub ready: bool,
    /// When the last check finished, in milliseconds since Windows started.
    pub scanned_at: u64,

    pub page: Page,
    pub scroll: f32,
    /// Height of everything and of the part that does not scroll.
    pub content: f32,
    pub header: f32,
    pub pointer: Pointer,
    pub regions: Vec<Region>,
    /// Device that is getting a new name, and the name so far.
    pub edit: Option<(String, String)>,
    /// First half of a character that comes in two parts.
    half: Option<u16>,
    pub open: bool,
    /// A menu or a message is in front of the panel.
    pub covered: bool,
    pub closed_at: u64,
    pub opened_at: u64,
    /// Icon the panel was opened from.
    pub anchor: u32,
    /// Where that icon was. It moves as soon as the window with the hidden icons closes.
    pub from: Option<RECT>,
    /// When somebody last touched the mouse or the keyboard, leaving out what our own questions cause.
    touched: u32,
    /// Last input right after a check. It may be an answer that Windows took for a key press.
    echo: u32,
}

impl App {
    pub fn new(window: HWND) -> Self {
        let config = Config::load();
        let language = config.language.unwrap_or_else(Language::of_windows);
        App {
            window,
            saved: config.clone(),
            saved_at: now(),
            texts: language.texts(),
            look: Look::new(config.theme, config.tint),
            light_taskbar: look::light_taskbar(),
            beside: None,
            see_through: false,
            tray: Tray::new(window, TRAY),
            pen: TextPainter::new(),
            sheet: None,
            config,
            readings: Vec::new(),
            rows: Vec::new(),
            all: Vec::new(),
            warned: Vec::new(),
            praised: Vec::new(),
            busy: false,
            again: false,
            ready: false,
            scanned_at: 0,
            page: Page::List,
            scroll: 0.0,
            content: 0.0,
            header: 0.0,
            pointer: Pointer::default(),
            regions: Vec::new(),
            edit: None,
            half: None,
            open: false,
            covered: false,
            closed_at: 0,
            opened_at: 0,
            anchor: tray::MAIN,
            from: None,
            touched: 0,
            echo: 0,
        }
    }

    /// To be called before asking anything: afterwards it is too late to know who it was.
    fn note_input(&mut self) {
        let last = last_input();
        if last != self.echo {
            self.touched = last;
        }
    }

    // ---- reading the devices

    fn interval(&self) -> u32 {
        if self.open { OPEN_INTERVAL } else { self.config.every as u32 * 60 }
    }

    pub fn schedule(&self) {
        self.next_check(self.interval());
    }

    fn next_check(&self, seconds: u32) {
        // SAFETY: our own window and timer.
        unsafe {
            if seconds == 0 {
                KillTimer(self.window, CHECK);
            } else {
                // The margin lets Windows group this with other work instead of waking up just for us.
                SetCoalescableTimer(self.window, CHECK, seconds * 1000, None, seconds * 200);
            }
        }
    }

    /// It is time to read the devices, unless the user is not here.
    ///
    /// Windows takes some answers for a key press, and some keyboards take the question for
    /// use. Asking all the time would keep the screen on and the keyboard awake.
    pub fn check(&mut self) {
        // SAFETY: no pointers involved.
        if self.open && !self.covered && unsafe { GetForegroundWindow() } != self.window {
            // Windows did not give it the focus, so it will not say when the user goes somewhere else.
            self.hide();
        }
        self.note_input();
        if is_away(self.touched) {
            self.next_check(AWAY);
        } else {
            self.schedule();
            self.start_scan();
        }
    }

    /// Read every device on another thread, which ends when it is done.
    pub fn start_scan(&mut self) {
        if self.busy {
            self.again = true;
            return;
        }
        self.busy = true;
        self.note_input();
        self.redraw();
        let window = self.window as usize;
        let skip = self.not_asked();
        let started = std::thread::Builder::new().stack_size(scan::STACK).spawn(move || {
            let result = Box::into_raw(Box::new(scan::run(&skip)));
            // SAFETY: the window procedure takes the box back; if the message cannot be sent we do.
            unsafe {
                if PostMessageW(window as HWND, SCANNED, 0, result as LPARAM) == 0 {
                    drop(Box::from_raw(result));
                }
            }
        });
        if started.is_err() {
            self.busy = false;
        }
    }

    /// Product numbers that only lead to hidden devices.
    fn not_asked(&self) -> Vec<String> {
        let used = |via: &String| self.config.devices.iter().any(|d| !d.hidden && d.via.contains(via));
        // A receiver for several devices is always asked: there may be others behind it that are not known yet.
        let alone = |d: &&Known| d.id.split(':').count() == 2;
        let hidden = self.config.devices.iter().filter(|d| d.hidden).filter(alone).flat_map(|d| &d.via);
        hidden.filter(|via| !used(via)).cloned().collect()
    }

    pub fn scanned(&mut self, mut readings: Vec<Reading>) {
        let time = now();
        // The gap that is normal with the panel closed. Opening it does not mean that anything was missed.
        let every = self.config.every as u64 * 60;
        let normal = (every * 5 / 2).max(120);
        for reading in &mut readings {
            let Some(level) = reading.level else { continue };
            self.config.remember(reading);
            let Some(known) = self.config.device_mut(&reading.id) else { continue };
            // A longer gap means that the device or the computer was off in between.
            let gap = time.saturating_sub(known.seen);
            let followed = gap <= normal;
            let elapsed = if followed && every > 0 { gap as u32 } else { 0 };
            let steady = match known.level {
                Some(old) if reading.trust == Trust::Voltage && followed => scan::steady(old, level, reading.power),
                _ => level,
            };
            reading.level = Some(steady);
            known.trend.update(steady, reading.power != Power::OnBattery, elapsed, reading.trust == Trust::Voltage);
            known.level = Some(steady);
            known.trust = reading.trust;
            known.seen = time;
            known.kind = reading.kind;
            known.name.clone_from(&reading.name);
            if !reading.via.is_empty() && !known.via.contains(&reading.via) {
                known.via.push(reading.via.clone());
            }
        }
        self.readings = readings;
        self.busy = false;
        self.echo = last_input();
        self.ready = true;
        // SAFETY: no pointers involved.
        self.scanned_at = unsafe { GetTickCount64() };
        self.update_rows();
        self.update_tray();
        self.warn();
        self.save(false);
        if self.again {
            self.again = false;
            self.start_scan();
        }
    }

    /// What the panel shows, from the last readings and what is remembered.
    pub fn update_rows(&mut self) {
        let mut rows: Vec<Row> = Vec::new();
        for reading in &self.readings {
            let known = self.config.device(&reading.id);
            let never_seen = reading.level.is_none() && known.is_none_or(|k| k.level.is_none());
            if !(never_seen && !reading.certain) {
                rows.push(self.row(reading, known));
            }
        }
        let missing = self.config.devices.iter().filter(|k| !rows.iter().any(|r| r.id == k.id));
        let missing: Vec<Row> = missing.map(|k| self.row(&k.as_reading(), Some(k))).collect();
        sort(&mut rows, self.config.order);
        let mut all = rows.clone();
        all.extend(missing);
        sort(&mut all, Order::Kind);
        rows.retain(|r| !r.hidden);
        if rows != self.rows || all != self.all {
            (self.rows, self.all) = (rows, all);
            self.relayout();
        }
        self.redraw();
    }

    fn row(&self, reading: &Reading, known: Option<&Known>) -> Row {
        let texts = self.texts;
        // Some devices say that they are charging and not how much they have.
        let online = reading.level.is_some() || reading.power == Power::Charging;
        let level = reading.level.or(known.and_then(|k| k.level));
        let state = match (online, reading.power) {
            (true, Power::Charging) => texts.charging.to_string(),
            (true, Power::Full) => texts.charged.to_string(),
            (true, Power::OnBattery) => String::new(),
            (false, _) => match known.filter(|k| k.level.is_some()) {
                Some(k) => with(texts.off_since, texts.ago(now().saturating_sub(k.seen))),
                None => texts.off.to_string(),
            },
        };
        let left = || {
            let (known, level) = known.zip(level)?;
            texts.left(known.trend.left(level, known.trust == Trust::Voltage)?)
        };
        let caption = match self.config.detail {
            Detail::None => String::new(),
            Detail::Full if state.is_empty() => left().unwrap_or_default(),
            _ => state,
        };
        let name = if reading.kind == Kind::Computer { texts.this_computer } else { &reading.name };
        Row {
            id: reading.id.clone(),
            name: known.and_then(|k| k.alias.clone()).unwrap_or_else(|| name.to_string()),
            kind: reading.kind,
            level,
            trust: if reading.level.is_some() { reading.trust } else { known.map_or(Trust::Exact, |k| k.trust) },
            power: reading.power,
            online,
            hidden: known.is_some_and(|k| k.hidden),
            caption,
        }
    }

    /// Notifications of low and full batteries, once each time.
    fn warn(&mut self) {
        let texts = self.texts;
        for row in &self.rows {
            let Some(level) = row.level.filter(|_| row.online && row.kind != Kind::Computer) else { continue };
            let charging = row.power != Power::OnBattery;
            let full = row.power == Power::Full || charging && level == 100;
            let is_low = !charging && self.config.low > 0 && level <= self.config.low;
            let message = if is_low && !self.warned.contains(&row.id) {
                self.warned.push(row.id.clone());
                Some((with(texts.alert_low_title, &row.name), with(texts.alert_low, level)))
            } else if full && !self.praised.contains(&row.id) {
                self.praised.push(row.id.clone());
                self.config.full.then(|| (with(texts.alert_full_title, &row.name), texts.alert_full.to_string()))
            } else {
                None
            };
            // Ready to say it again after a charge, with some margin for levels that go up and down.
            if charging || level > self.config.low.saturating_add(5) {
                self.warned.retain(|id| *id != row.id);
            }
            if !charging && level < 95 {
                self.praised.retain(|id| *id != row.id);
            }
            if let Some((title, text)) = message {
                let glyph = Glyph {
                    style: IconStyle::Battery,
                    level: Some(level),
                    power: row.power,
                    kind: row.kind,
                    size: 0,
                    light_taskbar: !self.look.dark,
                };
                self.tray.notify(&title, &text, glyph, &mut self.pen);
            }
        }
    }

    // ---- icon next to the clock

    pub fn update_tray(&mut self) {
        // SAFETY: the name ends in zero.
        let size = unsafe {
            // The scale of the taskbar. The one of the system is the one there was when the user signed in.
            let taskbar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
            let dpi = if taskbar.is_null() { GetDpiForSystem() } else { GetDpiForWindow(taskbar) };
            GetSystemMetricsForDpi(SM_CXSMICON, dpi)
        };
        let (style, light_taskbar) = (self.config.icon, self.light_taskbar);
        let glyph = |row: Option<&Row>| Glyph {
            style,
            level: row.filter(|r| r.online).and_then(|r| r.level),
            power: row.map_or(Power::OnBattery, |r| r.power),
            kind: row.map_or(Kind::Mouse, |r| r.kind),
            size,
            light_taskbar,
        };
        let line = |row: &Row| {
            let percent = if row.online { row.percent() } else { "–".to_string() };
            let charging = row.online && row.power == Power::Charging;
            let state = if charging { format!(" · {}", self.texts.charging) } else { String::new() };
            format!("{}  {percent}{state}", row.name)
        };
        // The one with the least battery, leaving aside those that are charging already.
        // Windows has its own icon for the battery of the computer.
        let rank = |r: &&Row| (!r.online, r.kind == Kind::Computer, r.power != Power::OnBattery, r.level.unwrap_or(100));
        let lowest = self.rows.iter().filter(|r| r.level.is_some()).min_by_key(rank);
        let wanted = match &self.config.icon_source {
            IconSource::Each if !self.rows.is_empty() => {
                let one = |row: &Row| Wanted { number: icon_number(&row.id), glyph: glyph(Some(row)), tip: line(row) };
                self.rows.iter().map(one).collect()
            }
            source => {
                let pinned = match source {
                    IconSource::Device(id) => self.rows.iter().find(|r| r.id == *id),
                    _ => None,
                };
                let mut tip = String::from(self.texts.batteries);
                for row in &self.rows {
                    let next = format!("\n{}", line(row));
                    if tip.encode_utf16().count() + next.encode_utf16().count() > 126 {
                        break;
                    }
                    tip += &next;
                }
                if self.rows.is_empty() {
                    tip = format!("{tip}\n{}", if self.ready { self.texts.nothing } else { self.texts.searching });
                }
                vec![Wanted { number: tray::MAIN, glyph: glyph(pinned.or(lowest)), tip }]
            }
        };
        if self.tray.show(wanted, &mut self.pen) {
            // SAFETY: our own window.
            unsafe { SetTimer(self.window, TRAY_AGAIN, 3_000, None) };
        }
    }

    // ---- options

    pub fn save(&mut self, always: bool) {
        // The time of the last reading alone is not worth a write to the disk each time.
        let settled = |c: &Config| {
            let mut c = c.clone();
            c.devices.iter_mut().for_each(|d| (d.seen, d.trend) = (0, Trend::default()));
            c
        };
        let time = now();
        let old = time.saturating_sub(self.saved_at) > 1_800;
        let worth_it = always || old || settled(&self.config) != settled(&self.saved);
        if self.config != self.saved && worth_it && self.config.save() {
            self.saved = self.config.clone();
            self.saved_at = time;
        }
    }

    /// Change options and apply everything again. All of it is cheap.
    pub fn change(&mut self, edit: impl FnOnce(&mut Config)) {
        edit(&mut self.config);
        self.texts = self.config.language.unwrap_or_else(Language::of_windows).texts();
        self.restyle();
        self.update_rows();
        self.update_tray();
        self.relayout();
        self.schedule();
        self.save(true);
    }

    /// Change something of one device.
    pub fn change_device(&mut self, id: &str, edit: impl FnOnce(&mut Known)) {
        if let Some(reading) = self.readings.iter().find(|r| r.id == id) {
            self.config.remember(reading);
        }
        self.change(|c| _ = c.device_mut(id).map(edit));
    }

    // ---- typing a name

    pub fn finish_edit(&mut self, keep: bool) {
        let Some((id, text)) = self.edit.take() else { return };
        if keep {
            let text = text.trim().to_string();
            self.change_device(&id, |known| known.alias = Some(text).filter(|t| !t.is_empty() && *t != known.name));
        } else {
            self.redraw();
        }
    }

    pub fn type_text(&mut self, new: &str) {
        let Some((_, text)) = &mut self.edit else { return };
        text.extend(new.chars().filter(|c| !c.is_control()));
        *text = text.chars().take(60).collect();
        self.redraw();
    }

    /// One unit of UTF-16 from the keyboard. Emoji come in two.
    pub fn type_unit(&mut self, unit: u16) {
        const ERASE: u16 = 8;
        if unit == ERASE {
            if let Some((_, text)) = &mut self.edit {
                text.pop();
                self.redraw();
            }
            return;
        }
        let units: Vec<u16> = self.half.take().into_iter().chain(Some(unit)).collect();
        match String::from_utf16(&units) {
            Ok(text) => self.type_text(&text),
            Err(_) if units.len() == 1 => self.half = Some(unit),
            Err(_) => {}
        }
    }
}

fn sort(rows: &mut [Row], order: Order) {
    rows.sort_by(|a, b| {
        let by_kind = (a.kind, &a.name, &a.id).cmp(&(b.kind, &b.name, &b.id));
        match order {
            Order::Kind => by_kind,
            Order::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(by_kind),
            // Those that are off go last.
            Order::Level => (!a.online, a.level.unwrap_or(101)).cmp(&(!b.online, b.level.unwrap_or(101))).then(by_kind),
        }
    });
}

/// Number of the icon of one device, the same after every restart.
pub fn icon_number(id: &str) -> u32 {
    fingerprint(id).max(tray::MAIN + 1)
}

/// Nobody has touched the mouse or the keyboard for a while, and there is no film or game on the screen.
fn is_away(touched: u32) -> bool {
    // SAFETY: the state is one number.
    unsafe {
        if GetTickCount().wrapping_sub(touched) < AWAY * 1000 {
            return false;
        }
        let mut state = 0;
        let known = SHQueryUserNotificationState(&mut state) >= 0;
        !(known && matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE))
    }
}

/// When the last key press or movement came, in the clock of GetTickCount.
fn last_input() -> u32 {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: the structure says its own size.
    unsafe { if GetLastInputInfo(&mut last) == 0 { GetTickCount() } else { last.dwTime } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, kind: Kind, level: Option<u8>, online: bool) -> Row {
        Row {
            id: name.into(),
            name: name.into(),
            kind,
            level,
            trust: Trust::Exact,
            power: Power::OnBattery,
            online,
            hidden: false,
            caption: String::new(),
        }
    }

    #[test]
    fn orders_make_sense() {
        let names = |order| {
            let mut rows = vec![
                row("b", Kind::Mouse, Some(5), false),
                row("C", Kind::Headset, Some(20), true),
                row("a", Kind::Keyboard, Some(80), true),
                row("d", Kind::Other, None, true),
            ];
            sort(&mut rows, order);
            rows.iter().map(|r| r.name.clone()).collect::<String>()
        };
        assert_eq!(names(Order::Kind), "baCd");
        assert_eq!(names(Order::Level), "Cadb");
        assert_eq!(names(Order::Name), "abCd");
    }

    #[test]
    fn icons_of_devices_never_take_the_main_number() {
        assert!(icon_number("1532:00c1") > tray::MAIN);
        assert_ne!(icon_number("1532:00c1"), icon_number("046d:0afe"));
    }
}
