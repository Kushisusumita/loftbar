//! The clipboard: what the program puts on it for other programs to take, and the files
//! it takes off it.
//!
//! Files go on the clipboard as File Explorer puts them there, so that either program
//! pastes what the other copied or cut. What is pasted into a folder is handed to the
//! shell's own drop target for that folder, as files let go over it are: the shell
//! copies or moves, asks its own questions and keeps its own undo.

use std::cell::{Cell, RefCell};
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, POINTL, WPARAM};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE, OleFlushClipboard, OleGetClipboard, OleSetClipboard, ReleaseStgMedium,
};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON, MK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{PCWSTR, w};

use crate::app::{Event, WM_PASTE, dispatch, main_window};
use crate::drag::data_object;
use crate::drop::carries_files;
use crate::error::{Error, Result};
use crate::handed::give;

thread_local! {
    /// The folder that is to take in what the clipboard holds, as soon as the event
    /// being handled is done with.
    static WAITING: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// What the clipboard counted when the program last put something on it itself.
    static OWN: Cell<u32> = const { Cell::new(0) };
}

/// Text as every program reads it off the clipboard: UTF-16 that ends in a zero.
const CF_UNICODETEXT: u32 = 13;
/// The most text ever put on the clipboard: a path, or a few of them.
const MOST_TEXT: usize = 64 * 1024;

/// A block of memory of the kind the clipboard takes, freed when this goes unless the
/// clipboard has taken it.
struct Block(HGLOBAL);

impl Drop for Block {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: the block was made by GlobalAlloc and nobody else has it.
            let _ = unsafe { GlobalFree(Some(self.0)) };
        }
    }
}

/// `text` as UTF-16 ending in a zero, in a block the clipboard can take.
fn text_block(text: &str) -> Result<Block> {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    if units.len() > MOST_TEXT {
        return Err(Error::new("too much text for the clipboard"));
    }
    // SAFETY: a plain allocation of the size asked for.
    let block = Block(unsafe { GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(units.as_slice())) }?);
    // SAFETY: the block is locked while it is written, holds exactly `units.len()`
    // sixteen-bit units, and is aligned as the system aligns every such block.
    unsafe {
        let at = GlobalLock(block.0).cast::<u16>();
        if at.is_null() {
            return Err(Error::new("the clipboard's memory could not be reached"));
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), at, units.len());
        // Unlocking the last lock reports "no error" as a failure; there is nothing to do about either.
        let _ = GlobalUnlock(block.0);
    }
    Ok(block)
}

/// Puts `text` on the clipboard in place of whatever is there. Call it from the thread
/// the windows live on.
pub fn set_clipboard_text(text: &str) -> Result<()> {
    let mut block = text_block(text)?;
    // SAFETY: the main window belongs to this thread; the clipboard is closed again on
    // every way out; once the clipboard has the block it is the system's to free.
    unsafe {
        OpenClipboard(Some(main_window()))?;
        let put = EmptyClipboard().and_then(|()| SetClipboardData(CF_UNICODETEXT, Some(HANDLE(block.0.0))));
        if put.is_ok() {
            block.0 = HGLOBAL::default();
        }
        let _ = CloseClipboard();
        OWN.set(GetClipboardSequenceNumber());
        put.map(|_| ()).map_err(Error::from)
    }
}

/// The format in which a program says what is to become of the files it put on the
/// clipboard: copied, or moved because they were cut.
const PREFERRED: PCWSTR = w!("Preferred DropEffect");
/// The format in which whoever took files in says what it did with them, when it did
/// the whole of a move itself and so answers the drop with "nothing for you to do".
const PERFORMED: PCWSTR = w!("Logical Performed DropEffect");

/// One of the formats that hold an effect: four bytes in a block of memory.
fn effect_format(name: PCWSTR) -> FORMATETC {
    // SAFETY: the name is a literal; registering a name twice gives the same number.
    let id = unsafe { RegisterClipboardFormatW(name) };
    FORMATETC { cfFormat: id as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

/// Writes down on `data` what is to become of its files where they are pasted.
fn prefer(data: &IDataObject, effect: DROPEFFECT) -> Result<()> {
    // SAFETY: the block holds the four bytes written to it while it is locked. With
    // `true` the data object takes the block over; it is freed here only if it did not.
    unsafe {
        let mut block = Block(GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of::<u32>())?);
        let at = GlobalLock(block.0).cast::<u32>();
        if at.is_null() {
            return Err(Error::new("the clipboard's memory could not be reached"));
        }
        at.write_unaligned(effect.0);
        let _ = GlobalUnlock(block.0);
        let medium =
            STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: block.0 }, pUnkForRelease: ManuallyDrop::new(None) };
        data.SetData(&effect_format(PREFERRED), &medium, true)?;
        block.0 = HGLOBAL::default();
    }
    Ok(())
}

