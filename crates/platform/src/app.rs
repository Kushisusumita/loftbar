//! Process plumbing: start-up hardening, the message loop, timers, and the way worker
//! threads wake the loop.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::SystemServices::{PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY, PROCESS_MITIGATION_IMAGE_LOAD_POLICY};
use windows::Win32::System::Threading::{
    CreateMutexW, ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy, SetProcessMitigationPolicy,
};
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EVENT_SYSTEM_FOREGROUND, FindWindowExW,
    GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HWND_MESSAGE, KillTimer, MSG, PostMessageW, PostQuitMessage,
    RegisterClassExW, SetTimer, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_CLIPBOARDUPDATE,
    WM_HOTKEY, WM_TIMER, WNDCLASSEXW,
};
use windows::core::{PCWSTR, w};

use crate::edit::EditEvent;
use crate::error::{Error, Result};
use loftbar_core::state::{Key, Mods};
use loftbar_core::target::Target;

use crate::window::{WindowId, belongs_to_this_process};

/// Posted by worker threads. It carries no data: whatever they produced travels through
/// a channel, so nothing another process posts to this window can be mistaken for it.
const WM_WAKE: u32 = WM_APP + 1;
/// Posted by a second instance of the program: the user started it again, so they are
/// looking for it. It carries no data either, and all it can do is show the settings.
const WM_SUMMON: u32 = WM_APP + 2;
/// Posted by `loftbar --quit`, which an uninstaller runs: save and leave, as at the end
/// of a session. No data here either.
const WM_LEAVE: u32 = WM_APP + 3;
/// Posted by the shell when something changed in a watched directory. What it carries
/// is not read: the message only says "look at the disk again".
pub(crate) const WM_CHANGED: u32 = WM_APP + 4;
/// Posted by the program to itself: carry out the files that are waiting to be dragged.
/// It carries no data; with nothing waiting it does nothing.
pub(crate) const WM_DRAG: u32 = WM_APP + 5;
/// Posted by the program to itself: paste what the clipboard holds into the folder
/// that is waiting for it. It carries no data; with nothing waiting it does nothing.
pub(crate) const WM_PASTE: u32 = WM_APP + 6;
/// The one set of keys the program asks Windows for: its number among such sets.
const SHORTCUT: i32 = 1;
const MAIN_CLASS: PCWSTR = w!("Loftbar.Main");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MouseKind {
    Move,
    Leave,
    Down(MouseButton),
    Up(MouseButton),
    /// Notches turned; positive is away from the user.
    Wheel(f32),
}

/// What the system reports to the application.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The loop is running; windows may be created.
    Started,
    /// Pointer activity over a surface, in client pixels, and the keys held with it.
    Mouse {
        window: WindowId,
        kind: MouseKind,
        x: i32,
        y: i32,
        mods: Mods,
    },
    /// A key was pressed while `window` had the keyboard.
    Key {
        window: WindowId,
        key: Key,
        mods: Mods,
    },
    /// A surface gained or lost activation; `within_app` when the other window is ours.
    Activation {
        window: WindowId,
        active: bool,
        within_app: bool,
    },
    Timer(u32),
    /// A worker thread has something for the loop.
    Wake,
    /// A surface finished sliding out of view.
    SlideDone(WindowId),
    /// A surface finished fading away and can be hidden.
    ExitDone(WindowId),
    /// A window that had to shrink has let its ground draw in, and can take its size.
    Settled(WindowId),
    Edit(EditEvent),
    /// Files are being dragged over a surface: they came onto it, or onto another
    /// place of it. `on` is the place under them that takes files in, if one does.
    DragOver {
        window: WindowId,
        on: Option<Target>,
    },
    /// The files left the surface, or were let go on it.
    DragLeft {
        window: WindowId,
    },
    /// Files and folders were let go where they are put on the panel.
    Dropped(Vec<PathBuf>),
    /// What the program itself was carrying out has been let go somewhere, or brought back.
    DragEnded,
    /// The keys the program asked Windows for were pressed, in whatever program.
    Shortcut,
    /// Another program put something on the clipboard, or emptied it.
    ClipboardChanged,
    /// What was to be pasted into a folder has been: whether the clipboard held
    /// anything a folder takes in.
    Pasted(bool),
    /// Another application came to the foreground.
    WentElsewhere,
    /// Something changed in a watched directory, or so the shell says.
    DiskChanged,
    /// The user started the program again while it was running.
    Summoned,
    /// Colours, theme, display or work area changed: ask again.
    SystemChanged,
    /// The session is ending: save and leave.
    Quit,
}

