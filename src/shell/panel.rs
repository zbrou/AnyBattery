//! The panel as a window: place, size, colours, drawing and keyboard focus.

use super::app::App;
use super::{REST, beside, menu, save_energy, startup};
use crate::config::Theme;
use crate::gfx::Canvas;
use crate::ui::look::{self, Fonts, Look};
use crate::ui::{self, Page, Paper, Pointer, Scene, WIDTH};
use crate::win::{build, wide};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::Accessibility::NotifyWinEvent;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Distance to the edges of the screen.
const EDGE: f32 = 12.0;

/// Things that only exist while the panel is open.
pub struct Sheet {
    scale: f32,
    fonts: Fonts,
    canvas: Option<Canvas>,
}

/// The blurred background exists since Windows 11 22H2, and the user can turn it off.
fn can_blur(look: &Look) -> bool {
    build() >= 22_621 && look::transparency() && !look.contrast
}

impl App {
    /// Colours changed, in Windows or in the options.
    pub fn restyle(&mut self) {
        self.look = Look::new(self.config.theme, self.config.tint);
        self.light_taskbar = look::light_taskbar();
        self.see_through = self.config.glass && can_blur(&self.look);
        menu::set_dark((self.config.theme != Theme::System).then_some(self.look.dark));
        let attribute = |id: DWMWINDOWATTRIBUTE, value: i32| {
            // SAFETY: these attributes are four bytes long. Older versions of Windows return an error.
            unsafe { DwmSetWindowAttribute(self.window, id as _, (&raw const value).cast(), 4) };
        };
        attribute(DWMWA_USE_IMMERSIVE_DARK_MODE, self.look.dark as i32);
        attribute(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
        attribute(DWMWA_SYSTEMBACKDROP_TYPE, if self.see_through { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE });
        let border = self.look.back.mix(self.look.text, 16).0;
        attribute(DWMWA_BORDER_COLOR, ((border & 0xff) << 16 | (border & 0xff00) | (border >> 16 & 0xff)) as i32);
        if self.see_through {
            self.look = self.look.clone().on_glass();
        }
        let margin = if self.see_through { -1 } else { 0 };
        let margins = MARGINS { cxLeftWidth: margin, cxRightWidth: margin, cyTopHeight: margin, cyBottomHeight: margin };
        // SAFETY: valid window and structure.
        unsafe { DwmExtendFrameIntoClientArea(self.window, &margins) };
        self.redraw();
    }

    pub fn show(&mut self, anchor: u32) {
        if self.open {
            return;
        }
        // SAFETY: our own window.
        unsafe { KillTimer(self.window, REST) };
        save_energy(false);
        self.anchor = anchor;
        self.from = None;
        self.page = Page::List;
        self.scroll = 0.0;
        self.pointer = Pointer::default();
        self.open = true;
        self.update_rows();
        self.relayout();
        self.slide_in();
        // SAFETY: our own window.
        unsafe {
            SetForegroundWindow(self.window);
            SetFocus(self.window);
        }
        let summary: Vec<String> = self.rows.iter().map(|r| format!("{}: {}", r.name, r.percent())).collect();
        self.speak(&format!("{}. {}", self.texts.batteries, summary.join(". ")));
        self.schedule();
        self.start_scan();
        // SAFETY: no pointers involved.
        self.opened_at = unsafe { GetTickCount64() };
    }

    /// Show the panel, already drawn, coming from the side of the taskbar.
    fn slide_in(&mut self) {
        const STEPS: i32 = 9;
        // SAFETY: our own window; the device context is released.
        unsafe {
            let mut place = std::mem::zeroed();
            GetWindowRect(self.window, &mut place);
            let mut lively = 1;
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut lively).cast(), 0);
            let steps = if lively != 0 { STEPS } else { 0 };
            let icon = self.tray.place(self.anchor).unwrap_or(place);
            let direction = if icon.bottom <= place.top { -1.0 } else { 1.0 };
            let distance = 28.0 * self.scale() * direction;
            let window = self.window;
            let move_to = |offset: f32| {
                let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSIZE | SWP_NOZORDER;
                SetWindowPos(window, null_mut(), place.left, place.top + offset.round() as i32, 0, 0, flags);
            };
            if steps > 0 {
                move_to(distance);
            }
            ShowWindow(self.window, SW_SHOWNORMAL);
            let target = GetDC(self.window);
            self.paint(target);
            ReleaseDC(self.window, target);
            ValidateRect(self.window, null());
            for step in 1..=steps {
                // Fast at first and slower at the end.
                DwmFlush();
                move_to(distance * (1.0 - step as f32 / steps as f32).powi(3));
            }
        }
    }

    /// Have screen readers say something.
    fn speak(&self, text: &str) {
        // SAFETY: the text ends in zero.
        unsafe {
            SetWindowTextW(self.window, wide(text).as_ptr());
            NotifyWinEvent(EVENT_OBJECT_FOCUS, self.window, OBJID_CLIENT, CHILDID_SELF as i32);
        }
    }

    pub fn hide(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        self.edit = None;
        // SAFETY: our own window.
        unsafe {
            self.closed_at = GetTickCount64();
            ShowWindow(self.window, SW_HIDE);
            SetTimer(self.window, REST, 5_000, None);
        }
        self.sheet = None;
        self.regions.clear();
        self.save(false);
        self.schedule();
        save_energy(true);
    }

    fn scene(&self) -> Scene<'_> {
        Scene {
            page: self.page,
            rows: &self.rows,
            all: &self.all,
            config: &self.config,
            texts: self.texts,
            busy: self.busy,
            ready: self.ready,
            startup: startup::enabled(),
            beside: self.beside,
            glass: can_blur(&self.look),
            light_taskbar: self.light_taskbar,
            tip: !self.config.tip_seen && self.beside != Some(true) && self.ready && !self.rows.is_empty(),
            edit: self.edit.as_ref().map(|(id, text)| (id.as_str(), text.as_str())),
        }
    }

    /// Work out size and position again.
    pub fn relayout(&mut self) {
        if !self.open {
            return;
        }
        self.beside = beside::enabled(&self.tray);
        // SAFETY: plain data in and out; the monitor always exists because of "nearest".
        let (icon, work, scale) = unsafe {
            let icon = self.from.or_else(|| self.tray.place(self.anchor)).unwrap_or_else(|| {
                let mut p = POINT { x: 0, y: 0 };
                GetCursorPos(&mut p);
                RECT { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 1 }
            });
            self.from = Some(icon);
            let monitor = MonitorFromRect(&icon, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut unused) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
            (icon, info.rcWork, dpi as f32 / 96.0 * self.config.size.factor())
        };
        let mut sheet = self.sheet.take().filter(|s| s.scale == scale).unwrap_or_else(|| Sheet {
            scale,
            fonts: Fonts::new(scale),
            canvas: None,
        });
        let mut pen = std::mem::take(&mut self.pen);
        let paper = Paper { fonts: &sheet.fonts, look: &self.look, scale, pointer: Pointer::default(), scroll: 0.0 };
        let frame = ui::draw(None, &mut pen, &paper, &self.scene());
        self.pen = pen;
        (self.content, self.header) = (frame.height, frame.header);

        let edge = (EDGE * scale) as i32;
        let width = (WIDTH * scale).round() as i32;
        let height = ((frame.height * scale).round() as i32).min(work.bottom - work.top - 2 * edge);
        self.scroll = self.scroll.min(frame.height - height as f32 / scale).max(0.0);
        let mut x = (icon.left + icon.right - width) / 2;
        // Next to the taskbar, on whichever side of the screen it is.
        let mut y = work.bottom - height - edge;
        if icon.bottom <= work.top + edge {
            y = work.top + edge;
        } else if icon.left >= work.right || icon.right <= work.left {
            y = (icon.top + icon.bottom - height) / 2;
        } else if icon.bottom < work.bottom - edge {
            // Inside the window with the hidden icons.
            y = icon.top - height - edge;
        }
        x = x.clamp(work.left + edge, (work.right - width - edge).max(work.left + edge));
        y = y.clamp(work.top + edge, (work.bottom - height - edge).max(work.top + edge));
        if sheet.canvas.as_ref().is_none_or(|c| (c.width, c.height) != (width, height)) {
            sheet.canvas = Canvas::new(width, height);
        }
        self.sheet = Some(sheet);
        // SAFETY: our own window.
        unsafe { SetWindowPos(self.window, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_NOOWNERZORDER) };
        self.redraw();
    }

    pub fn redraw(&self) {
        if self.open {
            // SAFETY: our own window.
            unsafe { InvalidateRect(self.window, null(), 0) };
        }
    }

    pub fn paint(&mut self, target: HDC) {
        let Some(mut sheet) = self.sheet.take() else { return };
        if let Some(canvas) = &mut sheet.canvas {
            canvas.clear(self.look.back);
            let mut pen = std::mem::take(&mut self.pen);
            let (pointer, scroll) = (self.pointer, self.scroll);
            let paper = Paper { fonts: &sheet.fonts, look: &self.look, scale: sheet.scale, pointer, scroll };
            let frame = ui::draw(Some(canvas), &mut pen, &paper, &self.scene());
            self.pen = pen;
            self.regions = frame.regions;
            canvas.present(target);
        }
        self.sheet = Some(sheet);
    }

    pub fn scale(&self) -> f32 {
        self.sheet.as_ref().map_or(1.0, |s| s.scale)
    }

    /// Height of the panel in layout units.
    fn view(&self) -> f32 {
        self.sheet.as_ref().and_then(|s| s.canvas.as_ref()).map_or(0.0, |c| c.height as f32 / self.scale())
    }

    pub fn region_at(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (x as f32 / self.scale(), y as f32 / self.scale());
        let at = self.regions.iter().position(|r| r.area.contains(x, y))?;
        // What scrolls can be underneath the header.
        (y >= self.header || self.regions[at].area.bottom() <= self.header).then_some(at)
    }

    pub fn scroll_by(&mut self, distance: f32) {
        let next = (self.scroll + distance).clamp(0.0, (self.content - self.view()).max(0.0));
        if next != self.scroll {
            self.scroll = next;
            self.redraw();
        }
    }

    pub fn go(&mut self, page: Page) {
        // Between tabs the keyboard stays on the tabs.
        let same = matches!((self.page, page), (Page::Settings(_), Page::Settings(_)));
        self.page = page;
        self.scroll = 0.0;
        self.edit = None;
        self.pointer = Pointer { focus: self.pointer.focus.map(|at| if same { at } else { 0 }), ..Pointer::default() };
        self.relayout();
    }

    pub fn move_focus(&mut self, step: isize) {
        let count = self.regions.len() as isize;
        if count == 0 {
            return;
        }
        let next = match self.pointer.focus {
            Some(at) => (at as isize + step).rem_euclid(count),
            None if step > 0 => 0,
            None => count - 1,
        } as usize;
        self.pointer.focus = Some(next);
        self.speak(&self.regions[next].name);
        // Bring it into view, unless it is in the header.
        let area = self.regions[next].area;
        let fixed = area.y + self.scroll < self.header;
        if !fixed && area.bottom() + 12.0 > self.view() {
            self.scroll_by(area.bottom() + 12.0 - self.view());
        } else if !fixed && area.y < self.header + 4.0 {
            self.scroll_by(area.y - self.header - 36.0);
        }
        self.redraw();
    }
}
