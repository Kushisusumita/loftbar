//! The text field used for renaming: a native EDIT control in a small borderless window
//! laid over the place a scene left for it. Native, so that caret, selection, clipboard
//! and input methods behave exactly as they do everywhere else in Windows.

use std::cell::{Cell, RefCell};

use loftbar_core::color::Rgba;
use loftbar_core::scene::{EditSlot, Weight};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUNDSMALL, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BeginPaint, BitBlt, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, ETO_CLIPPED, EndPaint, ExtTextOutW, FillRect, GetTextExtentPoint32W, HBRUSH, HDC, HFONT,
    InvalidateRect, MapWindowPoints, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    TRANSPARENT, UpdateWindow, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Controls::{EM_GETSEL, EM_POSFROMCHAR, EM_REPLACESEL, EM_SETLIMITTEXT, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EN_CHANGE, EN_KILLFOCUS, ES_AUTOHSCROLL, ES_CENTER, GW_CHILD, GWL_EXSTYLE, GWL_STYLE,
    GetCaretBlinkTime, GetCaretPos, GetClientRect, GetParent, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, HWND_TOP, KillTimer, RegisterClassExW, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SendMessageW, SetForegroundWindow,
    SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WA_INACTIVE, WINDOW_STYLE,
    WM_ACTIVATE, WM_CHAR, WM_CLEAR, WM_COMMAND, WM_CTLCOLOREDIT, WM_CUT, WM_ERASEBKGND, WM_GETFONT, WM_IME_COMPOSITION,
    WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_PASTE,
    WM_SETFOCUS, WM_SETFONT, WM_SETTEXT, WM_TIMER, WM_UNDO, WNDCLASSEXW, WS_CHILD, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::app::{Event, dispatch};
use crate::error::{Error, Result};
use crate::surface::Surface;
use crate::window::WindowId;

/// Longest name NTFS stores; the field refuses to hold more.
const MAX_CHARS: usize = 255;

/// The window id activation changes of the text field are reported under.
pub const EDIT_WINDOW: WindowId = WindowId(u8::MAX - 1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditEvent {
    Changed(String),
    Commit,
    Cancel,
    Blur,
}

thread_local! {
    /// Colours the control asks for while painting, and the brush behind the text.
    static FG: Cell<u32> = const { Cell::new(0) };
    static BG: Cell<u32> = const { Cell::new(0) };
    static BRUSH: Cell<isize> = const { Cell::new(0) };
    /// The line along the bottom of the field that says "this is being typed into": its
    /// colour, its brush and its thickness in pixels.
    static LINE: Cell<u32> = const { Cell::new(0) };
    static LINE_BRUSH: Cell<isize> = const { Cell::new(0) };
    static LINE_PX: Cell<i32> = const { Cell::new(2) };
    /// What is selected: the ground under it and its letters.
    /// The family the field writes in, NUL-terminated; empty for the font of Windows.
    /// The number goes up whenever it changes, so that the font is made again.
    static FACE: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
    static FACE_TURN: Cell<u32> = const { Cell::new(0) };
    /// What the size of the field's text is multiplied by.
    static FACE_SCALE: Cell<f32> = const { Cell::new(1.0) };
    static SELECT: Cell<u32> = const { Cell::new(0) };
    static ON_SELECT: Cell<u32> = const { Cell::new(0) };
    /// What the field says while it is empty, and the colour it says it in.
    static HINT: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
    static HINT_INK: Cell<u32> = const { Cell::new(0) };
    /// The field has no ground of its own: only its letters, what is selected and the
    /// caret are drawn, and the window under it shows through everywhere else.
    static BARE: Cell<bool> = const { Cell::new(false) };
    /// The caret of such a field is drawn here, and this is whether it shows just now.
    static CARET_ON: Cell<bool> = const { Cell::new(true) };
}

/// The timer by which the caret of a field without a ground of its own blinks.
const BLINK: usize = 1;

/// A colour a step from `from` towards `to`.
fn towards(from: Rgba, to: Rgba, by: f32) -> Rgba {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * by).round() as u8;
    Rgba::rgb(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b))
}

fn colorref(c: Rgba) -> u32 {
    u32::from(c.r) | u32::from(c.g) << 8 | u32::from(c.b) << 16
}

