//! Files and folders as File Explorer hands them over when they are dragged out of it.

use std::path::PathBuf;

use windows::Win32::System::Com::IDataObject;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{BHID_DataObject, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists};
use windows::core::PCWSTR;

use crate::error::{Error, Result};
use crate::shell::wide;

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
