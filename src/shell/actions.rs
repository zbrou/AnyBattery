//! What happens when something is pressed. Menus run their own message loop, so nothing
//! here may hold the state while one is open.

use super::app::App;
use super::menu::{self, Corner, Item};
use super::{REPORTED, app, beside, clipboard, startup};
use crate::config::{Detail, INTERVALS, IconSource, LOW_LEVELS, Order, Size};
use crate::gfx::Rect;
use crate::i18n::Language;
use crate::ui::{Action, Page, Pick, Switch, Tab};
use crate::win::wide;
use crate::{brand, report};
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT};
use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn act(window: HWND, action: Action, area: Option<Rect>) {
    let area = area.unwrap_or_default();
    match action {
        Action::Refresh => _ = app(App::start_scan),
        Action::Settings(tab) => _ = app(|a| a.go(Page::Settings(tab))),
        Action::Back => _ = app(|a| a.go(Page::List)),
        Action::CloseTip => _ = app(|a| a.change(|c| c.tip_seen = true)),
        Action::Style(view) => _ = app(|a| a.change(|c| c.view = view)),
        Action::Theme(theme) => _ = app(|a| a.change(|c| c.theme = theme)),
        Action::Tint(tint) => _ = app(|a| a.change(|c| c.tint = tint)),
        Action::Icon(icon) => _ = app(|a| a.change(|c| c.icon = icon)),
        Action::Flip(Switch::Glass) => _ = app(|a| a.change(|c| c.glass = !c.glass)),
        Action::Flip(Switch::Full) => _ = app(|a| a.change(|c| c.full = !c.full)),
        Action::Flip(Switch::Startup) => flip_startup(window),
        Action::Flip(Switch::Beside) => flip_beside(window),
        Action::Eye(id) => {
            app(|a| {
                a.change_device(&id, |known| known.hidden = !known.hidden);
                a.start_scan();
            });
        }
        Action::Pick(pick) => choose(window, pick, area),
        Action::Device(id) => device_menu(window, id, area),
        Action::Report => make_report(window),
        Action::Website => browse(window, brand::WEBSITE),
    }
}

/// Run something that shows a menu or a message in front of the panel.
fn covered<R>(window: HWND, work: impl FnOnce() -> R) -> R {
    app(|a| a.covered = true);
    let result = work();
    app(|a| {
        a.covered = false;
        a.pointer.down = None;
        // SAFETY: no pointers involved.
        if unsafe { GetForegroundWindow() } != window {
            a.hide();
        }
    });
    result
}

fn message(window: HWND, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    // SAFETY: both texts end in zero.
    covered(window, || unsafe { MessageBoxW(window, wide(text).as_ptr(), wide(brand::NAME).as_ptr(), style) })
}

