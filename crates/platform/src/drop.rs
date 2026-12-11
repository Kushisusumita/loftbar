//! Lets a surface receive files and folders dragged from File Explorer or the desktop.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium,
    RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::{Ref, implement};

use crate::app::{Event, dispatch};
use crate::error::Result;
use crate::surface::Surface;

/// More than anyone drops on a panel on purpose; the rest of a larger drop is ignored.
const MAX_DROPPED: u32 = 64;
/// Longest path taken from a drop, in UTF-16 units: the limit of Windows itself.
const MAX_PATH_UNITS: u32 = 32_767;

fn files_format() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

fn carries_files(data: &IDataObject) -> bool {
    // SAFETY: the format description is a local that outlives the call.
    unsafe { data.QueryGetData(&files_format()) }.is_ok()
}

/// The paths in a drop. Whatever cannot be read is left out.
fn dropped_paths(data: &IDataObject) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    // SAFETY: the storage medium returned by GetData is released exactly once; its
    // global handle is the HDROP the shell documents for CF_HDROP and stays valid until
    // then. Each buffer handed to DragQueryFileW is as long as the call was told.
    unsafe {
        let Ok(mut medium) = data.GetData(&files_format()) else { return paths };
        let drop = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(drop, u32::MAX, None).min(MAX_DROPPED);
        for index in 0..count {
            let length = DragQueryFileW(drop, index, None);
            if length == 0 || length > MAX_PATH_UNITS {
                continue;
            }
            let mut name = vec![0u16; length as usize + 1];
            let written = DragQueryFileW(drop, index, Some(&mut name)) as usize;
            paths.push(PathBuf::from(OsString::from_wide(&name[..written.min(length as usize)])));
        }
        ReleaseStgMedium(&mut medium);
    }
    paths
}

#[implement(IDropTarget)]
struct Target {
    /// Whether the drag now over the window carries files at all.
    files: AtomicBool,
}

impl Target_Impl {
    fn answer(&self, effect: *mut DROPEFFECT) {
        let offered = if self.files.load(Ordering::Relaxed) { DROPEFFECT_LINK } else { DROPEFFECT_NONE };
        // SAFETY: OLE passes a valid pointer for the effect; a null one is skipped.
        if let Some(effect) = unsafe { effect.as_mut() } {
            *effect = offered;
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let files = data.as_ref().is_some_and(carries_files);
        self.files.store(files, Ordering::Relaxed);
        self.answer(effect);
        if files {
            dispatch(Event::DragOver(true));
        }
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.answer(effect);
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        if self.files.swap(false, Ordering::Relaxed) {
            dispatch(Event::DragOver(false));
        }
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.answer(effect);
        if self.files.swap(false, Ordering::Relaxed) {
            let paths = data.as_ref().map(dropped_paths).unwrap_or_default();
            dispatch(Event::DragOver(false));
            dispatch(Event::Dropped(paths));
        }
        Ok(())
    }
}

/// While this lives, files dragged over the surface are reported as
/// [`Event::DragOver`] and [`Event::Dropped`].
pub struct DropZone {
    hwnd: HWND,
}

impl DropZone {
    pub fn new(surface: &Surface) -> Result<Self> {
        let hwnd = surface.hwnd();
        let target: IDropTarget = Target { files: AtomicBool::new(false) }.into();
        // SAFETY: the window belongs to this thread, on which OLE is initialised.
        unsafe { RegisterDragDrop(hwnd, &target)? };
        Ok(Self { hwnd })
    }
}

impl Drop for DropZone {
    fn drop(&mut self) {
        // SAFETY: revoking a registration this value made; failing is harmless.
        let _ = unsafe { RevokeDragDrop(self.hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
    use windows::core::{HSTRING, PCWSTR};

    use super::*;
    use crate::shell::com_apartment;

    /// What File Explorer hands over when this file is dragged out of it.
    fn dragged(path: &str) -> IDataObject {
        let name = HSTRING::from(path);
        // SAFETY: COM is initialised by the caller; the path string outlives the call.
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).expect("the file exists");
            item.BindToHandler(None, &BHID_DataObject).expect("a data object")
        }
    }

    #[test]
    fn a_file_dragged_from_explorer_arrives_as_its_path() {
        let _com = com_apartment();
        let data = dragged("C:\\Windows\\explorer.exe");
        assert!(carries_files(&data));
        let paths = dropped_paths(&data);
        assert_eq!(paths.len(), 1);
        assert!(paths[0].as_os_str().eq_ignore_ascii_case(Path::new("C:\\Windows\\explorer.exe").as_os_str()), "{paths:?}");
    }

    #[test]
    fn a_dragged_folder_arrives_as_its_path_too() {
        let _com = com_apartment();
        let paths = dropped_paths(&dragged("C:\\Windows"));
        assert_eq!(paths.len(), 1);
        assert!(paths[0].is_dir());
    }
}