/// The effect `data` holds under the format called `name`, if it holds one.
fn effect_under(data: &IDataObject, name: PCWSTR) -> Option<DROPEFFECT> {
    // SAFETY: the medium is read only when it is a global handle that holds the four
    // bytes read from it, while it is locked, and is released exactly once. The data
    // comes from another program: that it is as large as it should be is not taken on
    // trust.
    unsafe {
        let mut medium = data.GetData(&effect_format(name)).ok()?;
        let mut effect = None;
        let whole = |block: HGLOBAL| GlobalSize(block) >= std::mem::size_of::<u32>();
        if medium.tymed == TYMED_HGLOBAL.0 as u32 && !medium.u.hGlobal.0.is_null() && whole(medium.u.hGlobal) {
            let at = GlobalLock(medium.u.hGlobal).cast::<u32>();
            if !at.is_null() {
                effect = Some(DROPEFFECT(at.read_unaligned()));
                let _ = GlobalUnlock(medium.u.hGlobal);
            }
        }
        ReleaseStgMedium(&mut medium);
        effect
    }
}

/// What `data` says is to become of its files; a copy, when it says nothing.
fn preferred(data: &IDataObject) -> DROPEFFECT {
    let moved = effect_under(data, PREFERRED).is_some_and(|effect| effect.0 & DROPEFFECT_MOVE.0 != 0);
    if moved { DROPEFFECT_MOVE } else { DROPEFFECT_COPY }
}

/// The files and folders at `paths` as they go on the clipboard: to be copied where
/// they are pasted, or with `cut` to be moved there.
fn files_for_clipboard(paths: &[PathBuf], cut: bool) -> Result<IDataObject> {
    let data = data_object(paths)?;
    prefer(&data, if cut { DROPEFFECT_MOVE } else { DROPEFFECT_COPY })?;
    Ok(data)
}

/// Puts files and folders on the clipboard in place of whatever is there, as File
/// Explorer does on Ctrl+C, or with `cut` on Ctrl+X. Call it from the thread the
/// windows live on.
pub fn copy_files(paths: &[PathBuf], cut: bool) -> Result<()> {
    let data = files_for_clipboard(paths, cut)?;
    // SAFETY: OLE is initialised on this thread. What is flushed stays on the clipboard
    // after the data object, and the program itself, are gone.
    unsafe {
        OleSetClipboard(&data)?;
        OleFlushClipboard()?;
        OWN.set(GetClipboardSequenceNumber());
    }
    Ok(())
}

/// Has the shell take what `data` carries into `dir`: copied there, or moved there if
/// it was cut. Says whether anything was taken in, and whether that was a move. The
/// messages of this thread are let through while the shell is at it.
fn take(data: &IDataObject, dir: &Path) -> (bool, bool) {
    if !carries_files(data) {
        return (false, false);
    }
    // The key that makes Explorer do the same to files dragged over a folder.
    let (effect, key) = if preferred(data) == DROPEFFECT_MOVE { (DROPEFFECT_MOVE, MK_SHIFT) } else { (DROPEFFECT_COPY, MK_CONTROL) };
    let done = give(dir.to_owned(), data, MK_LBUTTON | key, key, POINTL::default(), effect, effect);
    // The shell answers a move it did all by itself with "nothing", so that nobody
    // deletes the files after it, and writes down on the data what it really did.
    let moved = effect == DROPEFFECT_MOVE && effect_under(data, PERFORMED).is_some_and(|did| did.0 & DROPEFFECT_MOVE.0 != 0);
    (done != DROPEFFECT_NONE || moved, effect == DROPEFFECT_MOVE)
}

/// Pastes what the clipboard holds into `dir`. The pasting begins when the event being
/// handled is done with and takes its own time; [`Event::Pasted`] says when it is over
/// and whether there was anything to paste.
pub fn paste_into(dir: PathBuf) {
    WAITING.set(Some(dir));
    // SAFETY: the main window belongs to this thread and outlives the loop.
    let _ = unsafe { PostMessageW(Some(main_window()), WM_PASTE, WPARAM(0), LPARAM(0)) };
}

