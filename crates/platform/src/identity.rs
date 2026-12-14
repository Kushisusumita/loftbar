//! What a directory is known by whatever its name: the identity its file system gave
//! it. A directory renamed or moved on its drive keeps it, so it can be found again
//! without anyone having to say where it went.

use std::path::{Path, PathBuf};

use loftbar_core::model::DirId;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ExtendedFileIdType, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_128, FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0, FILE_ID_INFO,
    FILE_NAME_NORMALIZED, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo,
    GetFileInformationByHandleEx, GetFinalPathNameByHandleW, GetVolumeInformationByHandleW, OPEN_EXISTING, OpenFileById,
};
use windows::core::PCWSTR;

use crate::shell::wide;

/// File systems that give every directory an identity it keeps for life. On others
/// (FAT, exFAT) the number stands for a place on the disk, and may one day name another
/// directory: there it is not asked for at all.
const LASTING: [&str; 2] = ["NTFS", "ReFS"];

/// A file or directory held open only to ask about it. Closed when dropped.
struct Opened(HANDLE);

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this module and is closed exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Opens what is at `path` without asking for its contents; a directory can be opened so.
fn open(path: &Path) -> Option<Opened> {
    let name = wide(path).ok()?;
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    // SAFETY: the name is NUL-terminated and outlives the call.
    let handle =
        unsafe { CreateFileW(PCWSTR(name.as_ptr()), FILE_READ_ATTRIBUTES.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) };
    handle.ok().map(Opened)
}

/// The identity of what `opened` holds, if its file system gives lasting ones.
fn id_of(opened: &Opened) -> Option<DirId> {
    let mut system = [0u16; 32];
    let mut info = FILE_ID_INFO::default();
    // SAFETY: both calls fill buffers of the sizes they are told, for a handle that is
    // open for as long as `opened` lives.
    unsafe {
        GetVolumeInformationByHandleW(opened.0, None, None, None, None, Some(&mut system)).ok()?;
        let len = system.iter().position(|unit| *unit == 0).unwrap_or(system.len());
        let name = String::from_utf16_lossy(&system[..len]);
        if !LASTING.iter().any(|lasting| name.eq_ignore_ascii_case(lasting)) {
            return None;
        }
        GetFileInformationByHandleEx(opened.0, FileIdInfo, (&raw mut info).cast(), size_of::<FILE_ID_INFO>() as u32).ok()?;
    }
    Some(DirId { volume: info.VolumeSerialNumber, file: u128::from_le_bytes(info.FileId.Identifier) })
}

/// The identity alone of what is at `path`, on whatever drive: the number the change
/// journal of the drive names it by. Asked of many directories at once, so nothing is
/// asked of the drive itself.
pub fn file_id(path: &Path) -> Option<u128> {
    let opened = open(path)?;
    let mut info = FILE_ID_INFO::default();
    // SAFETY: the call fills a struct of the size it is told, for a handle that is open
    // for as long as `opened` lives.
    unsafe { GetFileInformationByHandleEx(opened.0, FileIdInfo, (&raw mut info).cast(), size_of::<FILE_ID_INFO>() as u32).ok()? };
    Some(u128::from_le_bytes(info.FileId.Identifier))
}

/// What the directory at `path` is known by on its drive. `None` when it is not there,
/// or lies on a drive that gives no lasting identities.
pub fn dir_id(path: &Path) -> Option<DirId> {
    if !path.is_absolute() {
        return None;
    }
    id_of(&open(path)?)
}

/// Where the directory with this identity is now, looked for on the drive that `near`
/// lies on. `None` when the drive is another one, or holds no such directory any more.
pub fn dir_by_id(near: &Path, id: DirId) -> Option<PathBuf> {
    if !near.is_absolute() {
        return None;
    }
    let drive = open(near.ancestors().last()?)?;
    // The drive letter may since have been given to another drive.
    if id_of(&drive)?.volume != id.volume {
        return None;
    }
    let descriptor = FILE_ID_DESCRIPTOR {
        dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32,
        Type: ExtendedFileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 { ExtendedFileId: FILE_ID_128 { Identifier: id.file.to_le_bytes() } },
    };
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let mut name = vec![0u16; 1024];
    // SAFETY: the descriptor outlives the call that reads it; the handle it yields is
    // closed by `Opened`; the name is written into a buffer of the length given.
    let written = unsafe {
        let found = Opened(OpenFileById(drive.0, &descriptor, FILE_READ_ATTRIBUTES.0, share, None, FILE_FLAG_BACKUP_SEMANTICS).ok()?);
        // The name as the system normalises it, with a drive letter: both are the default.
        GetFinalPathNameByHandleW(found.0, &mut name, FILE_NAME_NORMALIZED) as usize
    };
    if written == 0 || written >= name.len() {
        return None;
    }
    let text = String::from_utf16(&name[..written]).ok()?;
    // The system answers in its long form: `\\?\C:\…` or `\\?\UNC\server\share\…`.
    let plain = match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(rest), _) => format!(r"\\{rest}"),
        (None, Some(rest)) => rest.to_owned(),
        (None, None) => text,
    };
    Some(PathBuf::from(plain))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_keeps_its_identity_through_a_rename_and_is_found_by_it() {
        let base = std::env::temp_dir().join(format!("loftbar-identity-{}", std::process::id()));
        let (old, new) = (base.join("before"), base.join("deeper").join("after"));
        std::fs::create_dir_all(&old).expect("made");
        std::fs::create_dir_all(new.parent().expect("parent")).expect("made");
        // A drive that gives no lasting identities has nothing to test.
        if let Some(id) = dir_id(&old) {
            // The system names a place in full, which need not be how the test wrote it
            // (a temp folder is often given by a short name): what is compared is the
            // directory found, and the name it now has.
            let at_first = dir_by_id(&old, id).expect("found where it is");
            assert_eq!((at_first.file_name(), dir_id(&at_first)), (old.file_name(), Some(id)));
            std::fs::rename(&old, &new).expect("moved");
            assert_eq!(dir_id(&new), Some(id), "the same directory, wherever it lies");
            let found = dir_by_id(&old, id).expect("found where it went");
            assert_eq!((found.file_name(), dir_id(&found)), (new.file_name(), Some(id)));

            std::fs::remove_dir(&new).expect("removed");
            assert_eq!(dir_by_id(&old, id), None, "a directory that is gone is not found");
            assert_eq!(dir_by_id(&old, DirId { volume: id.volume ^ 1, ..id }), None, "nor is one from another drive");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn only_what_is_there_and_named_in_full_has_an_identity() {
        assert_eq!(dir_id(Path::new("relative")), None);
        assert_eq!(dir_id(Path::new("C:\\no-such-folder-7c1f")), None);
        assert_eq!(dir_by_id(Path::new("relative"), DirId { volume: 1, file: 1 }), None);
    }
}
