//! Whether a game, a film or a slide show has a monitor to itself.
//!
//! Windows answers a question close to this one (`SHQueryUserNotificationState`), but its
//! "busy" is not ours to rely on: a user's panel stayed hidden while nothing but the
//! desktop was in front, and "busy" never says which monitor is taken. So only the two
//! things Windows alone can know are asked of it, an exclusive-mode game and the user's
//! presentation settings, and the window in front is looked at here.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::Shell::{QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetShellWindow, GetWindowLongPtrW, GetWindowRect, WS_CAPTION,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_MAXIMIZE, WS_MINIMIZE, WS_THICKFRAME, WS_VISIBLE,
};

use crate::system::Monitor;

/// Left, top, right, bottom in screen pixels.
type Bounds = (i32, i32, i32, i32);

/// The classes of the windows the desktop is made of: the icons and the wallpaper.
const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];

/// A program that has a monitor to itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FullscreenApp {
    /// Tells one such program from another for as long as its window lives. Zero when it
    /// is Windows that says the screen is taken.
    pub id: isize,
    /// The class of its window, or what Windows said. For the log, not for the user.
    pub what: String,
}

/// What a window says about itself, as far as filling a monitor goes.
#[derive(Clone, Copy, Debug)]
struct Front {
    bounds: Bounds,
    style: u32,
    ex_style: u32,
    /// It is the desktop itself.
    desktop: bool,
    /// Windows keeps it from being seen: a window of another virtual desktop, or one of
    /// the system's own that waits for its moment.
    cloaked: bool,
}

impl Front {
    /// Whether this window has `monitor` to itself.
    fn fills(self, monitor: Bounds) -> bool {
        let has = |bit: u32| self.style & bit != 0;
        let (window, shown) = (self.bounds, has(WS_VISIBLE.0) && !has(WS_MINIMIZE.0) && !self.cloaked);
        let covers = window.0 <= monitor.0 && window.1 <= monitor.1 && window.2 >= monitor.2 && window.3 >= monitor.3;
        // A maximized window that kept its frame is an ordinary one. It covers a monitor
        // only where no taskbar keeps room for itself.
        let framed = self.style & WS_CAPTION.0 == WS_CAPTION.0 || has(WS_THICKFRAME.0);
        let maximized = has(WS_MAXIMIZE.0) && framed;
        // Drawn over the screen, but not something the user is in.
        let overlay = self.ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0) != 0;
        shown && covers && !self.desktop && !maximized && !overlay
    }
}

/// The program that has `monitor` to itself, if one does: not the moment to slide a panel
/// over it.
pub fn fullscreen_app_on(monitor: &Monitor) -> Option<FullscreenApp> {
    // SAFETY: no arguments.
    let said = unsafe { SHQueryUserNotificationState() }.ok();
    if said == Some(QUNS_RUNNING_D3D_FULL_SCREEN) || said == Some(QUNS_PRESENTATION_MODE) {
        let what = if said == Some(QUNS_PRESENTATION_MODE) { "presentation settings" } else { "a game in exclusive mode" };
        return Some(FullscreenApp { id: 0, what: what.to_owned() });
    }
    // SAFETY: no arguments; the handle is only looked at.
    let hwnd = unsafe { GetForegroundWindow() };
    let (front, class) = look_at(hwnd)?;
    front.fills(monitor.bounds()).then(|| FullscreenApp { id: hwnd.0 as isize, what: format!("a window of class {class}") })
}

