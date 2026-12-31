//! Plain text to and from the clipboard.

use crate::win::{narrow, wide};
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;

const UNICODE_TEXT: u32 = 13;

pub fn copy(window: HWND, text: &str) -> bool {
    let data = wide(text);
    // SAFETY: the block has room for the text; Windows owns it once SetClipboardData succeeds.
    unsafe {
        if OpenClipboard(window) == 0 {
            return false;
        }
        EmptyClipboard();
        let block = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        let target = GlobalLock(block).cast::<u16>();
        let mut done = false;
        if !target.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
            GlobalUnlock(block);
            done = !SetClipboardData(UNICODE_TEXT, block).is_null();
        }
        if !done && !block.is_null() {
            GlobalFree(block);
        }
        CloseClipboard();
        done
    }
}

pub fn paste(window: HWND) -> Option<String> {
    // SAFETY: the block is read while the clipboard is open and never past its size.
    unsafe {
        if OpenClipboard(window) == 0 {
            return None;
        }
        let block = GetClipboardData(UNICODE_TEXT);
        let mut text = None;
        if !block.is_null() {
            let source = GlobalLock(block).cast::<u16>();
            if !source.is_null() {
                text = Some(narrow(std::slice::from_raw_parts(source, GlobalSize(block) / 2)));
                GlobalUnlock(block);
            }
        }
        CloseClipboard();
        text
    }
}
