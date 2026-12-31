//! Icons next to the clock.

use crate::gfx::TextPainter;
use crate::ui::icon::{self, Glyph};
use crate::win::copy_to;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetSystemMetrics, HICON, SM_CXICON};

/// Number of the main icon. Windows remembers per number whether the user moved it to the
/// taskbar, so it must never change.
pub const MAIN: u32 = 1;

/// How one icon has to look.
#[derive(Clone, PartialEq, Debug)]
pub struct Wanted {
    pub number: u32,
    pub glyph: Glyph,
    pub tip: String,
}

pub struct Tray {
    window: HWND,
    message: u32,
    shown: Vec<Wanted>,
    /// Pictures of the last notifications. Windows still reads them for a while after the call.
    pictures: Vec<Icon>,
}

/// Destroys an icon when it is no longer needed.
struct Icon(HICON);

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: we made it.
        unsafe { DestroyIcon(self.0) };
    }
}

impl Tray {
    pub fn new(window: HWND, message: u32) -> Self {
        Tray { window, message, shown: Vec::new(), pictures: Vec::new() }
    }

    /// Bring the icons to the wanted state. Only what changed is sent to Windows.
    /// Returns true if this has to be called again in a moment: the taskbar was not ready, or an icon
    /// is new and Windows is still writing it down.
    pub fn show(&mut self, wanted: Vec<Wanted>, pen: &mut TextPainter) -> bool {
        self.shown.retain(|old| {
            let keep = wanted.iter().any(|new| new.number == old.number);
            if !keep {
                // SAFETY: the structure says its own size.
                unsafe { Shell_NotifyIconW(NIM_DELETE, &data(self.window, old.number)) };
            }
            keep
        });
        let (mut ready, mut added) = (true, false);
        for new in wanted {
            let old = self.shown.iter_mut().find(|old| old.number == new.number);
            if old.as_deref() == Some(&new) {
                continue;
            }
            let mut info = data(self.window, new.number);
            info.uFlags = NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
            info.uCallbackMessage = self.message;
            copy_to(&mut info.szTip, &new.tip);
            let mut handle: HICON = null_mut();
            if old.as_deref().is_none_or(|old| old.glyph != new.glyph)
                && let Some(icon) = icon::draw(pen, &new.glyph).and_then(|picture| icon::to_handle(&picture))
            {
                handle = icon;
                info.hIcon = icon;
                info.uFlags |= NIF_ICON;
            }
            // SAFETY: Windows copies the icon and the texts during the call.
            unsafe {
                match old {
                    Some(old) => {
                        if Shell_NotifyIconW(NIM_MODIFY, &info) != 0 {
                            *old = new;
                        } else {
                            ready = false;
                        }
                    }
                    None => {
                        // Adding fails if the icon is still there: Windows also says that the taskbar was
                        // created when its scale changes, and an answer that comes late counts as a failure.
                        if Shell_NotifyIconW(NIM_ADD, &info) != 0 || Shell_NotifyIconW(NIM_MODIFY, &info) != 0 {
                            info.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                            Shell_NotifyIconW(NIM_SETVERSION, &info);
                            self.shown.push(new);
                            added = true;
                        } else {
                            ready = false;
                        }
                    }
                }
                if !handle.is_null() {
                    DestroyIcon(handle);
                }
            }
        }
        if !ready {
            // Start over: the taskbar may have restarted and forgotten every icon.
            self.shown.clear();
        }
        added || !ready
    }

    pub fn has(&self, number: u32) -> bool {
        self.shown.iter().any(|s| s.number == number)
    }

    /// The taskbar restarted: every icon has to be added again.
    pub fn forget(&mut self) {
        self.shown.clear();
    }

    /// Where an icon is on the screen.
    pub fn place(&self, number: u32) -> Option<RECT> {
        let number = if self.has(number) { number } else { self.shown.first()?.number };
        // SAFETY: plain data in and out.
        unsafe {
            let mut id: NOTIFYICONIDENTIFIER = std::mem::zeroed();
            id.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
            id.hWnd = self.window;
            id.uID = number;
            let mut area = std::mem::zeroed();
            (Shell_NotifyIconGetRect(&id, &mut area) == 0 && area.right > area.left).then_some(area)
        }
    }

    /// Windows notification. It follows the user's "do not disturb" settings.
    pub fn notify(&mut self, title: &str, text: &str, glyph: Glyph, pen: &mut TextPainter) {
        let Some(first) = self.shown.first() else { return };
        // Windows drops the whole notification if the picture has any other size.
        // SAFETY: no pointers involved.
        let glyph = Glyph { size: unsafe { GetSystemMetrics(SM_CXICON) }, ..glyph };
        let mut info = data(self.window, first.number);
        info.uFlags = NIF_INFO;
        info.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_RESPECT_QUIET_TIME;
        copy_to(&mut info.szInfoTitle, title);
        copy_to(&mut info.szInfo, text);
        if let Some(icon) = icon::draw(pen, &glyph).and_then(|picture| icon::to_handle(&picture)) {
            info.hBalloonIcon = icon;
            self.pictures.push(Icon(icon));
            if self.pictures.len() > 8 {
                self.pictures.remove(0);
            }
        }
        // SAFETY: the picture stays alive for the next few notifications.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &info) };
    }

    pub fn remove_all(&mut self) {
        for icon in self.shown.drain(..) {
            // SAFETY: the structure says its own size.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &data(self.window, icon.number)) };
        }
    }
}

fn data(window: HWND, number: u32) -> NOTIFYICONDATAW {
    // SAFETY: plain data, all zero is valid.
    let mut info: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    info.hWnd = window;
    info.uID = number;
    info
}