/// The application's side of the loop: called with each event, one at a time.
pub type Handler = Box<dyn FnMut(Event)>;

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
    static QUEUE: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    static DRAINING: Cell<bool> = const { Cell::new(false) };
    static MAIN: Cell<isize> = const { Cell::new(0) };
    /// The loop was ended by someone who will not wait for work to be seen through.
    static AT_ONCE: Cell<bool> = const { Cell::new(false) };
}

/// Hands an event to the application. Window procedures re-enter: a handler that moves a
/// window receives that window's messages before the call returns. Events raised while
/// the handler is running wait in the queue, so the handler never runs inside itself.
pub(crate) fn dispatch(event: Event) {
    QUEUE.with_borrow_mut(|queue| {
        // A burst of pointer moves collapses to the latest position.
        let is_move = |e: &Event| matches!(e, Event::Mouse { kind: MouseKind::Move, .. });
        match queue.back_mut() {
            Some(last) if is_move(last) && is_move(&event) => *last = event,
            _ => queue.push_back(event),
        }
    });
    if DRAINING.replace(true) {
        return;
    }
    while let Some(event) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        HANDLER.with_borrow_mut(|handler| {
            if let Some(handle) = handler {
                handle(event);
            }
        });
    }
    DRAINING.set(false);
}

/// Has `handle` hear the events raised on this thread, in place of an application.
#[cfg(test)]
pub(crate) fn listen(handle: impl FnMut(Event) + 'static) {
    HANDLER.set(Some(Box::new(handle)));
}

pub(crate) fn main_window() -> HWND {
    HWND(MAIN.get() as *mut _)
}

/// Keys that, pressed together in any program, call this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// The key pressed with them, by the number Windows knows it under.
    pub key: u16,
}

/// Asks Windows for the keys that raise [`Event::Shortcut`] wherever they are pressed,
/// in place of those held before; with none, only gives those up. Fails when another
/// program has the keys, and then none are held.
pub fn set_shortcut(shortcut: Option<Shortcut>) -> Result<()> {
    let main = main_window();
    // SAFETY: the main window belongs to this thread; giving up keys that were never
    // held fails and changes nothing.
    unsafe {
        let _ = UnregisterHotKey(Some(main), SHORTCUT);
        if let Some(keys) = shortcut {
            let held = [(keys.ctrl, MOD_CONTROL), (keys.alt, MOD_ALT), (keys.shift, MOD_SHIFT), (keys.win, MOD_WIN)];
            // Held down, the keys call once, not over and over.
            let with = held.into_iter().filter(|(on, _)| *on).fold(MOD_NOREPEAT, |all, (_, key)| all | key);
            RegisterHotKey(Some(main), SHORTCUT, with, u32::from(keys.key))?;
        }
    }
    Ok(())
}

/// Starts a one-shot timer; starting it again restarts it. Fires `Event::Timer(id)`.
pub fn set_timer(id: u32, ms: u32) {
    // SAFETY: the main window belongs to this thread and outlives the loop.
    unsafe { SetTimer(Some(main_window()), id as usize, ms, None) };
}

pub fn cancel_timer(id: u32) {
    // SAFETY: as above; killing a timer that is not running is a harmless error.
    let _ = unsafe { KillTimer(Some(main_window()), id as usize) };
}

/// Ends the message loop. If Windows is still moving or copying what was dropped on
/// the program, [`run`] returns only when that is done: the windows are gone at once,
/// the process stays for as long as the work does.
pub fn quit() {
    // SAFETY: no preconditions; posts WM_QUIT to this thread.
    unsafe { PostQuitMessage(0) };
}

/// Ends the message loop and waits for nothing: for when Windows itself, or whoever
/// removes the program, says that it is time to go.
pub fn quit_at_once() {
    AT_ONCE.set(true);
    quit();
}

/// The loop of this thread has been told to end without waiting for anything.
pub(crate) fn leaving_at_once() -> bool {
    AT_ONCE.get()
}

/// Lets another thread wake the message loop.
#[derive(Clone, Copy)]
pub struct Waker(isize);

pub fn waker() -> Waker {
    Waker(MAIN.get())
}

impl Waker {
    pub fn wake(self) {
        // SAFETY: PostMessageW may be called from any thread; if the window is already
        // gone the call fails and there is nobody left to wake.
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as *mut _)), WM_WAKE, WPARAM(0), LPARAM(0)) };
    }
}

extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            let id = wparam.0 as u32;
            cancel_timer(id);
            dispatch(Event::Timer(id));
            LRESULT(0)
        }
        WM_WAKE => {
            dispatch(Event::Wake);
            LRESULT(0)
        }
        WM_SUMMON => {
            dispatch(Event::Summoned);
            LRESULT(0)
        }
        WM_LEAVE => {
            dispatch(Event::Quit);
            LRESULT(0)
        }
        WM_CHANGED => {
            dispatch(Event::DiskChanged);
            LRESULT(0)
        }
        WM_DRAG => {
            crate::drag::carry_out();
            LRESULT(0)
        }
        // Only the keys asked for with `set_shortcut` arrive here, and they carry nothing.
        WM_HOTKEY => {
            dispatch(Event::Shortcut);
            LRESULT(0)
        }
        WM_PASTE => {
            crate::clipboard::paste_waiting();
            LRESULT(0)
        }
        // Told of every change; what the program put there itself is no news to it.
        WM_CLIPBOARDUPDATE => {
            if crate::clipboard::changed_by_another() {
                dispatch(Event::ClipboardChanged);
            }
            LRESULT(0)
        }
        // SAFETY: forwarding the arguments we were called with.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Holds the single-instance mutex; dropping it lets another instance start.
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// `None` when another Loftbar already runs in this session.
pub fn single_instance() -> Option<InstanceGuard> {
    // SAFETY: a constant, NUL-terminated name and no security attributes.
    let mutex = unsafe { CreateMutexW(None, false, w!("Local\\Loftbar.Instance.7c1f0a52")) }.ok()?;
    // SAFETY: reads this thread's last error, set by the call above.
    let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    (!exists).then_some(InstanceGuard(mutex))
}

/// Called by Windows, on this thread, whenever any window becomes the foreground one.
/// Activation messages alone miss the case where a surface never became the foreground
/// window in the first place; this does not.
unsafe extern "system" fn foreground_changed(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    if !belongs_to_this_process(hwnd) {
        dispatch(Event::WentElsewhere);
    }
}

/// Tells the instance that is already running that the user started the program again.
/// Returns whether there was one to tell.
pub fn summon_running_instance() -> bool {
    // SAFETY: the class name is a constant; the window found, if any, belongs to another
    // process and is only posted to. Letting that process take the foreground is what
    // allows its settings window to come up in front of the user.
    unsafe {
        let Ok(main) = FindWindowExW(Some(HWND_MESSAGE), None, MAIN_CLASS, PCWSTR::null()) else { return false };
        let mut process = 0;
        GetWindowThreadProcessId(main, Some(&mut process));
        let _ = AllowSetForegroundWindow(process);
        PostMessageW(Some(main), WM_SUMMON, WPARAM(0), LPARAM(0)).is_ok()
    }
}

/// Asks the instance that is already running to save its settings and leave. Returns
/// whether there was one to ask.
pub fn ask_running_instance_to_quit() -> bool {
    // SAFETY: the class name is a constant; the window found, if any, is only posted to.
    unsafe {
        let Ok(main) = FindWindowExW(Some(HWND_MESSAGE), None, MAIN_CLASS, PCWSTR::null()) else { return false };
        PostMessageW(Some(main), WM_LEAVE, WPARAM(0), LPARAM(0)).is_ok()
    }
}

/// Whether the window the user is working in right now is one of this program's.
pub fn foreground_is_ours() -> bool {
    // SAFETY: no arguments; the handle is only looked at.
    belongs_to_this_process(unsafe { GetForegroundWindow() })
}

/// Narrows what can be loaded into the process before any other code runs.
fn harden() {
    // SAFETY: each call takes a flag or a correctly sized policy struct by pointer for
    // the duration of the call. Failures are ignored: they leave the default behaviour.
    unsafe {
        // DLLs named without a path resolve from System32, never from the working
        // directory or the application folder.
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);

        // No AppInit DLLs, legacy hook DLLs or other injected extension points.
        let mut extensions = PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY::default();
        extensions.Anonymous.Flags = 1;
        let _ = SetProcessMitigationPolicy(ProcessExtensionPointDisablePolicy, (&raw const extensions).cast(), size_of_val(&extensions));

        // No images from remote shares; system images win over same-named local ones.
        let mut images = PROCESS_MITIGATION_IMAGE_LOAD_POLICY::default();
        images.Anonymous.Flags = 0b101;
        let _ = SetProcessMitigationPolicy(ProcessImageLoadPolicy, (&raw const images).cast(), size_of_val(&images));
    }
}

