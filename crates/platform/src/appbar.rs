//! Reserving desktop space, the way the taskbar does, for a panel that never hides.

use loftbar_core::config::Position;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::{ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use crate::surface::Surface;

/// The shell notifies app bars through a message of their choice. Nothing is done with
/// it: a change of the work area already arrives as a system-changed event.
const CALLBACK: u32 = WM_APP + 2;

/// A registration with the shell. Dropping it gives the space back.
pub struct AppBar {
    hwnd: HWND,
    reserved: Option<(Position, RECT)>,
}

impl AppBar {
    pub fn new(surface: &Surface) -> Self {
        Self { hwnd: surface.hwnd(), reserved: None }
    }

    fn message(&self, message: u32, data: &mut APPBARDATA) -> usize {
        data.cbSize = size_of::<APPBARDATA>() as u32;
        data.hWnd = self.hwnd;
        // SAFETY: `data` is initialised and outlives the call.
        unsafe { SHAppBarMessage(message, data) }
    }

    /// Keeps the surface's rectangle free of other windows. Asking again for what is
    /// already reserved does nothing, so a work-area change caused by the reservation
    /// itself does not echo.
    pub fn reserve(&mut self, surface: &Surface, edge: Position) {
        let area = surface.rect();
        let monitor = surface.monitor();
        let (left, top) = monitor.to_px(area.x, area.y);
        let (right, bottom) = monitor.to_px(area.right(), area.bottom());
        let rect = RECT { left, top, right, bottom };
        if self.reserved == Some((edge, rect)) {
            return;
        }
        if self.reserved.is_none() {
            self.message(ABM_NEW, &mut APPBARDATA { uCallbackMessage: CALLBACK, ..Default::default() });
        }
        let mut data = APPBARDATA {
            uEdge: match edge {
                Position::Top => ABE_TOP,
                Position::Left => ABE_LEFT,
                Position::Right => ABE_RIGHT,
            },
            rc: rect,
            ..Default::default()
        };
        self.message(ABM_QUERYPOS, &mut data);
        self.message(ABM_SETPOS, &mut data);
        self.reserved = Some((edge, rect));
    }

    pub fn release(&mut self) {
        if self.reserved.take().is_some() {
            self.message(ABM_REMOVE, &mut APPBARDATA::default());
        }
    }
}

impl Drop for AppBar {
    fn drop(&mut self) {
        self.release();
    }
}
