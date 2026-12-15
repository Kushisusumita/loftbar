//! Windows, behind a safe API.
//!
//! This crate is the only place in Loftbar that contains `unsafe`. The modules that talk
//! to Win32 and COM keep each unsafe block small and say why it is sound; the modules
//! that only use the Windows Runtime (`render`, `surface`, `system`) forbid unsafe code
//! outright. Nothing here decides what the panel does: it draws the scenes it is given
//! and reports what the user and the system did.

mod app;
mod appbar;
mod clipboard;
mod crypto;
mod drag;
mod drop;
mod edit;
mod error;
mod fullscreen;
mod gfx;
mod handed;
mod identity;
mod journal;
mod net;
mod package;
mod render;
mod shell;
mod surface;
mod system;
mod watch;
mod window;

pub use app::{
    Event, InstanceGuard, MouseButton, MouseKind, Shortcut, Waker, ask_running_instance_to_quit, cancel_timer, foreground_is_ours, quit,
    quit_at_once, run, set_shortcut, set_timer, single_instance, summon_running_instance, waker,
};
pub use appbar::AppBar;
pub use clipboard::{copy_files, paste_into, set_clipboard_text};
pub use crypto::{PublicKey, Signature, sha256, verify};
pub use drag::drag_out;
pub use drop::DropZone;
pub use edit::{EDIT_WINDOW, EditEvent, EditField, set_edit_font};
pub use error::{Error, Result};
pub use fullscreen::{FullscreenApp, desktop_in_front, fullscreen_apps_on};
pub use gfx::{Gfx, IconBitmap, IconKey, IconRequest};
pub use handed::shell_at_work;
pub use identity::{dir_by_id, dir_id, file_id};
pub use journal::{Journal, Lost};
pub use net::https_get;
pub use package::packaged;
pub use shell::{
    ComApartment, KnownFolder, autostart, com_apartment, file_icon, file_picture, known_folders, local_shift, note_installed_version, open,
    open_file, open_picture, open_url, pick_folder, properties, recycle, reveal, save_file, set_autostart, set_taskbar_auto_hide,
    system_folders, taskbar_auto_hide, type_name,
};
pub use surface::{Interaction, Slide, Surface, SurfaceKind};
pub use system::{Monitor, SystemWatch, cursor, monitor, monitors, system_look, user_language};
pub use watch::FolderWatch;
pub use window::{EdgeSensor, WindowId};