/// The text field writes in `family` from now on, or in the font of Windows, at `scale`
/// times the size asked for.
pub fn set_edit_font(family: Option<&str>, scale: f32) {
    if FACE_SCALE.replace(scale) != scale {
        FACE_TURN.set(FACE_TURN.get().wrapping_add(1));
    }
    let face: Vec<u16> =
        family.map(|name| name.encode_utf16().filter(|unit| *unit != 0).chain(std::iter::once(0)).collect()).unwrap_or_default();
    // GDI keeps no more of a family's name than this.
    let face = if face.len() > 32 { Vec::new() } else { face };
    if FACE.with_borrow(|now| *now != face) {
        FACE.set(face);
        FACE_TURN.set(FACE_TURN.get().wrapping_add(1));
    }
}

pub struct EditField {
    host: HWND,
    edit: HWND,
    font: HFONT,
    font_key: (u32, Weight, u32),
    visible: bool,
}

fn text_of(edit: HWND) -> String {
    // SAFETY: the buffer is as long as the control says its text is, plus the NUL.
    unsafe {
        let mut buffer = vec![0u16; GetWindowTextLengthW(edit).max(0) as usize + 1];
        let written = GetWindowTextW(edit, &mut buffer).max(0) as usize;
        String::from_utf16_lossy(&buffer[..written.min(buffer.len())])
    }
}

extern "system" fn host_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CTLCOLOREDIT => {
            let dc = HDC(wparam.0 as *mut _);
            // SAFETY: the device context is the one the control is painting with.
            unsafe {
                SetTextColor(dc, COLORREF(FG.get()));
                SetBkColor(dc, COLORREF(BG.get()));
            }
            LRESULT(BRUSH.get())
        }
        // The caret of a field drawn here blinks by this timer.
        WM_TIMER if wparam.0 == BLINK && BARE.get() => {
            CARET_ON.set(!CARET_ON.get());
            // SAFETY: a look at this thread's own windows; a null child is not drawn.
            let edit = unsafe { GetWindow(hwnd, GW_CHILD) };
            if let Ok(edit) = edit {
                compose(hwnd, edit);
            }
            LRESULT(0)
        }
        // A field without a ground of its own has nothing to erase.
        WM_ERASEBKGND if BARE.get() => LRESULT(1),
        WM_ERASEBKGND => {
            let mut area = RECT::default();
            // SAFETY: `area` outlives the calls; the brush is alive while the field is.
            unsafe {
                let _ = GetClientRect(hwnd, &mut area);
                FillRect(HDC(wparam.0 as *mut _), &area, HBRUSH(BRUSH.get() as *mut _));
                let line = RECT { top: area.bottom - LINE_PX.get(), ..area };
                FillRect(HDC(wparam.0 as *mut _), &line, HBRUSH(LINE_BRUSH.get() as *mut _));
            }
            LRESULT(1)
        }
        WM_COMMAND => {
            let edit = HWND(lparam.0 as *mut _);
            match (wparam.0 >> 16) as u32 {
                EN_CHANGE => dispatch(Event::Edit(EditEvent::Changed(text_of(edit)))),
                EN_KILLFOCUS => dispatch(Event::Edit(EditEvent::Blur)),
                _ => {}
            }
            LRESULT(0)
        }
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            let other = HWND(lparam.0 as *mut _);
            let mut process = 0;
            // SAFETY: `process` outlives the call; a null or stale handle yields zero.
            let within_app = unsafe { GetWindowThreadProcessId(other, Some(&mut process)) != 0 && process == GetCurrentProcessId() };
            dispatch(Event::Activation { window: EDIT_WINDOW, active: false, within_app });
            LRESULT(0)
        }
        // SAFETY: forwarding the arguments we were called with.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Where the character at `index` begins, in the control's own pixels; `None` past the
/// last one.
fn place_of(edit: HWND, index: usize) -> Option<(i32, i32)> {
    // SAFETY: a message to our own control; it answers with two signed 16-bit numbers.
    let packed = unsafe { SendMessageW(edit, EM_POSFROMCHAR, Some(WPARAM(index)), None) }.0;
    (packed != -1).then(|| (i32::from(packed as u16 as i16), i32::from((packed >> 16) as u16 as i16)))
}

