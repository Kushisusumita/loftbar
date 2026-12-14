//! Whether a game, a film or a slide show has a monitor to itself, and whether the
//! desktop is what the user has in front.
//!
//! Windows answers a question close to the first (`SHQueryUserNotificationState`), but its
//! "busy" is not ours to rely on: a user's panel stayed hidden while nothing but the
//! desktop was in front, and "busy" never says which monitor is taken. So only the two
//! things Windows alone can know are asked of it, an exclusive-mode game and the user's
//! presentation settings, and the windows that lie on a monitor are looked at here, from
//! the one on top down. A game goes on having its monitor while the user works on another.

use windows::Win32::Foundation::{HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::Shell::{QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetShellWindow, GetWindowLongPtrW, GetWindowRect,
    IsWindowVisible, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_MAXIMIZE, WS_MINIMIZE,
    WS_THICKFRAME, WS_VISIBLE,
};
use windows::core::BOOL;

use crate::system::Monitor;
use crate::window::belongs_to_this_process;

/// Left, top, right, bottom in screen pixels.
type Bounds = (i32, i32, i32, i32);

/// The classes of the windows the desktop is made of: the icons and the wallpaper.
const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];
/// The taskbar, on the primary monitor and on the others.
const TASKBAR_CLASSES: [&str; 2] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"];
/// A window lying over this much of a monitor is what the user sees there: whatever is
/// under it does not have the monitor.
const HIDES: f32 = 0.8;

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
    /// It is the window the user is working in.
    foreground: bool,
}

impl Front {
    fn has(self, bit: u32) -> bool {
        self.style & bit != 0
    }

    fn shown(self) -> bool {
        self.has(WS_VISIBLE.0) && !self.has(WS_MINIMIZE.0) && !self.cloaked
    }

    /// Drawn over the screen, but not something the user is in: a tool window, one the
    /// pointer passes through, or one that never takes the keyboard.
    fn overlay(self) -> bool {
        self.ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0
    }

    /// How much of `monitor` the window lies over: from nothing, 0, to all of it, 1.
    fn share(self, monitor: Bounds) -> f32 {
        let (window, side) = (self.bounds, |from: i32, to: i32| (to - from).max(0) as f32);
        let over = side(window.0.max(monitor.0), window.2.min(monitor.2)) * side(window.1.max(monitor.1), window.3.min(monitor.3));
        over / (side(monitor.0, monitor.2) * side(monitor.1, monitor.3)).max(1.0)
    }

    /// Whether this window has `monitor` to itself.
    fn fills(self, monitor: Bounds) -> bool {
        let window = self.bounds;
        let covers = window.0 <= monitor.0 && window.1 <= monitor.1 && window.2 >= monitor.2 && window.3 >= monitor.3;
        // A maximized window that kept its frame is an ordinary one. It covers a monitor
        // only where no taskbar keeps room for itself.
        let framed = self.style & WS_CAPTION.0 == WS_CAPTION.0 || self.has(WS_THICKFRAME.0);
        let maximized = self.has(WS_MAXIMIZE.0) && framed;
        self.shown() && covers && !self.desktop && !maximized && !self.overlay()
    }
}

/// Which of the windows on screen has `monitor` to itself. They are given from the one on
/// top down, and the first that settles it does: a window that fills the monitor has it,
/// an ordinary one that hides most of it means nothing under it has, and under the
/// desktop there is nothing at all.
fn taker(stack: &[Front], monitor: Bounds) -> Option<usize> {
    for (index, window) in stack.iter().enumerate() {
        if !window.shown() {
            continue;
        }
        if window.desktop {
            return None;
        }
        if window.overlay() {
            continue;
        }
        if window.fills(monitor) {
            // A layered window may be one that is drawn through, with the user's work in
            // sight under it. It is believed only while it is the one being worked in.
            if window.foreground || window.ex_style & WS_EX_LAYERED.0 == 0 {
                return Some(index);
            }
        } else if window.share(monitor) >= HIDES {
            return None;
        }
    }
    None
}

/// The program that has each of `monitors` to itself, if one does: not the moment to
/// slide a panel over it.
pub fn fullscreen_apps_on(monitors: &[Monitor]) -> Vec<Option<FullscreenApp>> {
    // SAFETY: no arguments.
    let said = unsafe { SHQueryUserNotificationState() }.ok();
    if said == Some(QUNS_RUNNING_D3D_FULL_SCREEN) || said == Some(QUNS_PRESENTATION_MODE) {
        let what = if said == Some(QUNS_PRESENTATION_MODE) { "presentation settings" } else { "a game in exclusive mode" };
        return vec![Some(FullscreenApp { id: 0, what: what.to_owned() }); monitors.len()];
    }
    let windows = stack();
    let fronts: Vec<Front> = windows.iter().map(|(_, front, _)| *front).collect();
    let app = |index: usize| {
        let (hwnd, _, class) = &windows[index];
        FullscreenApp { id: hwnd.0 as isize, what: format!("a window of class {class}") }
    };
    monitors.iter().map(|monitor| taker(&fronts, monitor.bounds()).map(app)).collect()
}

/// Whether the desktop, with its taskbar, is what the user has in front: no program's
/// window is being worked in.
pub fn desktop_in_front() -> bool {
    // SAFETY: no arguments; the handle is only looked at.
    let foreground = unsafe { GetForegroundWindow() };
    look_at(foreground, foreground).is_none_or(|(front, class)| front.desktop || TASKBAR_CLASSES.contains(&class.as_str()))
}

