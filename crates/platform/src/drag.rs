//! Carries files and folders out of the program the way File Explorer does: whatever
//! they are let go over is handed the same thing Explorer would hand it, and decides for
//! itself what to do with it.

use std::cell::RefCell;
use std::path::PathBuf;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, IDropSource};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{BHID_DataObject, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::PCWSTR;

use crate::app::{Event, WM_DRAG, dispatch, main_window};
use crate::error::{Error, Result};
use crate::shell::wide;

thread_local! {
    /// What is to be carried out as soon as the event being handled is done with.
    static WAITING: RefCell<Option<Vec<PathBuf>>> = const { RefCell::new(None) };
}

/// The shell's names for a set of files and folders, freed when this goes.
struct Ids(Vec<*mut ITEMIDLIST>);

impl Drop for Ids {
    fn drop(&mut self) {
        for id in self.0.drain(..) {
            // SAFETY: each was made by ILCreateFromPathW and is freed exactly once.
            unsafe { ILFree(Some(id.cast_const())) };
        }
    }
}

/// The files and folders at `paths` as File Explorer hands them over when they are
/// dragged out of it. Those that are not there are left out.
pub(crate) fn data_object(paths: &[PathBuf]) -> Result<IDataObject> {
    let mut ids = Ids(Vec::with_capacity(paths.len()));
    for path in paths {
        let name = wide(path)?;
        // SAFETY: the path is NUL-terminated and outlives the call.
        let id = unsafe { ILCreateFromPathW(PCWSTR(name.as_ptr())) };
        if !id.is_null() {
            ids.0.push(id);
        }
    }
    if ids.0.is_empty() {
        return Err(Error::new("nothing of what was to be dragged is there"));
    }
    let named: Vec<*const ITEMIDLIST> = ids.0.iter().map(|id| id.cast_const()).collect();
    // SAFETY: the names are valid until `ids` goes, after the calls; COM is initialised
    // on this thread.
    unsafe { Ok(SHCreateShellItemArrayFromIDLists(&named)?.BindToHandler(None, &BHID_DataObject)?) }
}

/// Starts carrying these files and folders out, under the pointer whose button is held.
/// The drag begins when the event being handled is done with, and takes its own time:
/// the windows of the program go on hearing from the pointer meanwhile, and
/// [`Event::DragEnded`] says when it is over.
pub fn drag_out(paths: Vec<PathBuf>) {
    WAITING.set(Some(paths));
    // SAFETY: the main window belongs to this thread and outlives the loop.
    let _ = unsafe { PostMessageW(Some(main_window()), WM_DRAG, WPARAM(0), LPARAM(0)) };
}

/// Carries out what [`drag_out`] left waiting. Called from the message loop, outside any
/// event handler.
pub(crate) fn carry_out() {
    let Some(paths) = WAITING.take() else { return };
    // A button let go in the meantime means there is nothing to carry: started now, the
    // drag would drop where the pointer happens to be.
    // SAFETY: no pointers.
    let held = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0 || GetAsyncKeyState(i32::from(VK_RBUTTON.0)) < 0 };
    if held && let Ok(data) = data_object(&paths) {
        // SAFETY: COM and OLE are initialised on this thread; the shell supplies the
        // drop source and the picture that follows the pointer.
        let _ = unsafe { SHDoDragDrop(None, &data, None::<&IDropSource>, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK) };
    }
    dispatch(Event::DragEnded);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drop::dropped_paths;
    use crate::shell::com_apartment;

    #[test]
    fn several_things_are_handed_over_together_and_what_is_not_there_is_left_out() {
        let _com = com_apartment();
        let paths = [PathBuf::from("C:\\Windows\\explorer.exe"), PathBuf::from("C:\\Windows"), PathBuf::from("C:\\no such thing here")];
        let handed = dropped_paths(&data_object(&paths).expect("two of them exist"));
        assert_eq!(handed.len(), 2, "{handed:?}");
        assert!(data_object(&[PathBuf::from("C:\\no such thing here")]).is_err());
    }
}