/// Paints the field: its text in the colours of the window it lies on, and what is
/// selected on the accent. The control would paint the selection in the colours of
/// Windows, whatever the window looks like; everything else about it, typing and the
/// keyboard's own ways of composing a letter included, is left to it.
fn paint(edit: HWND) {
    let mut text = vec![0u16; MAX_CHARS + 1];
    let mut frame = PAINTSTRUCT::default();
    let mut area = RECT::default();
    let (mut from, mut to) = (0u32, 0u32);
    // SAFETY: the window is ours and alive for the call. Every GDI object made here is
    // selected out and deleted here; the buffers outlive the calls that fill them; what
    // is drawn is clipped to the bitmap, which is the size of the client area.
    unsafe {
        let screen = BeginPaint(edit, &mut frame);
        let _ = GetClientRect(edit, &mut area);
        let length = (GetWindowTextW(edit, &mut text).max(0) as usize).min(MAX_CHARS);
        let text = &text[..length];
        SendMessageW(edit, EM_GETSEL, Some(WPARAM((&raw mut from) as usize)), Some(LPARAM((&raw mut to) as isize)));
        let (from, to) = ((from as usize).min(length), (to as usize).min(length));

        // Drawn aside and put on screen in one piece, so that nothing flickers.
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, area.right.max(1), area.bottom.max(1));
        let old_bitmap = SelectObject(dc, bitmap.into());
        let font = HFONT(SendMessageW(edit, WM_GETFONT, None, None).0 as *mut _);
        let old_font = SelectObject(dc, font.into());
        FillRect(dc, &area, HBRUSH(BRUSH.get() as *mut _));
        SetBkMode(dc, TRANSPARENT);

        if let Some((x, y)) = place_of(edit, 0).filter(|_| length > 0) {
            SetTextColor(dc, COLORREF(FG.get()));
            let _ = ExtTextOutW(dc, x, y, ETO_CLIPPED, Some(&area), PCWSTR(text.as_ptr()), length as u32, None);
            if from < to && GetFocus() == edit {
                let mut extent = SIZE::default();
                // The end of the selection is where the next character begins, or, past
                // the last one, where the text ends.
                let width_to = |end: usize, extent: &mut SIZE| {
                    let _ = GetTextExtentPoint32W(dc, &text[..end], extent);
                    x + extent.cx
                };
                let left = place_of(edit, from).map_or_else(|| width_to(from, &mut extent), |at| at.0);
                let right = place_of(edit, to).map_or_else(|| width_to(to, &mut extent), |at| at.0);
                let _ = GetTextExtentPoint32W(dc, text, &mut extent);
                let chosen = RECT { left: left.max(0), top: y, right: right.min(area.right), bottom: (y + extent.cy).min(area.bottom) };
                let ground = CreateSolidBrush(COLORREF(SELECT.get()));
                FillRect(dc, &chosen, ground);
                let _ = DeleteObject(ground.into());
                SetTextColor(dc, COLORREF(ON_SELECT.get()));
                let _ = ExtTextOutW(dc, x, y, ETO_CLIPPED, Some(&chosen), PCWSTR(text.as_ptr()), length as u32, None);
            }
        } else if length == 0 {
            // Nothing typed yet: the field says what it is for, where the text will begin.
            HINT.with_borrow(|hint| {
                if !hint.is_empty() {
                    SetTextColor(dc, COLORREF(HINT_INK.get()));
                    let _ = ExtTextOutW(dc, 1, 0, ETO_CLIPPED, Some(&area), PCWSTR(hint.as_ptr()), hint.len() as u32, None);
                }
            });
        }
        let _ = BitBlt(screen, 0, 0, area.right, area.bottom, Some(dc), 0, 0, SRCCOPY);
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        let _ = EndPaint(edit, &frame);
    }
}

/// The red, green and blue of a colour as GDI keeps it, each from 0 to 255.
fn channels(colour: u32) -> [u32; 3] {
    [colour & 0xFF, (colour >> 8) & 0xFF, (colour >> 16) & 0xFF]
}