/// What `hwnd` says about itself, with the name of its class. `None` for no window, or
/// one that went away meanwhile.
fn look_at(hwnd: HWND) -> Option<(Front, String)> {
    if hwnd.is_invalid() {
        return None;
    }
    let mut rect = RECT::default();
    let mut name = [0u16; 64];
    let mut cloaked = 0u32;
    // SAFETY: the out-parameters outlive the calls, and each buffer's size is passed with
    // it; a stale handle makes the calls fail, nothing more. A window whose cloaking
    // cannot be asked about is taken for one that is seen.
    let (style, ex_style, length, shell) = unsafe {
        GetWindowRect(hwnd, &mut rect).ok()?;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        (style, ex_style, GetClassNameW(hwnd, &mut name), GetShellWindow())
    };
    let class = String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or(0)]);
    let desktop = hwnd == shell || DESKTOP_CLASSES.contains(&class.as_str());
    let bounds = (rect.left, rect.top, rect.right, rect.bottom);
    Some((Front { bounds, style, ex_style, desktop, cloaked: cloaked != 0 }, class))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: Bounds = (0, 0, 1920, 1080);
    const POPUP: u32 = 0x8000_0000;
    const OVERLAPPED_WINDOW: u32 = 0x00CF_0000;

    fn front(bounds: Bounds, style: u32) -> Front {
        Front { bounds, style: style | WS_VISIBLE.0, ex_style: 0, desktop: false, cloaked: false }
    }

    #[test]
    fn a_borderless_window_the_size_of_the_monitor_has_it() {
        assert!(front(MONITOR, POPUP).fills(MONITOR));
    }

    #[test]
    fn the_desktop_is_not_a_program_that_has_the_monitor() {
        let desktop = Front { desktop: true, ..front(MONITOR, POPUP) };
        assert!(!desktop.fills(MONITOR));
    }

    #[test]
    fn a_maximized_window_is_not_full_screen_where_no_taskbar_keeps_room() {
        // The taskbar hides itself, or shows on another monitor only: a maximized window
        // then reaches past every edge of the monitor by the width of its frame.
        let maximized = front((-8, -8, 1928, 1088), OVERLAPPED_WINDOW | WS_MAXIMIZE.0);
        assert!(!maximized.fills(MONITOR));
    }

    #[test]
    fn a_maximized_window_without_a_frame_is_full_screen() {
        assert!(front(MONITOR, POPUP | WS_MAXIMIZE.0).fills(MONITOR));
    }

    #[test]
    fn a_window_with_its_frame_pushed_off_the_screen_is_full_screen() {
        assert!(front((-8, -31, 1928, 1088), OVERLAPPED_WINDOW).fills(MONITOR));
    }

    #[test]
    fn a_window_that_leaves_the_taskbar_in_sight_is_not_full_screen() {
        assert!(!front((0, 0, 1920, 1032), POPUP).fills(MONITOR));
    }

    #[test]
    fn a_window_on_another_monitor_leaves_this_one_free() {
        assert!(!front((1920, 0, 3840, 1080), POPUP).fills(MONITOR));
        assert!(front((1920, 0, 3840, 1080), POPUP).fills((1920, 0, 3840, 1080)));
    }

    #[test]
    fn a_window_that_is_not_shown_has_nothing() {
        let hidden = Front { style: POPUP, ..front(MONITOR, POPUP) };
        assert!(!hidden.fills(MONITOR));
        assert!(!front(MONITOR, POPUP | WS_MINIMIZE.0).fills(MONITOR));
    }

    #[test]
    fn a_window_windows_keeps_unseen_has_nothing() {
        // Such as the one Windows lays over the primary monitor for its own input panels.
        let cloaked = Front { cloaked: true, ..front(MONITOR, POPUP) };
        assert!(!cloaked.fills(MONITOR));
    }

    #[test]
    fn an_overlay_is_not_a_program_in_front() {
        // What draws over the whole screen without being worked in: a tool window, or
        // one the pointer passes through.
        for overlay in [WS_EX_TOOLWINDOW.0, WS_EX_TRANSPARENT.0] {
            let window = Front { ex_style: overlay, ..front(MONITOR, POPUP) };
            assert!(!window.fills(MONITOR));
        }
    }

    #[test]
    fn the_real_desktop_does_not_have_its_monitor() {
        // SAFETY: no arguments; the handle is only looked at.
        let shell = unsafe { GetShellWindow() };
        // Where the tests run without a desktop, there is nothing to look at.
        let Some((front, class)) = look_at(shell) else { return };
        assert!(front.desktop, "the shell's window, of class {class}, is the desktop");
        assert!(!front.fills(crate::system::monitor().bounds()));
    }
}
