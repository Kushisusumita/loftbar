//! Hints from the Windows shell that something changed in the directories we care
//! about: a folder renamed, removed or made, something new inside one.
//!
//! A hint carries nothing out of here but "look at the disk again". What the shell puts
//! in the message is not read at all: taking it apart means handing words that any
//! program can post to a system call that trusts them. What really happened is found out
//! by looking, and a directory that was renamed or moved is found by its identity on the
//! drive (see `identity`).

use std::path::PathBuf;

use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ILCreateFromPathW, ILFree, SHCNE_CREATE, SHCNE_DELETE, SHCNE_DRIVEADD, SHCNE_DRIVEREMOVED, SHCNE_MEDIAINSERTED, SHCNE_MEDIAREMOVED,
    SHCNE_MKDIR, SHCNE_RENAMEFOLDER, SHCNE_RENAMEITEM, SHCNE_RMDIR, SHCNE_UPDATEDIR, SHCNE_UPDATEITEM, SHCNRF_InterruptLevel,
    SHCNRF_NewDelivery, SHCNRF_ShellLevel, SHChangeNotifyDeregister, SHChangeNotifyEntry, SHChangeNotifyRegister,
};
use windows::core::PCWSTR;

use crate::app::{WM_CHANGED, main_window};
use crate::shell::wide;

/// The most directories watched at once: more than a full panel needs.
const MAX_WATCHED: usize = 160;

/// A standing request to be told about changes in a set of directories. The telling
/// stops when this is dropped.
pub struct FolderWatch(u32);

impl FolderWatch {
    /// Watches the directories themselves, not what lies deeper in them. `None` when the
    /// shell would not register the request, or there is nothing to watch.
    pub fn start(dirs: &[PathBuf]) -> Option<Self> {
        let events = SHCNE_RENAMEFOLDER
            | SHCNE_RMDIR
            | SHCNE_MKDIR
            | SHCNE_UPDATEDIR
            | SHCNE_CREATE
            | SHCNE_DELETE
            | SHCNE_RENAMEITEM
            | SHCNE_UPDATEITEM
            | SHCNE_DRIVEADD
            | SHCNE_DRIVEREMOVED
            | SHCNE_MEDIAINSERTED
            | SHCNE_MEDIAREMOVED;
        let names: Vec<Vec<u16>> = dirs.iter().take(MAX_WATCHED).filter(|dir| dir.is_absolute()).filter_map(|dir| wide(dir).ok()).collect();
        // SAFETY: each name is NUL-terminated and outlives the call that parses it. The
        // item lists the shell allocates are handed to the registration, which copies
        // them, and are then freed exactly once. The window is ours and outlives the
        // registration, which `Drop` withdraws.
        unsafe {
            let lists: Vec<*mut ITEMIDLIST> =
                names.iter().map(|name| ILCreateFromPathW(PCWSTR(name.as_ptr()))).filter(|list| !list.is_null()).collect();
            let entries: Vec<SHChangeNotifyEntry> =
                lists.iter().map(|list| SHChangeNotifyEntry { pidl: *list, fRecursive: false.into() }).collect();
            let id = match entries.is_empty() {
                true => 0,
                false => SHChangeNotifyRegister(
                    main_window(),
                    SHCNRF_ShellLevel | SHCNRF_InterruptLevel | SHCNRF_NewDelivery,
                    events.0 as i32,
                    WM_CHANGED,
                    entries.len() as i32,
                    entries.as_ptr(),
                ),
            };
            for list in lists {
                ILFree(Some(list));
            }
            (id != 0).then_some(Self(id))
        }
    }
}

impl Drop for FolderWatch {
    fn drop(&mut self) {
        // SAFETY: withdraws the registration this value stands for, once.
        let _ = unsafe { SHChangeNotifyDeregister(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_nothing_to_watch_in_no_directories_or_ones_not_named_in_full() {
        assert!(FolderWatch::start(&[]).is_none());
        assert!(FolderWatch::start(&["relative\\path".into()]).is_none());
    }
}