/// Draws a field that has no ground of its own and puts it on screen: its letters, what
/// is selected and the caret, each as opaque as it is, and nothing anywhere else, so
/// that what the scene drew for the field shows under them. The control goes on doing
/// everything but the drawing: typing, the selection, the clipboard, input methods.
///
/// GDI writes letters without saying how much of a pixel each covers. They are
/// therefore written in white on black, where the brightness of a pixel is how much of
/// it a letter covers, and that is turned into the colour of the letters over nothing.
fn compose(host: HWND, edit: HWND) {
    let mut text = vec![0u16; MAX_CHARS + 1];
    let (mut whole, mut inner) = (RECT::default(), RECT::default());
    let (mut from, mut to) = (0u32, 0u32);
    // SAFETY: both windows are ours and alive for the call. Every GDI object made here
    // is selected out and deleted here. The pixels are written only within the bitmap,
    // whose size is that of the host, and only while the bitmap lives.
    unsafe {
        let _ = GetClientRect(host, &mut whole);
        let _ = GetClientRect(edit, &mut inner);
        let (width, height) = (whole.right.max(1), whole.bottom.max(1));
        // Where the control lies in the host: its letters are drawn from there.
        let mut corner = [POINT::default()];
        MapWindowPoints(Some(edit), Some(host), &mut corner);
        let (ox, oy) = (corner[0].x, corner[0].y);
        let clip = RECT { left: ox, top: oy, right: (ox + inner.right).min(width), bottom: (oy + inner.bottom).min(height) };

        let length = (GetWindowTextW(edit, &mut text).max(0) as usize).min(MAX_CHARS);
        let text = &text[..length];
        SendMessageW(edit, EM_GETSEL, Some(WPARAM((&raw mut from) as usize)), Some(LPARAM((&raw mut to) as isize)));
        let (from, to) = ((from as usize).min(length), (to as usize).min(length));
        let focused = GetFocus() == edit;

        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Rows from the top down.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return;
        };
        if bits.is_null() {
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            return;
        }
        let old_bitmap = SelectObject(dc, bitmap.into());
        let font = HFONT(SendMessageW(edit, WM_GETFONT, None, None).0 as *mut _);
        let old_font = SelectObject(dc, font.into());
        // A new bitmap is black all over: nothing is covered yet.
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));

        // The letters, or with none typed what the field is for; and where what is
        // selected lies among them.
        let mut chosen = RECT::default();
        let hinted = length == 0;
        if let Some((x, y)) = place_of(edit, 0).filter(|_| !hinted) {
            let _ = ExtTextOutW(dc, ox + x, oy + y, ETO_CLIPPED, Some(&clip), PCWSTR(text.as_ptr()), length as u32, None);
            if from < to && focused {
                let mut extent = SIZE::default();
                let width_to = |end: usize, extent: &mut SIZE| {
                    let _ = GetTextExtentPoint32W(dc, &text[..end], extent);
                    x + extent.cx
                };
                let left = place_of(edit, from).map_or_else(|| width_to(from, &mut extent), |at| at.0);
                let right = place_of(edit, to).map_or_else(|| width_to(to, &mut extent), |at| at.0);
                let _ = GetTextExtentPoint32W(dc, text, &mut extent);
                chosen = RECT {
                    left: (ox + left).max(clip.left),
                    top: (oy + y).max(clip.top),
                    right: (ox + right).min(clip.right),
                    bottom: (oy + y + extent.cy).min(clip.bottom),
                };
            }
        } else if hinted {
            HINT.with_borrow(|hint| {
                // Clear of the caret, which stands where the first letter will.
                let _ = ExtTextOutW(dc, ox + 4, oy, ETO_CLIPPED, Some(&clip), PCWSTR(hint.as_ptr()), hint.len() as u32, None);
            });
        }
        // The caret, where the control keeps it, for as long as it shows.
        let mut caret = RECT::default();
        let mut at = POINT::default();
        if focused && CARET_ON.get() && from == to && GetCaretPos(&mut at).is_ok() {
            let thick = (height / 16).max(1);
            caret = RECT { left: ox + at.x, top: clip.top, right: ox + at.x + thick, bottom: clip.bottom };
        }

        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), width as usize * height as usize);
        let within = |area: &RECT, x: i32, y: i32| x >= area.left && x < area.right && y >= area.top && y < area.bottom;
        let (ink, hint_ink) = (channels(FG.get()), channels(HINT_INK.get()));
        let (select, on_select) = (channels(SELECT.get()), channels(ON_SELECT.get()));
        for (index, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = ((index % width as usize) as i32, (index / width as usize) as i32);
            // How much of the pixel a letter covers: its three parts taken together, so
            // that letters stand no heavier than they are written everywhere else.
            let covered = ((*pixel & 0xFF) + ((*pixel >> 8) & 0xFF) + ((*pixel >> 16) & 0xFF)) / 3;
            // What lies under the letters here, and how opaque that is. Nothing lies
            // under most of them; a trace of it is kept, so that the pointer finds the
            // field wherever it is.
            let (ground, opaque, letters) = if within(&caret, x, y) {
                (ink, 255, ink)
            } else if within(&chosen, x, y) {
                (select, 255, on_select)
            } else {
                ([0, 0, 0], 1, if hinted { hint_ink } else { ink })
            };
            let alpha = covered + opaque * (255 - covered) / 255;
            // Colours multiplied by how opaque they are, as a window of this kind wants them.
            let mix = |part: usize| (letters[part] * covered + ground[part] * opaque * (255 - covered) / 255) / 255;
            *pixel = (alpha << 24) | (mix(0) << 16) | (mix(1) << 8) | mix(2);
        }

        let (size, origin) = (SIZE { cx: width, cy: height }, POINT::default());
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(host, None, None, Some(&size), Some(dc), Some(&origin), COLORREF(0), Some(&blend), ULW_ALPHA);
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
    }
}