/// Carries out what [`paste_into`] left waiting. Called from the message loop, outside
/// any event handler.
pub(crate) fn paste_waiting() {
    let Some(dir) = WAITING.take() else { return };
    // SAFETY: OLE is initialised on this thread, which owns the windows.
    let taken = unsafe { OleGetClipboard() }.map(|data| take(&data, &dir));
    if let Ok((true, true)) = taken {
        // What was cut has been moved: it is not there to be pasted a second time.
        // SAFETY: no pointers; an empty clipboard is what is asked for.
        let _ = unsafe { OleSetClipboard(None::<&IDataObject>) };
    }
    dispatch(Event::Pasted(taken.is_ok_and(|(taken, _)| taken)));
}

/// Has `window` told whenever the clipboard changes.
pub(crate) fn watch(window: HWND) {
    // SAFETY: the window belongs to this thread; the listener goes with the window.
    let _ = unsafe { AddClipboardFormatListener(window) };
}

/// The clipboard has changed: whether it was somebody else who changed it, and not the
/// program itself a moment ago.
pub(crate) fn changed_by_another() -> bool {
    // SAFETY: no arguments.
    unsafe { GetClipboardSequenceNumber() != OWN.get() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::com_apartment;

    /// What a block holds, read back the way a program that pastes reads it.
    fn read(block: &Block) -> String {
        // SAFETY: the block is locked while it is read and ends in a zero.
        unsafe {
            let at = GlobalLock(block.0).cast::<u16>();
            let length = (0..).take_while(|n| *at.add(*n) != 0).count();
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(at, length));
            let _ = GlobalUnlock(block.0);
            text
        }
    }

    /// A directory of its own for a test, removed with what is in it at the end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("loftbar-clipboard-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a scratch directory");
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // The clipboard itself is the user's and is left alone in every test here: what is
    // tested is what would be put on it, and what is done with a thing taken off it.
    #[test]
    fn files_say_whether_they_were_copied_or_cut() {
        let _com = com_apartment();
        let paths = [PathBuf::from("C:\\Windows\\explorer.exe")];
        let copied = files_for_clipboard(&paths, false).expect("a data object");
        assert!(carries_files(&copied));
        assert_eq!(preferred(&copied), DROPEFFECT_COPY);
        assert_eq!(preferred(&files_for_clipboard(&paths, true).expect("a data object")), DROPEFFECT_MOVE);
        assert_eq!(preferred(&data_object(&paths).expect("a data object")), DROPEFFECT_COPY, "what says nothing is a copy");
        assert!(files_for_clipboard(&[PathBuf::from("C:\\no such thing here")], false).is_err());
    }

    #[test]
    fn what_was_copied_is_copied_where_it_is_pasted_and_what_was_cut_is_moved_there() {
        let _com = com_apartment();
        let scratch = Scratch::new("paste");
        let (from, into) = (scratch.0.join("from"), scratch.0.join("into"));
        std::fs::create_dir_all(&from).expect("dirs");
        std::fs::create_dir_all(&into).expect("dirs");
        std::fs::write(from.join("kept.txt"), "copied words").expect("a file");
        std::fs::write(from.join("gone.txt"), "moved words").expect("a file");

        let copied = files_for_clipboard(&[from.join("kept.txt")], false).expect("a data object");
        assert_eq!(take(&copied, &into), (true, false));
        assert!(from.join("kept.txt").is_file(), "what was copied stays where it was");
        assert_eq!(std::fs::read_to_string(into.join("kept.txt")).expect("the copy"), "copied words");

        let cut = files_for_clipboard(&[from.join("gone.txt")], true).expect("a data object");
        assert_eq!(take(&cut, &into), (true, true));
        assert!(!from.join("gone.txt").exists(), "what was cut is gone from where it was");
        assert_eq!(std::fs::read_to_string(into.join("gone.txt")).expect("the file"), "moved words");
    }

    #[test]
    fn text_is_laid_out_as_the_clipboard_wants_it() {
        let path = "D:\\Работа\\Отчёт 2026 — итог.docx";
        assert_eq!(read(&text_block(path).expect("a block")), path);
        assert_eq!(read(&text_block("").expect("a block")), "");
        assert!(text_block(&"я".repeat(MOST_TEXT)).is_err(), "nothing that long is ever copied");
    }
}
