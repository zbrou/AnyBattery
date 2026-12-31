//! The program: a window that stays hidden until its icon is pressed.
//!
//! Windows calls [`window_proc`] for everything. The state lives in [`APP`] and is only
//! borrowed for short moments, never while a menu or a message box is open.

mod actions;
mod app;
mod beside;
mod clipboard;
mod menu;
mod panel;
mod startup;
mod tray;

use crate::brand;
use crate::config::Config;
use crate::model::Reading;
use crate::report;
use crate::ui::{Action, Page};
use crate::win::{Owned, narrow, wide};
use app::App;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, HDC};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{NIN_SELECT, NINF_KEY};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// Messages to ourselves.
const TRAY: u32 = WM_APP + 1;
const SCANNED: u32 = WM_APP + 2;
const SHOW: u32 = WM_APP + 3;
const REPORTED: u32 = WM_APP + 4;

// Timers.
const CHECK: usize = 1;
const CHANGED: usize = 2;
const TRAY_AGAIN: usize = 3;
const REST: usize = 4;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Use the state, unless it is already in use further up the stack.
fn app<R>(work: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|slot| slot.try_borrow_mut().ok()?.as_mut().map(work))
}

/// Run the program. Returns the exit code.
pub fn run() -> i32 {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| arguments.iter().any(|a| a.eq_ignore_ascii_case(name));
    if let Some(at) = arguments.iter().position(|a| a.eq_ignore_ascii_case("/report")) {
        let Some(path) = arguments.get(at + 1) else { return 2 };
        return std::fs::write(path, report::create(&crate::hid::devices())).is_err() as i32;
    }
    // The installer uses these three.
    if has("/quit") {
        close_running();
        return 0;
    }
    if has("/uninstall") {
        close_running();
        startup::set(false);
        Config::erase();
        return 0;
    }
    // Only the first time. A new version respects what the user chose.
    if has("/installed") {
        startup::set(true);
    }
    let quiet = has(startup::QUIET);
    // Another file, such as a newer version that was just downloaded, takes the place of the one that is running.
    if !quiet && running_file().zip(std::env::current_exe().ok()).is_some_and(|(there, here)| there != here) {
        close_running();
    }
    start(quiet)
}

/// Where the program that is running is.
fn running_file() -> Option<std::path::PathBuf> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the length matches the buffer; the process is closed.
    unsafe {
        let window = FindWindowW(wide(brand::CLASS).as_ptr(), null());
        let mut id = 0;
        GetWindowThreadProcessId(window, &mut id);
        let process = Owned::valid(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id))?;
        (QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut length) != 0)
            .then(|| narrow(&path[..length as usize]).into())
    }
}

fn start(quiet: bool) -> i32 {
    // SAFETY: standard start of a Windows program; every pointer lives long enough.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = wide(brand::CLASS);
        let lock = CreateMutexW(null(), 0, wide(&format!("Local\\{}", brand::CLASS)).as_ptr());
        if lock.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            let running = FindWindowW(class.as_ptr(), null());
            if !running.is_null() && !quiet {
                let mut process = 0;
                GetWindowThreadProcessId(running, &mut process);
                AllowSetForegroundWindow(process);
                PostMessageW(running, SHOW, 0, 0);
            }
            return 0;
        }

        let module = GetModuleHandleW(null());
        let definition = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: module,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: LoadIconW(module, std::ptr::without_provenance(1)),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        if RegisterClassExW(&definition) == 0 {
            return 1;
        }
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.as_ptr(),
            wide(brand::NAME).as_ptr(),
            WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if window.is_null() {
            return 1;
        }

        let state = App::new(window);
        APP.with(|slot| *slot.borrow_mut() = Some(state));
        watch_devices(window);
        save_energy(true);
        startup::repair();
        app(|a| {
            a.restyle();
            a.update_tray();
            a.schedule();
            a.start_scan();
        });
        if quiet {
            SetTimer(window, REST, 10_000, None);
        } else {
            app(|a| a.show(tray::MAIN));
        }

        let mut message = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        APP.with(|slot| slot.borrow_mut().take());
        CloseHandle(lock);
    }
    0
}

/// Ask the program that is running to finish, and wait until its file is free.
fn close_running() {
    // SAFETY: the window and the process belong to this same program.
    unsafe {
        let window = FindWindowW(wide(brand::CLASS).as_ptr(), null());
        if window.is_null() {
            return;
        }
        let mut id = 0;
        GetWindowThreadProcessId(window, &mut id);
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
        PostMessageW(window, WM_CLOSE, 0, 0);
        if !process.is_null() {
            WaitForSingleObject(process, 5_000);
            CloseHandle(process);
        }
    }
}

/// Ask to be told when a HID device comes or goes.
fn watch_devices(window: HWND) {
    // SAFETY: the filter is copied by the call.
    unsafe {
        let mut filter: DEV_BROADCAST_DEVICEINTERFACE_W = std::mem::zeroed();
        filter.dbcc_size = size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32;
        filter.dbcc_devicetype = DBT_DEVTYP_DEVICEINTERFACE as _;
        filter.dbcc_classguid = GUID_DEVINTERFACE_HID;
        RegisterDeviceNotificationW(window, (&raw const filter).cast(), DEVICE_NOTIFY_WINDOW_HANDLE);
    }
}