/// Draws a field without a ground of its own afresh, its caret showing: called when
/// something about it has changed.
fn compose_anew(edit: HWND) {
    CARET_ON.set(true);
    // SAFETY: windows of this thread; the timer is the host's own and is started again
    // so that the caret shows for a whole beat after every change.
    unsafe {
        let Ok(host) = GetParent(edit) else { return };
        let beat = GetCaretBlinkTime();
        if beat > 0 && beat != u32::MAX {
            SetTimer(Some(host), BLINK, beat, None);
        }
        compose(host, edit);
    }
}

/// Whether a message can change the text, the selection or the part of the text in
/// view. The control answers such a message by drawing the change itself, at once and
/// in the colours of Windows.
fn changes_the_look(msg: u32, wparam: WPARAM) -> bool {
    const HELD: usize = 0x0001;
    matches!(
        msg,
        WM_CHAR
            | WM_KEYDOWN
            | WM_LBUTTONDOWN
            | WM_LBUTTONDBLCLK
            | WM_LBUTTONUP
            | WM_SETTEXT
            | WM_PASTE
            | WM_CUT
            | WM_CLEAR
            | WM_UNDO
            | EM_SETSEL
            | EM_REPLACESEL
            | WM_IME_COMPOSITION
            | WM_IME_ENDCOMPOSITION
            | WM_SETFOCUS
            | WM_KILLFOCUS
    ) || (msg == WM_MOUSEMOVE && wparam.0 & HELD != 0)
}

