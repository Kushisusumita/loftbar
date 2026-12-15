//! Top-level windows: borderless, composition-only, never in the taskbar or Alt+Tab.

use std::cell::RefCell;
use std::sync::OnceLock;

use loftbar_core::config::Position;
use windows::UI::Composition::Compositor;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, TRUE, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_APPS, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN,
    VK_END, VK_ESCAPE, VK_F2, VK_F3, VK_F5, VK_F10, VK_HOME, VK_LEFT, VK_MENU, VK_NEXT, VK_OEM_COMMA, VK_PRIOR, VK_RETURN, VK_RIGHT,
    VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GWLP_USERDATA, GetClientRect, GetCursorPos, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowThreadProcessId, HCURSOR, HTCLIENT, HTTRANSPARENT, HWND_TOP, HWND_TOPMOST, IDC_ARROW, IDC_HAND,
    IDC_SIZEALL, KillTimer, LoadCursorW, MA_NOACTIVATE, PostMessageW, RegisterClassExW, RegisterWindowMessageW, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WA_INACTIVE, WM_ACTIVATE, WM_CHAR, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DWMCOLORIZATIONCOLORCHANGED,
    WM_ENDSESSION, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEHWHEEL,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_SYSKEYDOWN,
    WM_THEMECHANGED, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Interface, w};

use loftbar_core::state::{Key, Mods};

use crate::app::{Event, MouseButton, MouseKind, dispatch};
use crate::error::{Error, Result};
use crate::system::Monitor;

/// The modifier keys held down at the moment the message being handled was sent.
fn held() -> Mods {
    // SAFETY: reads the keyboard state of this thread; no pointers involved.
    let down = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
    Mods { ctrl: down(VK_CONTROL.0), shift: down(VK_SHIFT.0), alt: down(VK_MENU.0) }
}

/// The key of the interface that a virtual-key code stands for. Letters count only
/// with Ctrl, where they are shortcuts and mean the key, whatever the keyboard layout;
/// typed text arrives as characters instead. With Alt only the keys that go up a level
/// or ask for properties are ours: the rest belongs to Windows.
fn named_key(code: u16, mods: Mods) -> Option<Key> {
    let key = match code {
        c if c == VK_ESCAPE.0 => Key::Escape,
        c if c == VK_RETURN.0 => Key::Enter,
        c if c == VK_BACK.0 => Key::Back,
        c if c == VK_DELETE.0 => Key::Delete,
        c if c == VK_TAB.0 => Key::Tab,
        c if c == VK_UP.0 => Key::Up,
        c if c == VK_DOWN.0 => Key::Down,
        c if c == VK_LEFT.0 => Key::Left,
        c if c == VK_RIGHT.0 => Key::Right,
        c if c == VK_HOME.0 => Key::Home,
        c if c == VK_END.0 => Key::End,
        c if c == VK_PRIOR.0 => Key::PageUp,
        c if c == VK_NEXT.0 => Key::PageDown,
        c if c == VK_F2.0 => Key::F2,
        c if c == VK_F3.0 => Key::F3,
        c if c == VK_F5.0 => Key::F5,
        c if c == VK_APPS.0 || (c == VK_F10.0 && mods.shift) => Key::Menu,
        c if c == VK_OEM_COMMA.0 && mods.ctrl => Key::Char(','),
        c @ 0x41..=0x5A if mods.ctrl => Key::Char(char::from(c as u8).to_ascii_lowercase()),
        _ => return None,
    };
    let with_alt = matches!(key, Key::Left | Key::Up | Key::Enter);
    (!mods.alt || with_alt).then_some(key)
}

/// Sent by the shell to every top-level window when Explorer (re)creates the taskbar.
fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: a constant, NUL-terminated message name.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

/// `WM_MOUSELEAVE`, which the bindings file under the Controls feature.
const WM_MOUSELEAVE: u32 = 0x02A3;
const SLIDE_TIMER: usize = 1;
const EXIT_TIMER: usize = 2;
const SETTLE_TIMER: usize = 3;

