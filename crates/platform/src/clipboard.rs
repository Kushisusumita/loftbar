//! The clipboard: what the program puts on it for other programs to take.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

use crate::app::main_window;
use crate::error::{Error, Result};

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
        put.map(|_| ()).map_err(Error::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    // The clipboard itself is the user's and is left alone: what is tested is the block
    // that would be put on it.
    #[test]
    fn text_is_laid_out_as_the_clipboard_wants_it() {
        let path = "D:\\Работа\\Отчёт 2026 — итог.docx";
        assert_eq!(read(&text_block(path).expect("a block")), path);
        assert_eq!(read(&text_block("").expect("a block")), "");
        assert!(text_block(&"я".repeat(MOST_TEXT)).is_err(), "nothing that long is ever copied");
    }
}