/// Enter and Escape end the edit instead of beeping; the field is painted by `paint`.
extern "system" fn edit_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    let key = wparam.0 as u16;
    match msg {
        WM_KEYDOWN if key == VK_RETURN.0 => {
            dispatch(Event::Edit(EditEvent::Commit));
            LRESULT(0)
        }
        WM_KEYDOWN if key == VK_ESCAPE.0 => {
            dispatch(Event::Edit(EditEvent::Cancel));
            LRESULT(0)
        }
        WM_CHAR if key == VK_RETURN.0 || key == VK_ESCAPE.0 => LRESULT(0),
        // A field without a ground of its own is drawn whole by `compose`, on its host.
        WM_PAINT if BARE.get() => {
            // SAFETY: our own window; the whole of it is said to be drawn.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            LRESULT(0)
        }
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        // There is nothing to erase: `paint` covers the whole field.
        WM_ERASEBKGND => LRESULT(1),
        _ if BARE.get() && changes_the_look(msg, wparam) => {
            // SAFETY: forwarding what we were called with.
            let answer = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            compose_anew(hwnd);
            answer
        }
        // The control does what it does, drawing the change in its own colours; the field
        // is painted afresh over that before the message is answered, so that what it
        // drew never reaches the screen. The control stays in charge of the caret.
        _ if changes_the_look(msg, wparam) => unsafe {
            // SAFETY: forwarding what we were called with; then two calls on our own window.
            let answer = DefSubclassProc(hwnd, msg, wparam, lparam);
            let _ = InvalidateRect(Some(hwnd), None, false);
            let _ = UpdateWindow(hwnd);
            answer
        },
        // SAFETY: forwarding the arguments we were called with to the next handler.
        _ => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

impl EditField {
    pub fn new() -> Result<Self> {
        // SAFETY: registers a class whose procedure lives for the whole process and
        // creates two windows of system or own classes on this thread.
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(host_proc),
                hInstance: instance.into(),
                lpszClassName: w!("Loftbar.Edit"),
                ..Default::default()
            };
            if RegisterClassExW(&class) == 0 {
                return Err(Error::new("the text field window class could not be registered"));
            }
            let host = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("Loftbar.Edit"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            let edit = CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                1,
                1,
                Some(host),
                None,
                Some(instance.into()),
                None,
            )?;
            SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(MAX_CHARS)), None);
            // Rounded like the controls around it; the frame's colour is set when shown.
            let round = DWMWCP_ROUNDSMALL;
            let _ = DwmSetWindowAttribute(host, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);
            let _ = SetWindowSubclass(edit, Some(edit_proc), 1, 0);
            Ok(Self { host, edit, font: HFONT::default(), font_key: (0, Weight::Regular, 0), visible: false })
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Lays the field over `slot` of the scene shown by `owner`. The text is set only
    /// when the field appears: while it is up, what it holds belongs to the user.
    pub fn show(&mut self, owner: &Surface, slot: &EditSlot) {
        let monitor = owner.monitor();
        let at = owner.rect();
        let (x, y) = monitor.to_px(at.x + slot.rect.x, at.y + slot.rect.y);
        let (right, bottom) = monitor.to_px(at.x + slot.rect.right(), at.y + slot.rect.bottom());
        let (w, h) = (right - x, bottom - y);
        let font_px = (slot.style.size * FACE_SCALE.get() * monitor.scale).round() as i32;
        let line = font_px + (font_px / 3).max(4);

        // SAFETY: both windows belong to this thread; GDI objects are created, selected
        // and deleted here and nowhere else.
        unsafe {
            let key = (font_px as u32, slot.style.weight, FACE_TURN.get());
            if self.font_key != key {
                let face = FACE.with_borrow(Vec::clone);
                let weight = match slot.style.weight {
                    Weight::Regular => 400,
                    Weight::Medium => 500,
                    Weight::Semibold => 600,
                };
                let font = CreateFontW(
                    -font_px,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    0,
                    if face.is_empty() { w!("Segoe UI Variable Text") } else { PCWSTR(face.as_ptr()) },
                );
                SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
                let _ = DeleteObject(self.font.into());
                (self.font, self.font_key) = (font, key);
            }

            let (fg, bg) = (colorref(slot.fg), colorref(slot.bg));
            if BG.get() != bg || BRUSH.get() == 0 {
                let _ = DeleteObject(HBRUSH(BRUSH.get() as *mut _).into());
                BRUSH.set(CreateSolidBrush(COLORREF(bg)).0 as isize);
            }
            FG.set(fg);
            BG.set(bg);
            let accent = colorref(slot.border);
            if LINE.get() != accent || LINE_BRUSH.get() == 0 {
                let _ = DeleteObject(HBRUSH(LINE_BRUSH.get() as *mut _).into());
                LINE_BRUSH.set(CreateSolidBrush(COLORREF(accent)).0 as isize);
            }
            LINE.set(accent);
            SELECT.set(colorref(slot.select));
            ON_SELECT.set(colorref(slot.on_select));
            // A field that stands inside something drawn for it has no line of its own.
            LINE_PX.set(if slot.bare { 0 } else { (2.0 * monitor.scale).round().max(1.0) as i32 });

            let style = GetWindowLongPtrW(self.edit, GWL_STYLE);
            let centred = if slot.centered { style | ES_CENTER as isize } else { style & !(ES_CENTER as isize) };
            SetWindowLongPtrW(self.edit, GWL_STYLE, centred);

            // A quiet edge all round and a lit line along the bottom, as Windows draws its
            // own text fields. A field that stands inside something drawn for it has
            // neither, nor corners, nor a ground: its window is one whose every pixel
            // says how opaque it is, and only what `compose` draws on it is seen.
            let was_bare = BARE.replace(slot.bare);
            let layered = GetWindowLongPtrW(self.host, GWL_EXSTYLE);
            let (frame, round) = if slot.bare {
                SetWindowLongPtrW(self.host, GWL_EXSTYLE, layered | WS_EX_LAYERED.0 as isize);
                (DWMWA_COLOR_NONE, DWMWCP_DONOTROUND)
            } else {
                SetWindowLongPtrW(self.host, GWL_EXSTYLE, layered & !(WS_EX_LAYERED.0 as isize));
                let _ = KillTimer(Some(self.host), BLINK);
                (colorref(towards(slot.bg, slot.fg, 0.16)), DWMWCP_ROUNDSMALL)
            };
            let _ = DwmSetWindowAttribute(self.host, DWMWA_BORDER_COLOR, (&raw const frame).cast(), 4);
            let _ = DwmSetWindowAttribute(self.host, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);
            // What the field is for, said in it while it is empty, between its letters
            // and its ground in colour.
            HINT.set(slot.hint.encode_utf16().collect());
            HINT_INK.set(colorref(towards(slot.bg, slot.fg, 0.5)));
            // Text keeps clear of the rounded corners; a field centred on a tile is narrow
            // and can spare less.
            let pad = ((if slot.centered { 4.0 } else { 8.0 }) * monitor.scale).round() as i32;
            let _ = SetWindowPos(self.host, Some(HWND_TOP), x, y, w.max(1), h.max(1), SWP_NOACTIVATE);
            let _ = SetWindowPos(self.edit, None, pad, ((h - line) / 2).max(0), (w - 2 * pad).max(1), line.min(h.max(1)), SWP_NOACTIVATE);
            let _ = InvalidateRect(Some(self.host), None, true);
            // Shown before as the other kind of field, it is drawn afresh as this one.
            if was_bare != slot.bare && self.visible {
                let _ = ShowWindow(self.host, SW_HIDE);
                let _ = ShowWindow(self.host, SW_SHOW);
            }

            if !self.visible {
                self.visible = true;
                let text: Vec<u16> = slot.text.encode_utf16().chain(std::iter::once(0)).collect();
                let _ = SetWindowTextW(self.edit, PCWSTR(text.as_ptr()));
                let _ = ShowWindow(self.host, SW_SHOW);
                let _ = SetForegroundWindow(self.host);
                let _ = SetFocus(Some(self.edit));
                SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            }
            if slot.bare {
                compose_anew(self.edit);
            }
        }
    }

    /// Puts the field away and hands the keyboard back to `owner` if it takes focus.
    pub fn hide(&mut self, owner: Option<&Surface>) {
        if !std::mem::replace(&mut self.visible, false) {
            return;
        }
        // SAFETY: windows of this thread.
        unsafe {
            let _ = KillTimer(Some(self.host), BLINK);
            let _ = ShowWindow(self.host, SW_HIDE);
            if let Some(owner) = owner.filter(|o| o.is_visible() && o.takes_focus()) {
                let _ = SetForegroundWindow(owner.hwnd());
            }
        }
    }
}

impl Drop for EditField {
    fn drop(&mut self) {
        // SAFETY: the windows and GDI objects were created by this field and are
        // released exactly once; destroying the host destroys its child.
        unsafe {
            let _ = DestroyWindow(self.host);
            let _ = DeleteObject(self.font.into());
            let _ = DeleteObject(HBRUSH(BRUSH.replace(0) as *mut _).into());
            let _ = DeleteObject(HBRUSH(LINE_BRUSH.replace(0) as *mut _).into());
        }
    }
}