/// Runs the application: `setup` builds the event handler once the loop's thread is
/// ready, then events flow until [`quit`].
pub fn run(setup: impl FnOnce() -> Result<Handler>) -> Result<()> {
    harden();
    // SAFETY: called once on the thread that will pump messages. OLE (and with it COM,
    // single-threaded) is initialised for drag and drop; the dispatcher queue the
    // compositor needs is created for this thread and kept alive until it ends.
    let _queue = unsafe {
        OleInitialize(None)?;
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };

    // SAFETY: registers a class whose procedure lives for the whole process, then
    // creates a message-only window of that class.
    let main = unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(main_proc),
            hInstance: instance.into(),
            lpszClassName: MAIN_CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(Error::new("the main window class could not be registered"));
        }
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            MAIN_CLASS,
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        )?
    };
    MAIN.set(main.0 as isize);
    crate::clipboard::watch(main);

    install(setup()?);
    dispatch(Event::Started);
    // SAFETY: the callback is a function of this module that lives for the whole
    // process; out-of-context hooks call it on this thread, through its message loop.
    let watch = unsafe {
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(foreground_changed), 0, 0, WINEVENT_OUTOFCONTEXT)
    };

    let mut msg = MSG::default();
    // SAFETY: a standard message loop on the thread that owns the windows.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    // SAFETY: removing the hook installed above; a null handle is refused harmlessly.
    let _ = unsafe { UnhookWinEvent(watch) };
    uninstall();
    // The application and its windows are gone, and with this one the last thing another
    // start of the program could take for a running panel.
    MAIN.set(0);
    // SAFETY: a window of this thread, made above and not used again.
    let _ = unsafe { DestroyWindow(main) };
    // What the shell was handed is seen through before COM goes too, unless whoever
    // ended the loop cannot wait.
    if !leaving_at_once() {
        crate::handed::see_through();
    }
    Ok(())
}

fn install(handler: Handler) {
    HANDLER.set(Some(handler));
}

/// Drops the application, and with it every window and COM object, on this thread.
///
/// The handler is taken out of its slot first and dropped afterwards: destroying its
/// windows sends them messages, and those must find the slot empty, not borrowed.
fn uninstall() {
    let handler = HANDLER.take();
    drop(handler);
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::window::WindowId;

    /// Stands in for the application's windows: destroying a window sends it messages,
    /// so dropping this raises an event.
    struct RaisesEventWhenDropped;

    impl Drop for RaisesEventWhenDropped {
        fn drop(&mut self) {
            dispatch(Event::Wake);
        }
    }

    fn recorder() -> (Rc<RefCell<Vec<Event>>>, Handler) {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        (seen, Box::new(move |event| sink.borrow_mut().push(event)))
    }

    fn moved(x: i32) -> Event {
        Event::Mouse { window: WindowId(0), kind: MouseKind::Move, x, y: 0, mods: Mods::default() }
    }

    #[test]
    fn events_reach_the_handler_in_order() {
        let (seen, handler) = recorder();
        install(handler);
        dispatch(Event::Started);
        dispatch(Event::Timer(7));
        assert_eq!(*seen.borrow(), [Event::Started, Event::Timer(7)]);
    }

    #[test]
    fn an_event_raised_by_the_handler_waits_until_the_handler_returns() {
        let order = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&order);
        install(Box::new(move |event| match event {
            Event::Started => {
                log.borrow_mut().push("started: in");
                // A handler that moves a window gets that window's messages right here.
                dispatch(Event::Wake);
                log.borrow_mut().push("started: out");
            }
            _ => log.borrow_mut().push("wake"),
        }));
        dispatch(Event::Started);
        assert_eq!(*order.borrow(), ["started: in", "started: out", "wake"]);
    }

    #[test]
    fn a_burst_of_pointer_moves_raised_while_busy_collapses_to_the_last() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        install(Box::new(move |event| {
            if event == Event::Started {
                (1..=3).for_each(|x| dispatch(moved(x)));
                dispatch(Event::Wake);
                dispatch(moved(4));
            }
            sink.borrow_mut().push(event);
        }));
        dispatch(Event::Started);
        assert_eq!(*seen.borrow(), [Event::Started, moved(3), Event::Wake, moved(4)]);
    }

    #[test]
    fn events_raised_while_the_application_is_torn_down_are_dropped_quietly() {
        let windows = RaisesEventWhenDropped;
        install(Box::new(move |_| {
            let _owned_by_the_application = &windows;
        }));
        uninstall();
        dispatch(Event::Wake);
    }

    #[test]
    fn events_before_the_application_exists_are_dropped_quietly() {
        dispatch(Event::Wake);
        let (seen, handler) = recorder();
        install(handler);
        dispatch(Event::Started);
        assert_eq!(*seen.borrow(), [Event::Started]);
    }
}