/// While nobody is looking, run on the slow cores and be the first to give memory back.
fn save_energy(on: bool) {
    // SAFETY: both structures match the class they are sent with.
    unsafe {
        let speed = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
        };
        let memory =
            MEMORY_PRIORITY_INFORMATION { MemoryPriority: if on { MEMORY_PRIORITY_LOW } else { MEMORY_PRIORITY_NORMAL } };
        let me = GetCurrentProcess();
        SetProcessInformation(me, ProcessPowerThrottling, (&raw const speed).cast(), size_of_val(&speed) as u32);
        SetProcessInformation(me, ProcessMemoryPriority, (&raw const memory).cast(), size_of_val(&memory) as u32);
    }
}

// ---- what Windows tells us

/// Horizontal and vertical position inside a message.
fn point(value: LPARAM) -> (i32, i32) {
    (value as i16 as i32, (value >> 16) as i16 as i32)
}

fn key(window: HWND, code: VIRTUAL_KEY) {
    if app(|a| a.edit.is_some()) == Some(true) {
        match code {
            VK_RETURN => _ = app(|a| a.finish_edit(true)),
            VK_ESCAPE => _ = app(|a| a.finish_edit(false)),
            _ => {}
        }
        return;
    }
    let back = |a: &mut App| {
        if a.page != Page::List {
            a.go(Page::List)
        }
    };
    match code {
        VK_ESCAPE => _ = app(|a| if a.page == Page::List { a.hide() } else { a.go(Page::List) }),
        VK_F5 => actions::act(window, Action::Refresh, None),
        // SAFETY: no pointers involved.
        VK_TAB => _ = app(|a| a.move_focus(if unsafe { GetKeyState(VK_SHIFT as i32) } < 0 { -1 } else { 1 })),
        VK_DOWN | VK_RIGHT => _ = app(|a| a.move_focus(1)),
        VK_UP | VK_LEFT => _ = app(|a| a.move_focus(-1)),
        VK_NEXT => _ = app(|a| a.scroll_by(200.0)),
        VK_PRIOR => _ = app(|a| a.scroll_by(-200.0)),
        VK_BACK | VK_BROWSER_BACK => _ = app(back),
        VK_SPACE | VK_RETURN | VK_APPS => {
            let target = app(|a| a.pointer.focus.and_then(|i| a.regions.get(i).cloned())).flatten();
            if let Some(region) = target {
                actions::act(window, region.action, Some(region.area));
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        // The whole window is ours to draw; Windows only adds the shadow and the round corners.
        WM_NCCALCSIZE => return 0,
        WM_NCHITTEST => return HTCLIENT as LRESULT,
        WM_ERASEBKGND => return 1,
        // Always painted as active, or the blurred background would turn solid behind our own menus.
        // SAFETY: forwarded as it came.
        WM_NCACTIVATE => return unsafe { DefWindowProcW(window, message, 1, -1) },
        WM_PAINT => {
            // SAFETY: BeginPaint and EndPaint go in pairs.
            unsafe {
                let mut paint = std::mem::zeroed();
                let target = BeginPaint(window, &mut paint);
                app(|a| a.paint(target));
                EndPaint(window, &paint);
            }
            return 0;
        }
        WM_PRINTCLIENT => {
            app(|a| a.paint(wparam as HDC));
            return 0;
        }
        WM_ACTIVATE if wparam & 0xffff == WA_INACTIVE as usize => {
            app(|a| {
                if !a.covered {
                    a.hide()
                }
            });
            return 0;
        }

        REPORTED => {
            // SAFETY: made by `make_report` with Box::into_raw, and each message arrives once.
            let text = unsafe { Box::from_raw(lparam as *mut String) };
            actions::reported(window, &text);
            return 0;
        }
        SCANNED => {
            // SAFETY: made by `start_scan` with Box::into_raw, and each message arrives once.
            let readings = unsafe { Box::from_raw(lparam as *mut Vec<Reading>) };
            app(|a| a.scanned(*readings));
            return 0;
        }
        SHOW => {
            app(|a| a.show(tray::MAIN));
            return 0;
        }
        TRAY => {
            tray_event(window, lparam as u32 & 0xffff, (lparam >> 16) as u16 as u32, point(wparam as LPARAM));
            return 0;
        }

        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            app(|a| {
                let hot = a.region_at(x, y);
                if hot != a.pointer.hot || a.pointer.focus.is_some() {
                    a.pointer.hot = hot;
                    a.pointer.focus = None;
                    a.redraw();
                }
            });
            let size = size_of::<TRACKMOUSEEVENT>() as u32;
            let mut track = TRACKMOUSEEVENT { cbSize: size, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
            // SAFETY: valid structure.
            unsafe { TrackMouseEvent(&mut track) };
            return 0;
        }
        WM_MOUSELEAVE => {
            app(|a| {
                a.pointer.hot = None;
                a.redraw();
            });
            return 0;
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(lparam);
            app(|a| {
                a.pointer.down = a.region_at(x, y);
                a.pointer.focus = None;
                if a.edit.is_some() {
                    a.finish_edit(true);
                    a.pointer.down = None;
                }
                a.redraw();
            });
            return 0;
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let (x, y) = point(lparam);
            let right = message == WM_RBUTTONUP;
            let target = app(|a| {
                let at = a.region_at(x, y);
                let down = std::mem::take(&mut a.pointer.down);
                a.redraw();
                at.filter(|_| right || down == at).and_then(|i| a.regions.get(i).cloned())
            })
            .flatten();
            if let Some(region) = target.filter(|r| !right || matches!(r.action, Action::Device(_))) {
                actions::act(window, region.action, Some(region.area));
            }
            return 0;
        }
        WM_MOUSEWHEEL => {
            let notches = (wparam >> 16) as i16 as f32 / 120.0;
            app(|a| a.scroll_by(-notches * 60.0));
            return 0;
        }
        WM_KEYDOWN => {
            key(window, wparam as VIRTUAL_KEY);
            return 0;
        }
        WM_CHAR => {
            const PASTE: u16 = 22;
            let pasted = if wparam as u16 == PASTE { clipboard::paste(window) } else { None };
            app(|a| match pasted {
                Some(text) => a.type_text(&text),
                None => a.type_unit(wparam as u16),
            });
            return 0;
        }

        WM_TIMER => {
            timer(window, wparam);
            return 0;
        }
        // Several of these come together, so wait until they stop.
        WM_DEVICECHANGE => {
            // SAFETY: our own window.
            unsafe { SetTimer(window, CHANGED, 1_500, None) };
            return 1;
        }
        WM_POWERBROADCAST => {
            if wparam as u32 == PBT_APMRESUMEAUTOMATIC {
                // SAFETY: our own window.
                unsafe { SetTimer(window, CHANGED, 3_000, None) };
            }
            return 1;
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_THEMECHANGED | WM_DPICHANGED => {
            app(|a| {
                a.restyle();
                a.update_tray();
                a.from = None;
                a.relayout();
            });
        }
        WM_ENDSESSION if wparam != 0 => _ = app(|a| a.save(true)),
        // Alt+F4 closes the panel, not the program. The installer sends WM_CLOSE itself.
        WM_SYSCOMMAND if wparam & 0xfff0 == SC_CLOSE as usize => {
            app(App::hide);
            return 0;
        }
        WM_CLOSE => {
            // SAFETY: our own window.
            unsafe { DestroyWindow(window) };
            return 0;
        }
        WM_DESTROY => {
            app(|a| {
                a.tray.remove_all();
                a.save(true);
            });
            // SAFETY: ends the message loop.
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        _ if message == taskbar_created() => {
            app(|a| {
                a.tray.forget();
                a.update_tray();
            });
            return 0;
        }
        _ => {}
    }
    // SAFETY: forwarded as it came.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Something happened on an icon next to the clock. Windows only gives the low half of its number.
fn tray_event(window: HWND, event: u32, number: u32, (x, y): (i32, i32)) {
    const KEY_SELECT: u32 = NIN_SELECT | NINF_KEY;
    // SAFETY: no pointers involved.
    let time = unsafe { GetTickCount64() };
    match event {
        NIN_SELECT | KEY_SELECT => {
            app(|a| {
                if a.open {
                    // Windows says it twice when the icon is chosen with the Enter key.
                    if time - a.opened_at > 300 {
                        a.hide();
                    }
                } else if time - a.closed_at > 250 {
                    // Pressing the icon takes the focus away, which has just closed the panel.
                    let numbers = a.rows.iter().map(|r| app::icon_number(&r.id));
                    let anchor = numbers.into_iter().find(|n| n & 0xffff == number).unwrap_or(tray::MAIN);
                    a.show(anchor);
                }
            });
        }
        WM_CONTEXTMENU => actions::tray_menu(window, x, y),
        // The pointer is on the icon: have a fresh level ready before it is pressed.
        WM_MOUSEMOVE => {
            app(|a| {
                if !a.open && !a.busy && time - a.scanned_at > 30_000 {
                    a.start_scan();
                }
            });
        }
        _ => {}
    }
}

fn timer(window: HWND, id: usize) {
    if id != CHECK {
        // SAFETY: our own timer. All but one ring once.
        unsafe { KillTimer(window, id) };
    }
    match id {
        CHECK | CHANGED => _ = app(App::check),
        TRAY_AGAIN => {
            beside::follow();
            app(|a| {
                a.update_tray();
                a.relayout();
            });
        }
        // Give back once the memory that was only needed to start or to show the panel.
        // SAFETY: our own process.
        REST => _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) },
        _ => {}
    }
}

/// Number of the message Windows sends when the taskbar starts again.
fn taskbar_created() -> u32 {
    use std::sync::OnceLock;
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: the name ends in zero.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) })
}
