//! What Windows looks like right now, the language it speaks, and the monitors there are.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use loftbar_core::color::Rgba;
use loftbar_core::geom::Size;
use loftbar_core::theme::SystemLook;
use windows::Foundation::TypedEventHandler;
use windows::System::UserProfile::GlobalizationPreferences;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Foundation::{LPARAM, POINT, RECT, TRUE};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows::core::BOOL;
use windows_registry::CURRENT_USER;

use crate::app::Waker;
use crate::error::Result;

const PERSONALIZE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";

fn personalize(value: &str) -> Option<u32> {
    CURRENT_USER.open(PERSONALIZE).ok()?.get_u32(value).ok()
}

/// Reads the appearance the taskbar itself follows: the accent palette, the Windows
/// (not app) colour mode, accent on the taskbar, and the transparency switch.
pub fn system_look() -> SystemLook {
    let fallback = SystemLook::default();
    let settings = UISettings::new().ok();
    let color =
        |kind: UIColorType, or: Rgba| settings.as_ref().and_then(|s| s.GetColorValue(kind).ok()).map_or(or, |c| Rgba::rgb(c.R, c.G, c.B));
    SystemLook {
        accent: color(UIColorType::Accent, fallback.accent),
        accent_light: color(UIColorType::AccentLight2, fallback.accent_light),
        accent_dark: color(UIColorType::AccentDark2, fallback.accent_dark),
        dark: personalize("SystemUsesLightTheme").is_none_or(|light| light == 0),
        colored_taskbar: personalize("ColorPrevalence") == Some(1),
        transparency: personalize("EnableTransparency").is_none_or(|on| on != 0),
    }
}

/// Wakes the loop whenever Windows changes its colours. Dropping it stops the watch.
pub struct SystemWatch {
    settings: UISettings,
    token: i64,
    changed: Arc<AtomicBool>,
}

impl SystemWatch {
    pub fn new(waker: Waker) -> Result<Self> {
        let settings = UISettings::new()?;
        let changed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&changed);
        // The handler runs on a system thread; all it does is raise a flag and poke the loop.
        let token = settings.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
            flag.store(true, Ordering::Release);
            waker.wake();
            Ok(())
        }))?;
        Ok(Self { settings, token, changed })
    }

    /// Whether the colours changed since this was last asked.
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }
}

impl Drop for SystemWatch {
    fn drop(&mut self) {
        let _ = self.settings.RemoveColorValuesChanged(self.token);
    }
}

/// The first language of the user's Windows, as a name such as `ru-RU`.
pub fn user_language() -> String {
    let first = GlobalizationPreferences::Languages().and_then(|languages| languages.GetAt(0));
    first.map(|name| name.to_string_lossy()).unwrap_or_default()
}

/// Where the pointer is, in screen pixels.
pub fn cursor() -> (i32, i32) {
    let mut at = POINT::default();
    // SAFETY: the out-parameter outlives the call; on failure it stays at the origin.
    let _ = unsafe { GetCursorPos(&mut at) };
    (at.x, at.y)
}

/// One monitor of the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    /// What Windows knows the monitor by, for as long as it stays connected.
    pub id: isize,
    /// Top-left corner, in screen pixels.
    pub x: i32,
    pub y: i32,
    /// Pixels per DIP.
    pub scale: f32,
    /// Size in DIPs.
    pub size: Size,
    /// Height the taskbar (or another docked bar) keeps at the bottom, in DIPs.
    pub bottom_reserved: f32,
}

impl Monitor {
    /// Screen pixels for a point given in DIPs from the monitor's top-left.
    pub(crate) fn to_px(self, x: f32, y: f32) -> (i32, i32) {
        (self.x + (x * self.scale).round() as i32, self.y + (y * self.scale).round() as i32)
    }
}

impl Monitor {
    /// The monitor's rectangle in screen pixels: left, top, right, bottom.
    pub fn bounds(self) -> (i32, i32, i32, i32) {
        let (right, bottom) = self.to_px(self.size.w, self.size.h);
        (self.x, self.y, right, bottom)
    }
}

/// The primary monitor.
pub fn monitor() -> Monitor {
    // SAFETY: no pointers; the origin always belongs to the primary monitor.
    describe(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
}

/// Every monitor of the desktop, the primary one first.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the pointer to the vector passed to EnumDisplayMonitors
        // below, which outlives the enumeration and is touched by nothing else.
        unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(monitor) };
        TRUE
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only runs during the call, with the vector's address.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut handles as isize)) };
    let primary = monitor();
    let others = handles.into_iter().map(describe).filter(|m| m.id != primary.id);
    std::iter::once(primary).chain(others).collect()
}

fn describe(handle: HMONITOR) -> Monitor {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    // SAFETY: the out-parameters are initialised and outlive the calls; a failed call
    // leaves them at their defaults.
    unsafe {
        let _ = GetMonitorInfoW(handle, &mut info);
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
    }
    let scale = dpi_x.max(48) as f32 / 96.0;
    let (full, work) = (info.rcMonitor, info.rcWork);
    let dip = |px: i32| px as f32 / scale;
    Monitor {
        id: handle.0 as isize,
        x: full.left,
        y: full.top,
        scale,
        size: Size::new(dip(full.right - full.left).max(320.0), dip(full.bottom - full.top).max(240.0)),
        bottom_reserved: dip(full.bottom - work.bottom).max(0.0),
    }
}
