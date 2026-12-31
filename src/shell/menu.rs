//! Native pop-up menus, dark when the rest of the panel is dark.

use crate::win::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct Item {
    pub text: String,
    pub checked: bool,
    /// Line between groups. Ignores the text.
    pub line: bool,
}

impl Item {
    pub fn new(text: impl Into<String>) -> Self {
        Item { text: text.into(), checked: false, line: false }
    }

    pub fn checked(text: impl Into<String>, checked: bool) -> Self {
        Item { text: text.into(), checked, line: false }
    }

    pub fn line() -> Self {
        Item { text: String::new(), checked: false, line: true }
    }
}

/// Where the menu opens from a point.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    /// Down and to the right.
    TopLeft,
    /// Down and to the left.
    TopRight,
    /// Up and to the left, for the taskbar.
    BottomRight,
}

/// Show a menu and wait. Returns the position of the chosen item.
///
/// It runs its own message loop, so the program must not hold its state while it is open.
pub fn show(window: HWND, items: &[Item], x: i32, y: i32, corner: Corner) -> Option<usize> {
    let place = match corner {
        Corner::TopLeft => TPM_LEFTALIGN | TPM_TOPALIGN,
        Corner::TopRight => TPM_RIGHTALIGN | TPM_TOPALIGN,
        Corner::BottomRight => TPM_RIGHTALIGN | TPM_BOTTOMALIGN,
    };
    // SAFETY: the menu is destroyed before returning; texts live during the calls.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (index, item) in items.iter().enumerate() {
            if item.line {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            } else {
                let state = if item.checked { MF_CHECKED } else { MF_UNCHECKED };
                // An ampersand would underline the next letter.
                AppendMenuW(menu, MF_STRING | state, index + 1, wide(&item.text.replace('&', "&&")).as_ptr());
            }
        }
        // Without this the menu stays open when the user clicks elsewhere.
        SetForegroundWindow(window);
        let choice = TrackPopupMenu(menu, place | TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, 0, window, null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        (choice > 0).then(|| choice as usize - 1)
    }
}

/// Tell Windows whether this program's menus are dark. Windows only offers this without a
/// name, by number, since 2019. If it ever goes away the menus are just light.
pub fn set_dark(dark: Option<bool>) {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    if crate::win::build() < 18_362 {
        return;
    }
    // SAFETY: both functions have had these signatures since build 18362.
    unsafe {
        let library = LoadLibraryExW(wide("uxtheme.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if library.is_null() {
            return;
        }
        let set = GetProcAddress(library, SET_PREFERRED_APP_MODE as *const u8);
        let flush = GetProcAddress(library, FLUSH_MENU_THEMES as *const u8);
        if let (Some(set), Some(flush)) = (set, flush) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            // 1: follow Windows, 2: always dark, 3: always light.
            set(match dark {
                None => 1,
                Some(true) => 2,
                Some(false) => 3,
            });
            flush();
        }
    }
}