/// The windows on screen that are not ours, from the one on top down.
fn stack() -> Vec<(HWND, Front, String)> {
    unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the address of the vector passed to EnumWindows below, which
        // outlives the enumeration and is touched by nothing else meanwhile.
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(hwnd) };
        TRUE
    }
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only runs during the call, with the vector's address; the
    // handles are only looked at afterwards.
    let foreground = unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut handles as isize));
        GetForegroundWindow()
    };
    // SAFETY: a stale handle only makes the call answer no.
    let seen = |hwnd: &HWND| unsafe { IsWindowVisible(*hwnd) }.as_bool() && !belongs_to_this_process(*hwnd);
    handles.into_iter().filter(seen).filter_map(|hwnd| look_at(hwnd, foreground).map(|(front, class)| (hwnd, front, class))).collect()
}

/// What `hwnd` says about itself, with the name of its class. `None` for no window, or
/// one that went away meanwhile.
fn look_at(hwnd: HWND, foreground: HWND) -> Option<(Front, String)> {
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
    Some((Front { bounds, style, ex_style, desktop, cloaked: cloaked != 0, foreground: hwnd == foreground }, class))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: Bounds = (0, 0, 1920, 1080);
    const POPUP: u32 = 0x8000_0000;
    const OVERLAPPED_WINDOW: u32 = 0x00CF_0000;

    fn front(bounds: Bounds, style: u32) -> Front {
        Front { bounds, style: style | WS_VISIBLE.0, ex_style: 0, desktop: false, cloaked: false, foreground: false }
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
        // What draws over the whole screen without being worked in: a tool window, one
        // the pointer passes through, or one that never takes the keyboard.
        for overlay in [WS_EX_TOOLWINDOW.0, WS_EX_TRANSPARENT.0, WS_EX_NOACTIVATE.0] {
            let window = Front { ex_style: overlay, ..front(MONITOR, POPUP) };
            assert!(!window.fills(MONITOR));
        }
    }

    #[test]
    fn the_real_desktop_does_not_have_its_monitor() {
        // SAFETY: no arguments; the handle is only looked at.
        let shell = unsafe { GetShellWindow() };
        // Where the tests run without a desktop, there is nothing to look at.
        let Some((front, class)) = look_at(shell, HWND::default()) else { return };
        assert!(front.desktop, "the shell's window, of class {class}, is the desktop");
        assert!(!front.fills(crate::system::monitor().bounds()));
    }

    const SECOND: Bounds = (1920, 0, 3840, 1080);

    /// The desktop as Windows makes it: one tool window under all the monitors.
    fn desktop() -> Front {
        Front { desktop: true, ex_style: WS_EX_TOOLWINDOW.0, ..front((0, 0, 3840, 1080), POPUP) }
    }

    fn game() -> Front {
        front(MONITOR, POPUP)
    }

    #[test]
    fn a_game_keeps_its_monitor_while_the_user_works_on_another() {
        let browser = Front { foreground: true, ..front((1912, -8, 3848, 1040), OVERLAPPED_WINDOW | WS_MAXIMIZE.0) };
        let stack = [browser, game(), desktop()];
        assert_eq!(taker(&stack, MONITOR), Some(1), "nobody works in the game, and it still has its monitor");
        assert_eq!(taker(&stack, SECOND), None, "the monitor the user works on is free");
    }

    #[test]
    fn a_window_that_hides_most_of_the_monitor_means_the_game_under_it_has_not_got_it() {
        let maximized = front((-8, -8, 1928, 1040), OVERLAPPED_WINDOW | WS_MAXIMIZE.0);
        assert_eq!(taker(&[maximized, game(), desktop()], MONITOR), None);
    }

    #[test]
    fn a_small_window_over_the_game_changes_nothing() {
        let chat = front((1400, 600, 1900, 1000), OVERLAPPED_WINDOW);
        assert_eq!(taker(&[chat, game(), desktop()], MONITOR), Some(1));
    }

    #[test]
    fn with_nothing_but_the_desktop_no_monitor_is_taken() {
        // What Windows keeps unseen over the primary monitor does not count, wherever it
        // lies among the windows.
        let unseen = Front { cloaked: true, ..game() };
        let overlay = Front { ex_style: WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0, ..game() };
        for stack in [vec![desktop()], vec![unseen, desktop()], vec![overlay, unseen, desktop()], vec![]] {
            assert_eq!(taker(&stack, MONITOR), None);
        }
        assert_eq!(taker(&[desktop(), game()], MONITOR), None, "under the desktop there is nothing");
    }

    #[test]
    fn a_layered_window_over_the_whole_monitor_counts_only_while_it_is_worked_in() {
        let glassy = Front { ex_style: WS_EX_LAYERED.0, ..game() };
        assert_eq!(taker(&[glassy, desktop()], MONITOR), None, "it may be drawn through");
        assert_eq!(taker(&[Front { foreground: true, ..glassy }, desktop()], MONITOR), Some(0));
        assert_eq!(taker(&[glassy, game(), desktop()], MONITOR), Some(1), "and it hides nothing for certain");
    }

    #[test]
    fn how_much_of_a_monitor_a_window_lies_over() {
        assert_eq!(front(MONITOR, POPUP).share(MONITOR), 1.0);
        assert_eq!(front(MONITOR, POPUP).share(SECOND), 0.0);
        assert!((front((960, 0, 2880, 1080), POPUP).share(MONITOR) - 0.5).abs() < 1e-6);
        assert!(front((0, 0, 1920, 1032), POPUP).share(MONITOR) >= HIDES, "a maximized window above the taskbar");
    }
}