/// The shape of the pointer over a window: it tells what a click would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cursor {
    Arrow,
    /// Over something that answers a click.
    Hand,
    /// While something is being carried.
    Move,
}

thread_local! {
    /// The pointer shape each window wants, by window id.
    static CURSORS: RefCell<[Cursor; 256]> = const { RefCell::new([Cursor::Arrow; 256]) };
}

fn system_cursor(kind: Cursor) -> HCURSOR {
    let name = match kind {
        Cursor::Arrow => IDC_ARROW,
        Cursor::Hand => IDC_HAND,
        Cursor::Move => IDC_SIZEALL,
    };
    // SAFETY: loading a cursor the system owns; nothing to release.
    unsafe { LoadCursorW(None, name) }.unwrap_or_default()
}

/// Which of the application's surfaces a window is. Small and dense: it is stored in the
/// window itself and travels back with every message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub u8);

/// The surface that reports system-wide changes. Broadcasts reach every top-level
/// window; one reporter is enough.
const REPORTER: WindowId = WindowId(0);

pub(crate) struct Window {
    hwnd: HWND,
}

fn register_class() -> Result<()> {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    let registered = *REGISTERED.get_or_init(|| {
        // SAFETY: the class refers to a procedure and a module that live for the whole
        // process; the struct is fully initialised.
        unsafe {
            let Ok(instance) = GetModuleHandleW(None) else { return false };
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(surface_proc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: w!("Loftbar.Surface"),
                ..Default::default()
            };
            RegisterClassExW(&class) != 0
        }
    });
    if registered { Ok(()) } else { Err(Error::new("the surface window class could not be registered")) }
}