fn browse(window: HWND, address: &str) {
    // SAFETY: both texts end in zero.
    unsafe { ShellExecuteW(window, wide("open").as_ptr(), wide(address).as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

fn flip_startup(window: HWND) {
    if !startup::set(!startup::enabled()) {
        refused(window);
    }
    app(|a| a.redraw());
}

fn flip_beside(window: HWND) {
    let shown = app(|a| a.beside).flatten().unwrap_or(false);
    if !beside::set(!shown) {
        refused(window);
    }
    app(|a| a.change(|c| c.tip_seen = true));
}

fn refused(window: HWND) {
    let text = app(|a| a.texts.not_allowed).unwrap_or_default();
    message(window, text, MB_OK | MB_ICONWARNING);
}

pub fn tray_menu(window: HWND, x: i32, y: i32) {
    let Some(texts) = app(|a| a.texts) else { return };
    let items = [
        Item::new(texts.open),
        Item::new(texts.refresh),
        Item::new(texts.settings),
        Item::line(),
        Item::checked(texts.startup, startup::enabled()),
        Item::new(texts.exit),
    ];
    match covered(window, || menu::show(window, &items, x, y, Corner::BottomRight)) {
        Some(0) => _ = app(|a| a.show(a.anchor)),
        Some(1) => _ = app(App::start_scan),
        Some(2) => {
            app(|a| {
                a.show(a.anchor);
                a.go(Page::Settings(Tab::General));
            });
        }
        Some(4) => flip_startup(window),
        // SAFETY: our own window.
        Some(5) => _ = unsafe { DestroyWindow(window) },
        _ => {}
    }
}

/// From layout units of the panel to a point of the screen.
fn on_screen(window: HWND, x: f32, y: f32) -> POINT {
    let scale = app(|a| a.scale()).unwrap_or(1.0);
    let mut p = POINT { x: (x * scale) as i32, y: (y * scale) as i32 };
    // SAFETY: valid window and point.
    unsafe { ClientToScreen(window, &mut p) };
    p
}

fn device_menu(window: HWND, id: String, area: Rect) {
    let Some((texts, pinned, hidden, online)) = app(|a| {
        let row = a.all.iter().find(|r| r.id == id);
        let pinned = a.config.icon_source == IconSource::Device(id.clone());
        (a.texts, pinned, row.is_some_and(|r| r.hidden), a.rows.iter().any(|r| r.id == id && r.online))
    }) else {
        return;
    };
    let mut items =
        vec![Item::checked(texts.menu_pin, pinned), Item::new(texts.menu_rename), Item::checked(texts.menu_hide, hidden)];
    if !online {
        items.push(Item::new(texts.menu_forget));
    }
    // At the pointer, or on the device itself when it was chosen with the keyboard.
    let mut p = POINT { x: 0, y: 0 };
    let scale = app(|a| a.scale()).unwrap_or(1.0);
    // SAFETY: plain data in and out.
    let inside = unsafe {
        GetCursorPos(&mut p);
        let mut inside = p;
        ScreenToClient(window, &mut inside);
        area.contains(inside.x as f32 / scale, inside.y as f32 / scale)
    };
    if !inside {
        p = on_screen(window, area.x + 48.0, area.y + area.h * 0.7);
    }
    let choice = covered(window, || menu::show(window, &items, p.x, p.y, Corner::TopLeft));
    app(|a| match choice {
        Some(0) => a.change(|c| c.icon_source = if pinned { IconSource::Lowest } else { IconSource::Device(id) }),
        Some(1) if a.open => {
            let name = a.all.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default();
            a.edit = Some((id, name));
            a.redraw();
        }
        Some(2) => a.change_device(&id, |known| known.hidden = !known.hidden),
        Some(3) => a.change(|c| c.devices.retain(|d| d.id != id)),
        _ => {}
    });
}

/// Menu with the values of an option.
fn choose(window: HWND, pick: Pick, area: Rect) {
    fn list<T: PartialEq>(names: &[&str], values: &[T], current: T) -> Vec<Item> {
        names.iter().zip(values).map(|(name, value)| Item::checked(*name, *value == current)).collect()
    }
    let Some((items, ids)) = app(|a| {
        let (c, t) = (&a.config, a.texts);
        // The list can change while the menu is open.
        let ids: Vec<String> = a.rows.iter().map(|r| r.id.clone()).collect();
        let items = match pick {
            Pick::Size => list(&t.sizes, Size::ALL, c.size),
            Pick::Detail => list(&t.details, Detail::ALL, c.detail),
            Pick::Order => list(&t.orders, Order::ALL, c.order),
            Pick::IconSource => {
                let mut items = vec![
                    Item::checked(t.icon_lowest, c.icon_source == IconSource::Lowest),
                    Item::checked(t.icon_each, c.icon_source == IconSource::Each),
                ];
                items.extend(a.rows.iter().map(|r| Item::checked(&*r.name, c.icon_source == IconSource::Device(r.id.clone()))));
                items
            }
            Pick::Low => LOW_LEVELS.iter().map(|v| Item::checked(t.low_value(*v), *v == c.low)).collect(),
            Pick::Every => INTERVALS.iter().map(|v| Item::checked(t.every_value(*v), *v == c.every)).collect(),
            Pick::Language => std::iter::once(Item::checked(t.like_windows, c.language.is_none()))
                .chain(Language::ALL.iter().map(|l| Item::checked(l.texts().language, c.language == Some(*l))))
                .collect(),
        };
        (items, ids)
    }) else {
        return;
    };
    let p = on_screen(window, area.right(), area.bottom() + 2.0);
    let Some(choice) = covered(window, || menu::show(window, &items, p.x, p.y, Corner::TopRight)) else { return };
    app(|a| {
        let source = match choice {
            0 => IconSource::Lowest,
            1 => IconSource::Each,
            n => ids.get(n - 2).cloned().map_or(IconSource::Lowest, IconSource::Device),
        };
        if pick == Pick::Low {
            a.warned.clear();
        }
        a.change(|c| match pick {
            Pick::Size => c.size = Size::ALL[choice],
            Pick::Detail => c.detail = Detail::ALL[choice],
            Pick::Order => c.order = Order::ALL[choice],
            Pick::IconSource => c.icon_source = source,
            Pick::Low => c.low = LOW_LEVELS[choice],
            Pick::Every => c.every = INTERVALS[choice],
            Pick::Language => c.language = choice.checked_sub(1).map(|n| Language::ALL[n]),
        });
    });
}

/// Copy a description of the connected devices, to ask for support of a new one.
fn make_report(window: HWND) {
    let window = window as usize;
    // The devices can take some seconds to answer. If it cannot start, nothing happens.
    let task = move || {
        let text = Box::into_raw(Box::new(report::create(&crate::hid::devices())));
        // SAFETY: the window procedure takes the box back; if the message cannot be sent we do.
        unsafe {
            if PostMessageW(window as HWND, REPORTED, 0, text as LPARAM) == 0 {
                drop(Box::from_raw(text));
            }
        }
    };
    _ = std::thread::Builder::new().stack_size(crate::scan::STACK).spawn(task);
}

/// The description is ready.
pub fn reported(window: HWND, text: &str) {
    if !clipboard::copy(window, text) {
        return;
    }
    let question = app(|a| a.texts.report_ready).unwrap_or_default();
    if message(window, question, MB_YESNO | MB_ICONINFORMATION) == IDYES {
        browse(window, &format!("{}/issues/new?template=device.yml", brand::WEBSITE));
    }
}