impl Window {
    /// `takes_focus` windows become the foreground window when shown, so that a click
    /// anywhere else deactivates them; the others never take focus from the user's work.
    /// An `untouched` window is only looked at: the pointer passes through it to the
    /// window under it, which goes on hearing from the pointer as if nothing lay there.
    pub fn new(id: WindowId, takes_focus: bool, untouched: bool) -> Result<Self> {
        register_class()?;
        let passive = if takes_focus { Default::default() } else { WS_EX_NOACTIVATE };
        // The style doubles as the mark the window procedure reads; see WM_NCHITTEST.
        let passive = if untouched { passive | WS_EX_TRANSPARENT } else { passive };
        // SAFETY: the class is registered; all handles passed are valid or null.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None)?;
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | passive,
                w!("Loftbar.Surface"),
                w!("Loftbar"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )?
        };
        let window = Self { hwnd };
        // SAFETY: `hwnd` was just created on this thread; the attribute values are
        // BOOLs of the size passed.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, isize::from(id.0) + 1);
            let on = TRUE;
            // Lets the compositor sample what is behind the window, for the glass.
            DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const on).cast(), 4)?;
            // The surfaces animate themselves; the system's own fade would fight them.
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const on).cast(), 4);
        }
        Ok(window)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// The composition target everything in this window is drawn through.
    pub fn target(&self, compositor: &Compositor) -> Result<DesktopWindowTarget> {
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        // SAFETY: the window is alive and owned by the calling thread.
        Ok(unsafe { interop.CreateDesktopWindowTarget(self.hwnd, false)? })
    }

    /// Moves and sizes the window, in screen pixels.
    pub fn place(&self, x: i32, y: i32, w: i32, h: i32) {
        // SAFETY: a window owned by this thread.
        let _ = unsafe { SetWindowPos(self.hwnd, None, x, y, w.max(1), h.max(1), SWP_NOZORDER | SWP_NOACTIVATE) };
    }

    pub fn show(&self, activate: bool) {
        // SAFETY: a window owned by this thread.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            // The window shown last lies over the ones shown before it, whether or not
            // Windows lets it take the keyboard: a menu must never open under the window
            // it belongs to.
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if activate {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    /// Whether this is the window the user is working in.
    pub fn is_foreground(&self) -> bool {
        // SAFETY: no arguments; the handle is only compared.
        unsafe { GetForegroundWindow() == self.hwnd }
    }

    /// Makes this the window the user is working in, where it stands.
    pub fn take_foreground(&self) {
        // SAFETY: a window owned by this thread.
        let _ = unsafe { SetForegroundWindow(self.hwnd) };
    }

    pub fn hide(&self) {
        // SAFETY: a window owned by this thread.
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }

    /// Keeps mouse messages coming while a button is held, even outside the window.
    pub fn capture(&self) {
        // SAFETY: a window owned by this thread.
        unsafe { SetCapture(self.hwnd) };
    }

    pub fn release(&self) {
        // SAFETY: releasing when nothing is captured is a harmless error.
        let _ = unsafe { ReleaseCapture() };
    }

    /// If the pointer is resting on the window, has it say so again. A window that
    /// appears under a still pointer hears nothing until the pointer moves; this is that
    /// first word. Returns whether the pointer is on the window.
    pub fn poke_pointer(&self) -> bool {
        let (mut at, mut client) = (POINT::default(), RECT::default());
        // SAFETY: a window owned by this thread; the out-parameters outlive the calls.
        unsafe {
            let known = GetCursorPos(&mut at).is_ok()
                && ScreenToClient(self.hwnd, &mut at).as_bool()
                && GetClientRect(self.hwnd, &mut client).is_ok();
            let inside = known && (0..client.right).contains(&at.x) && (0..client.bottom).contains(&at.y);
            if inside {
                let packed = (at.y as u32 & 0xFFFF) << 16 | (at.x as u32 & 0xFFFF);
                let _ = PostMessageW(Some(self.hwnd), WM_MOUSEMOVE, WPARAM(0), LPARAM(packed as isize));
            }
            inside
        }
    }

    /// Sets the shape the pointer has over the window; `now` when the pointer is on it.
    pub fn set_cursor(&self, kind: Cursor, now: bool) {
        if let Some(id) = window_id(self.hwnd) {
            CURSORS.with_borrow_mut(|cursors| cursors[usize::from(id.0)] = kind);
        }
        if now {
            // SAFETY: a cursor handle the system owns.
            unsafe { SetCursor(Some(system_cursor(kind))) };
        }
    }

    /// Reports `Event::ExitDone` for this window after `ms`.
    pub fn notify_exit_done(&self, ms: u32) {
        // SAFETY: a window owned by this thread.
        unsafe { SetTimer(Some(self.hwnd), EXIT_TIMER, ms, None) };
    }

    /// Reports `Event::Settled` for this window after `ms`.
    pub fn notify_settled(&self, ms: u32) {
        // SAFETY: a window owned by this thread.
        unsafe { SetTimer(Some(self.hwnd), SETTLE_TIMER, ms, None) };
    }

    /// Reports `Event::SlideDone` for this window after `ms`.
    pub fn notify_slide_done(&self, ms: u32) {
        // SAFETY: a window owned by this thread.
        unsafe { SetTimer(Some(self.hwnd), SLIDE_TIMER, ms, None) };
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the window was created by this thread and is destroyed once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// An invisible strip along the edge of a monitor the panel is not on. The pointer
/// coming to rest on it is how the panel is called over to that monitor.
pub struct EdgeSensor {
    window: Window,
}

impl EdgeSensor {
    /// Pointer activity on the sensor is reported as `Event::Mouse` for `id`.
    pub fn new(id: WindowId) -> Result<Self> {
        Ok(Self { window: Window::new(id, false, false)? })
    }

    /// Lies down along `edge` of `monitor`, one pixel thick.
    pub fn watch(&self, monitor: Monitor, edge: Position) {
        let (right, bottom) = monitor.to_px(monitor.size.w, monitor.size.h);
        let (w, h) = (right - monitor.x, bottom - monitor.y);
        match edge {
            Position::Top => self.window.place(monitor.x, monitor.y, w, 1),
            Position::Left => self.window.place(monitor.x, monitor.y, 1, h),
            Position::Right => self.window.place(right - 1, monitor.y, 1, h),
        }
        self.window.show(false);
    }

    pub fn rest(&self) {
        self.window.hide();
    }
}

fn window_id(hwnd: HWND) -> Option<WindowId> {
    // SAFETY: reading a value this module stored on a window of its own class.
    let stored = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    u8::try_from(stored - 1).ok().map(WindowId)
}

/// Signed client coordinates packed into an `LPARAM`.
fn point(lparam: LPARAM) -> (i32, i32) {
    let packed = lparam.0 as u32;
    (i32::from(packed as u16 as i16), i32::from((packed >> 16) as u16 as i16))
}

/// In the `WPARAM` of a mouse message: Shift and Ctrl are held.
const MK_SHIFT: usize = 0x0004;
const MK_CONTROL: usize = 0x0008;

fn mouse(id: WindowId, kind: MouseKind, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let (x, y) = point(lparam);
    // Ctrl and Shift as the message itself says them; it has no word for Alt.
    let mods = Mods { ctrl: wparam.0 & MK_CONTROL != 0, shift: wparam.0 & MK_SHIFT != 0, alt: held().alt };
    dispatch(Event::Mouse { window: id, kind, x, y, mods });
    LRESULT(0)
}

pub(crate) fn belongs_to_this_process(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    let mut process = 0;
    // SAFETY: `process` outlives the call; a stale handle only yields zero.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) != 0 && process == GetCurrentProcessId() }
}

extern "system" fn surface_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: forwarding the arguments we were called with.
    let default = || unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    let Some(id) = window_id(hwnd) else { return default() };
    match msg {
        WM_MOUSEMOVE => {
            let mut track =
                TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            // SAFETY: `track` is initialised and outlives the call.
            let _ = unsafe { TrackMouseEvent(&mut track) };
            mouse(id, MouseKind::Move, wparam, lparam)
        }
        WM_MOUSELEAVE => mouse(id, MouseKind::Leave, WPARAM(0), LPARAM(0)),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => mouse(id, MouseKind::Down(MouseButton::Left), wparam, lparam),
        WM_LBUTTONUP => mouse(id, MouseKind::Up(MouseButton::Left), wparam, lparam),
        WM_RBUTTONDOWN => mouse(id, MouseKind::Down(MouseButton::Right), wparam, lparam),
        WM_RBUTTONUP => mouse(id, MouseKind::Up(MouseButton::Right), wparam, lparam),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let notches = f32::from((wparam.0 >> 16) as u16 as i16) / 120.0;
            // Wheel messages carry screen coordinates; the surface does not need them.
            // The keys held with the turn come with it, as they do with a click.
            let mods = Mods { ctrl: wparam.0 & MK_CONTROL != 0, shift: wparam.0 & MK_SHIFT != 0, alt: held().alt };
            dispatch(Event::Mouse { window: id, kind: MouseKind::Wheel(notches), x: 0, y: 0, mods });
            LRESULT(0)
        }
        // A key the interface knows is its own. Any other goes on to Windows, which
        // turns Alt+F4 into a request to close, and plain typing into characters.
        WM_KEYDOWN | WM_SYSKEYDOWN => match named_key(wparam.0 as u16, held()) {
            Some(key) => {
                dispatch(Event::Key { window: id, key, mods: held() });
                LRESULT(0)
            }
            // SAFETY: forwarding the arguments we were called with.
            None => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        },
        // What was typed, in whatever layout: for going to an entry by its first letter.
        // The space bar is passed on too: it looks at an entry without opening it.
        WM_CHAR => {
            let typed = char::from_u32(wparam.0 as u32).filter(|c| *c == ' ' || (!c.is_control() && !c.is_whitespace()));
            if let Some(typed) = typed.filter(|_| !held().ctrl && !held().alt) {
                dispatch(Event::Key { window: id, key: Key::Char(typed), mods: held() });
            }
            LRESULT(0)
        }
        WM_SETCURSOR if (lparam.0 as u32 & 0xFFFF) == HTCLIENT => {
            let kind = CURSORS.with_borrow(|cursors| cursors[usize::from(id.0)]);
            // SAFETY: a cursor handle the system owns.
            unsafe { SetCursor(Some(system_cursor(kind))) };
            LRESULT(1)
        }
        WM_CLOSE => {
            // Alt+F4 on a surface means "put this away", never "destroy the window".
            dispatch(Event::Key { window: id, key: Key::Escape, mods: Mods::default() });
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active = (wparam.0 & 0xFFFF) as u32 != WA_INACTIVE;
            let within_app = belongs_to_this_process(HWND(lparam.0 as *mut _));
            dispatch(Event::Activation { window: id, active, within_app });
            LRESULT(0)
        }
        WM_NCHITTEST => {
            // SAFETY: reading the style of our own window.
            let untouched = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT.0 != 0;
            if untouched { LRESULT(HTTRANSPARENT as isize) } else { default() }
        }
        WM_MOUSEACTIVATE => {
            // SAFETY: reading the style of our own window.
            let passive = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_NOACTIVATE.0 != 0;
            if passive { LRESULT(MA_NOACTIVATE as isize) } else { default() }
        }
        WM_TIMER if wparam.0 == SLIDE_TIMER => {
            // SAFETY: stopping a timer on our own window.
            let _ = unsafe { KillTimer(Some(hwnd), SLIDE_TIMER) };
            dispatch(Event::SlideDone(id));
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == SETTLE_TIMER => {
            // SAFETY: stopping a timer on our own window.
            let _ = unsafe { KillTimer(Some(hwnd), SETTLE_TIMER) };
            dispatch(Event::Settled(id));
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == EXIT_TIMER => {
            // SAFETY: stopping a timer on our own window.
            let _ = unsafe { KillTimer(Some(hwnd), EXIT_TIMER) };
            dispatch(Event::ExitDone(id));
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_ENDSESSION if wparam.0 != 0 && id == REPORTER => {
            dispatch(Event::Quit);
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_DWMCOLORIZATIONCOLORCHANGED | WM_THEMECHANGED if id == REPORTER => {
            dispatch(Event::SystemChanged);
            default()
        }
        other if other == taskbar_created() && id == REPORTER => {
            dispatch(Event::SystemChanged);
            LRESULT(0)
        }
        _ => default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
    const CTRL: Mods = Mods { ctrl: true, shift: false, alt: false };
    const SHIFT: Mods = Mods { ctrl: false, shift: true, alt: false };
    const ALT: Mods = Mods { ctrl: false, shift: false, alt: true };

    #[test]
    fn keys_with_names_are_the_interfaces_own() {
        assert_eq!(named_key(VK_RETURN.0, NONE), Some(Key::Enter));
        assert_eq!(named_key(VK_PRIOR.0, NONE), Some(Key::PageUp));
        assert_eq!(named_key(VK_F2.0, SHIFT), Some(Key::F2));
        assert_eq!(named_key(VK_APPS.0, NONE), Some(Key::Menu));
        assert_eq!((named_key(VK_F10.0, SHIFT), named_key(VK_F10.0, NONE)), (Some(Key::Menu), None));
    }

    #[test]
    fn letters_are_shortcuts_only_with_ctrl_and_mean_the_key_not_the_layout() {
        assert_eq!(named_key(0x46, CTRL), Some(Key::Char('f')));
        assert_eq!(named_key(0x46, NONE), None, "typed text arrives as characters");
        assert_eq!((named_key(VK_OEM_COMMA.0, CTRL), named_key(VK_OEM_COMMA.0, NONE)), (Some(Key::Char(',')), None));
    }

    #[test]
    fn with_alt_only_going_up_and_properties_are_ours_and_the_rest_is_windows() {
        assert_eq!(named_key(VK_LEFT.0, ALT), Some(Key::Left));
        assert_eq!(named_key(VK_RETURN.0, ALT), Some(Key::Enter));
        assert_eq!(named_key(VK_TAB.0, ALT), None, "Alt+Tab is not for us");
        assert_eq!(named_key(0x73, ALT), None, "nor is Alt+F4");
    }
}
