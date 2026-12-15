//! Things the Windows shell does for us: open a file, pick a folder or a file, find the
//! user's folders, fetch a file's icon, and a few settings that belong to Windows rather
//! than to Loftbar.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{E_ABORT, SIZE};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, FOF_ALLOWUNDO, FOF_NO_UI, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE,
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Videos,
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, FileOperation, FileSaveDialog, IFileDialog,
    IFileOpenDialog, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IFileSaveDialog, ILCreateFromPathW,
    ILFree, IShellItem, IShellItemImageFactory, KF_FLAG_DEFAULT, SHAppBarMessage, SHCreateItemFromParsingName, SHELLEXECUTEINFOW,
    SHFILEINFOW, SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW, SHGetKnownFolderPath, SHOP_FILEPATH, SHObjectProperties,
    SHOpenFolderAndSelectItems, SIGDN_FILESYSPATH, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY, ShellExecuteExW,
    TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{GUID, HRESULT, HSTRING, Interface, PCWSTR, PWSTR, Ref, implement, w};
use windows_registry::CURRENT_USER;

use crate::error::{Error, Result};
use crate::gfx::IconBitmap;
use crate::surface::Surface;

/// A path as a NUL-terminated UTF-16 string. Interior NULs would truncate it, so a path
/// containing one is refused rather than opened as something else.
pub(crate) fn wide(path: &Path) -> Result<Vec<u16>> {
    let mut text: Vec<u16> = path.as_os_str().encode_wide().collect();
    if text.contains(&0) {
        return Err(Error::new("the path contains a NUL character"));
    }
    text.push(0);
    Ok(text)
}

/// Takes ownership of a string the shell allocated.
///
/// # Safety
/// `text` must be a valid, NUL-terminated string allocated with the COM task allocator
/// that nothing else will free.
unsafe fn take_shell_string(text: PWSTR) -> PathBuf {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let path = PathBuf::from(OsString::from_wide(text.as_wide()));
        CoTaskMemFree(Some(text.0.cast()));
        path
    }
}

/// Opens a file, shortcut or program the way a double-click in Explorer would.
pub fn open(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        return Err(Error::new("only absolute paths are opened"));
    }
    let file = wide(path)?;
    let directory = wide(path.parent().unwrap_or(path))?;
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: PCWSTR(directory.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` is fully initialised and the strings it points to outlive the call.
    unsafe { ShellExecuteExW(&mut info) }.map_err(Error::from)
}

/// Shows a file or a folder in File Explorer, selected in the folder it lies in.
pub fn reveal(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        return Err(Error::new("only absolute paths are shown"));
    }
    let name = wide(path)?;
    // SAFETY: the path is NUL-terminated and outlives the call; the item list the shell
    // allocates is checked for null and freed exactly once.
    unsafe {
        let item = ILCreateFromPathW(PCWSTR(name.as_ptr()));
        if item.is_null() {
            return Err(Error::new("there is no such file"));
        }
        let shown = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        shown.map_err(Error::from)
    }
}

/// Opens the window in which Windows shows the properties of a file or a folder: the
/// same one File Explorer opens. It belongs to the shell and lives on after the call.
pub fn properties(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        return Err(Error::new("only an absolute path has properties to show"));
    }
    let name = wide(path)?;
    // SAFETY: the path is NUL-terminated and outlives the call.
    let shown = unsafe { SHObjectProperties(None, SHOP_FILEPATH, PCWSTR(name.as_ptr()), None) };
    if shown.as_bool() { Ok(()) } else { Err(Error::new("there is no such file")) }
}

/// Keeps the version Windows lists for the program true after it has updated itself:
/// an installer writes the version down once, under `uninstall_key`, and never looks
/// again. Does nothing unless that entry is for the copy in `folder`.
pub fn note_installed_version(uninstall_key: &str, folder: &Path, version: &str) {
    let Ok(entry) = CURRENT_USER.open(uninstall_key) else { return };
    let Ok(location) = entry.get_string("InstallLocation") else { return };
    let same_folder = Path::new(location.trim_end_matches('\\')).as_os_str().eq_ignore_ascii_case(folder.as_os_str());
    if same_folder && entry.get_string("DisplayVersion").ok().as_deref() != Some(version) {
        // Opened again for writing; the key is known to exist.
        let _ = CURRENT_USER.create(uninstall_key).and_then(|entry| entry.set_string("DisplayVersion", version));
    }
}

/// Opens a web page in the user's browser. Only plain `https://` addresses are opened:
/// what is handed to the shell here must never be a program or a file.
pub fn open_url(url: &str) -> Result<()> {
    let plain = url.starts_with("https://") && url.chars().all(|c| c.is_ascii_graphic());
    if !plain {
        return Err(Error::new("only https addresses are opened"));
    }
    let address = HSTRING::from(url);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        lpFile: PCWSTR(address.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` is fully initialised and the string it points to outlives the call.
    unsafe { ShellExecuteExW(&mut info) }.map_err(Error::from)
}

/// Shows a file dialog over `owner` and returns the path the user settled on.
///
/// # Safety
/// COM must be initialised on this thread.
unsafe fn ask(dialog: &IFileDialog, owner: Option<&Surface>) -> Option<PathBuf> {
    // A dialog with no owner can open behind surfaces, which stay on top of everything.
    let owner = owner.filter(|surface| surface.is_visible()).map(Surface::hwnd);
    // SAFETY: the dialog and the item it returns are released when they go out of
    // scope, and the display name is freed exactly once.
    unsafe {
        dialog.Show(owner).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        Some(take_shell_string(name))
    }
}

/// Shows the system folder picker. `None` when the user cancels.
pub fn pick_folder(owner: Option<&Surface>) -> Option<PathBuf> {
    // SAFETY: COM is initialised on the interface thread, the only one to call this.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST).ok()?;
        ask(&dialog.cast().ok()?, owner)
    }
}

/// Limits a file dialog to settings files, named `kind` in its list of types.
///
/// # Safety
/// COM must be initialised on this thread.
unsafe fn settings_files_only(dialog: &IFileDialog, kind: &str) -> Option<()> {
    let kind = HSTRING::from(kind);
    let types = [COMDLG_FILTERSPEC { pszName: PCWSTR(kind.as_ptr()), pszSpec: w!("*.toml") }];
    // SAFETY: the strings in `types` outlive the calls, which copy them.
    unsafe {
        dialog.SetFileTypes(&types).ok()?;
        dialog.SetDefaultExtension(w!("toml")).ok()
    }
}

/// Asks where to save a settings file, suggesting `name`. `None` when the user cancels.
pub fn save_file(owner: Option<&Surface>, name: &str, kind: &str) -> Option<PathBuf> {
    // SAFETY: COM is initialised on the interface thread, the only one to call this.
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let dialog: IFileDialog = dialog.cast().ok()?;
        settings_files_only(&dialog, kind)?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST).ok()?;
        dialog.SetFileName(&HSTRING::from(name)).ok()?;
        ask(&dialog, owner)
    }
}

/// Asks for a settings file to read. `None` when the user cancels.
pub fn open_file(owner: Option<&Surface>, kind: &str) -> Option<PathBuf> {
    // SAFETY: COM is initialised on the interface thread, the only one to call this.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let dialog: IFileDialog = dialog.cast().ok()?;
        settings_files_only(&dialog, kind)?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST).ok()?;
        ask(&dialog, owner)
    }
}

/// Asks for a picture file: one of the kinds named in `kinds` (`png`, `jpg`…), listed
/// in the dialog as `label`. `None` when the user cancels.
pub fn open_picture(owner: Option<&Surface>, label: &str, kinds: &[&str]) -> Option<PathBuf> {
    let label = HSTRING::from(label);
    let pattern = HSTRING::from(kinds.iter().map(|kind| format!("*.{kind}")).collect::<Vec<_>>().join(";"));
    let types = [COMDLG_FILTERSPEC { pszName: PCWSTR(label.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) }];
    // SAFETY: COM is initialised on the interface thread, the only one to call this; the
    // strings in `types` outlive the calls, which copy them.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let dialog: IFileDialog = dialog.cast().ok()?;
        dialog.SetFileTypes(&types).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST).ok()?;
        ask(&dialog, owner)
    }
}

/// COM on the current thread, for as long as this lives.
/// What Windows calls files that end in `extension` (with its dot, or empty), or
/// folders: "Text Document", "File folder". The name goes by the letters alone: no file
/// is looked at, and none needs to exist.
pub fn type_name(extension: &str, dir: bool) -> Option<String> {
    // A name that long is no extension, and nothing but an extension is passed on.
    if extension.len() > 64 || extension.contains(['\\', '/', ':']) {
        return None;
    }
    let name = wide(Path::new(&format!("x{extension}"))).ok()?;
    let attributes = if dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    let mut info = SHFILEINFOW::default();
    // SAFETY: the name is NUL-terminated and outlives the call; `info` is a structure of
    // the size stated, written to by the call. With SHGFI_USEFILEATTRIBUTES the shell
    // answers from the name and the attributes given, without touching the disk.
    let answered = unsafe {
        SHGetFileInfoW(
            PCWSTR(name.as_ptr()),
            attributes,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        )
    };
    let end = info.szTypeName.iter().position(|unit| *unit == 0).unwrap_or(info.szTypeName.len());
    (answered != 0 && end > 0).then(|| String::from_utf16_lossy(&info.szTypeName[..end]))
}

/// How many seconds the clock of this place was ahead of universal time at `file_time`
/// (hundreds of nanoseconds since 1601, as the file system counts): summer time is
/// reckoned as it stood on that day, the way File Explorer shows dates. Zero when
/// Windows cannot say.
pub fn local_shift(file_time: u64) -> i32 {
    let moment = FILETIME { dwLowDateTime: file_time as u32, dwHighDateTime: (file_time >> 32) as u32 };
    let (mut universal, mut local, mut back) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
    // SAFETY: every pointer is to a structure on this stack that outlives its call.
    let told = unsafe {
        FileTimeToSystemTime(&moment, &mut universal).is_ok()
            && SystemTimeToTzSpecificLocalTime(None, &universal, &mut local).is_ok()
            && SystemTimeToFileTime(&local, &mut back).is_ok()
    };
    let there = u64::from(back.dwHighDateTime) << 32 | u64::from(back.dwLowDateTime);
    let ahead = (there as i64 - file_time as i64) / 10_000_000;
    // No place is more than a day from universal time.
    if told && ahead.abs() <= 86_400 { ahead as i32 } else { 0 }
}

pub struct ComApartment(());

/// Prepares the calling thread for the shell calls that need COM. The interface thread
/// does not need this; a worker thread that fetches icons does.
pub fn com_apartment() -> Option<ComApartment> {
    // SAFETY: balanced by the CoUninitialize in `Drop`, on the same thread, because the
    // guard is neither `Send` nor handed out when initialisation failed.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok().then_some(ComApartment(()))
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: undoes the successful CoInitializeEx that created this guard.
        unsafe { CoUninitialize() };
    }
}

/// Watches one deletion: it lets through only one that ends in the Recycle Bin, and
/// notes where in the Recycle Bin the item was put.
#[implement(IFileOperationProgressSink)]
struct OnlyRecycle {
    landed: Arc<Mutex<Option<PathBuf>>>,
}

impl IFileOperationProgressSink_Impl for OnlyRecycle_Impl {
    fn PreDeleteItem(&self, flags: u32, _item: Ref<IShellItem>) -> windows::core::Result<()> {
        // Without this flag the shell is about to destroy the item, not to recycle it:
        // the drive has no Recycle Bin, it is switched off, or the item is too large.
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn PostDeleteItem(&self, _flags: u32, _item: Ref<IShellItem>, result: HRESULT, recycled: Ref<IShellItem>) -> windows::core::Result<()> {
        if let (true, Some(item)) = (result.is_ok(), recycled.as_ref()) {
            // SAFETY: the shell hands over a string it allocated; it is copied and freed here.
            let path =
                unsafe { item.GetDisplayName(SIGDN_FILESYSPATH).ok().map(|name| (name.to_string(), CoTaskMemFree(Some(name.0.cast())))) };
            if let Ok(mut landed) = self.landed.lock() {
                *landed = path.and_then(|(text, ())| text.ok()).map(PathBuf::from);
            }
        }
        Ok(())
    }

    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Moves the file or folder at `path` to the Windows Recycle Bin, from where the user
/// can put it back. Nothing is ever destroyed here: where the item cannot be recycled
/// the call fails and the item stays. No window of the shell's is shown. Needs COM on
/// the calling thread; call it from a worker.
pub fn recycle(path: &Path) -> Result<()> {
    recycle_to(path).map(|_| ())
}

/// Recycles `path` and says where in the Recycle Bin it lies now.
fn recycle_to(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() {
        return Err(Error::new("only an absolute path can be recycled"));
    }
    let name = wide(path)?;
    let landed = Arc::new(Mutex::new(None));
    // SAFETY: the path is NUL-terminated and outlives the call that parses it. The
    // operation, the item and the sink are COM objects that release themselves; the
    // sink is only called back on this thread, inside PerformOperations.
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(FOF_ALLOWUNDO | FOF_NO_UI | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE)?;
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None)?;
        let sink: IFileOperationProgressSink = OnlyRecycle { landed: landed.clone() }.into();
        operation.DeleteItem(&item, &sink)?;
        operation.PerformOperations()?;
        if operation.GetAnyOperationsAborted()?.as_bool() {
            return Err(Error::new("the item could not be moved to the Recycle Bin"));
        }
    }
    let landed = landed.lock().ok().and_then(|mut landed| landed.take());
    landed.ok_or_else(|| Error::new("the item could not be moved to the Recycle Bin"))
}

/// Largest icon side asked of the shell, in pixels.
pub const MAX_ICON: u32 = 256;
/// Largest side of a whole picture of what is in a file: a tile of the wall of pictures
/// is filled by one, and a long strip has to be fetched large for its short side to
/// reach across the tile.
pub const MAX_THUMBNAIL: u32 = 1024;

/// The icon File Explorer shows for the file at `path`, `px` pixels square; or, for
/// `thumb`, the small picture of what is in the file that Explorer shows for pictures
/// and videos: it keeps the picture's proportions inside the square, and a file the
/// shell cannot picture comes back as its icon. `None` when there is no such file or the
/// shell has nothing for it. Needs COM on the calling thread, and reads the disk: call
/// it from a worker.
pub fn file_icon(path: &Path, px: u32, thumb: bool) -> Option<IconBitmap> {
    if !path.is_absolute() || !(8..=MAX_ICON).contains(&px) {
        return None;
    }
    asked_twice(path, px, thumb, thumb)
}

/// The picture of what is in the file at `path` as it is, to its edges, fitted into a
/// square of `px` pixels with its proportions kept: for whoever fills a shape of their
/// own with it. Otherwise as [`file_icon`] asked for a thumbnail.
pub fn file_picture(path: &Path, px: u32) -> Option<IconBitmap> {
    if !path.is_absolute() || !(8..=MAX_THUMBNAIL).contains(&px) {
        return None;
    }
    asked_twice(path, px, true, false)
}

/// Asked from several threads at once, the shell now and then refuses a picture it
/// hands over a moment later. One refusal is not taken for an answer.
fn asked_twice(path: &Path, px: u32, thumb: bool, rounded: bool) -> Option<IconBitmap> {
    shell_picture(path, px, thumb, rounded).or_else(|| {
        std::thread::sleep(std::time::Duration::from_millis(40));
        shell_picture(path, px, thumb, rounded)
    })
}

/// One request to the shell for the icon or the thumbnail of the file at `path`. A
/// thumbnail that is `rounded` gets the corners of a tile of its own.
fn shell_picture(path: &Path, px: u32, thumb: bool, rounded: bool) -> Option<IconBitmap> {
    let name = wide(path).ok()?;
    let side = px as i32;
    // SAFETY: the path is NUL-terminated and outlives the call. The bitmap the shell
    // returns is ours to delete, and is deleted exactly once; the device context is
    // created and deleted here. GetDIBits is told the exact size of the buffer it fills:
    // `width` × `height` pixels of four bytes, rows from the top.
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).ok()?;
        // A whole picture is a picture or nothing: an icon handed out in its place
        // would be stretched over a tile as if it were one.
        let flags = match (thumb, rounded) {
            (true, true) => SIIGBF_RESIZETOFIT,
            (true, false) => SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY,
            (false, _) => SIIGBF_ICONONLY,
        };
        let image = factory.GetImage(SIZE { cx: side, cy: side }, flags).ok()?;
        let mut shape = BITMAP::default();
        let described = GetObjectW(image.into(), size_of::<BITMAP>() as i32, Some((&raw mut shape).cast())) != 0;
        let (width, height) = (shape.bmWidth, shape.bmHeight.abs());
        // What comes back fits the square that was asked for, or it is not believed.
        let sane = described && (1..=side).contains(&width) && (1..=side).contains(&height);
        let mut bgra = vec![0u8; if sane { width as usize * height as usize * 4 } else { 0 }];
        let mut copied = 0;
        if sane {
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(None);
            copied = GetDIBits(dc, image, 0, height as u32, Some(bgra.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
        }
        let _ = DeleteObject(image.into());
        (copied == height && sane).then(|| {
            let mut bgra = premultiplied(bgra);
            if rounded {
                round_corners(&mut bgra, width as usize, height as usize, (px / 8) as usize);
            }
            IconBitmap { width: width as u32, height: height as u32, bgra }
        })
    }
}

/// Rounds the corners of a picture that fills its whole rectangle, as everything else in
/// the interface is rounded. One with transparency of its own, an icon above all, is
/// left as it is.
fn round_corners(bgra: &mut [u8], width: usize, height: usize, radius: usize) {
    let filled = bgra.len() == width * height * 4 && bgra.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255);
    let r = radius.min(width / 2).min(height / 2);
    if !filled || r == 0 {
        return;
    }
    for y in 0..r {
        for x in 0..r {
            // How far the middle of the pixel is from the middle of the corner's circle.
            let (dx, dy) = (r as f32 - x as f32 - 0.5, r as f32 - y as f32 - 0.5);
            let cover = (r as f32 + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            for (px, py) in [(x, y), (width - 1 - x, y), (x, height - 1 - y), (width - 1 - x, height - 1 - y)] {
                let at = (py * width + px) * 4;
                for channel in bgra.get_mut(at..at + 4).into_iter().flatten() {
                    *channel = (f32::from(*channel) * cover).round() as u8;
                }
            }
        }
    }
}

/// Makes the shell's pixels fit for the compositor, which wants colour already
/// multiplied by alpha; the shell hands icons out with the two kept apart. An icon from
/// before icons had transparency comes back with every alpha byte zero, which would
/// draw nothing: such an icon is taken as fully opaque.
fn premultiplied(mut bgra: Vec<u8>) -> Vec<u8> {
    let no_alpha = bgra.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0);
    // Colour above its own alpha cannot have been multiplied by it. Where there is none,
    // the pixels came multiplied already, as thumbnails do, and are left alone.
    let apart = bgra.as_chunks::<4>().0.iter().any(|pixel| pixel[..3].iter().any(|channel| *channel > pixel[3]));
    if !no_alpha && !apart {
        return bgra;
    }
    for pixel in bgra.as_chunks_mut::<4>().0 {
        if no_alpha {
            pixel[3] = 255;
        }
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    bgra
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: `id` is a valid folder id; the returned string is freed exactly once.
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(|path| take_shell_string(path)) }
}

/// A folder every Windows user already has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnownFolder {
    Music,
    Downloads,
    Documents,
    Pictures,
    Videos,
}

/// The folders Windows itself keeps for the user: the profile, the desktop and the
/// libraries, wherever they are on this machine.
pub fn system_folders() -> Vec<PathBuf> {
    let kept =
        [FOLDERID_Profile, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos];
    kept.iter().filter_map(known_folder).collect()
}

/// The known folders that exist on this machine, with where they are.
pub fn known_folders() -> Vec<(KnownFolder, PathBuf)> {
    [
        (KnownFolder::Music, FOLDERID_Music),
        (KnownFolder::Downloads, FOLDERID_Downloads),
        (KnownFolder::Documents, FOLDERID_Documents),
        (KnownFolder::Pictures, FOLDERID_Pictures),
        (KnownFolder::Videos, FOLDERID_Videos),
    ]
    .into_iter()
    .filter_map(|(kind, id)| Some((kind, known_folder(&id)?)))
    .filter(|(_, path)| path.is_dir())
    .collect()
}

fn appbar_message(message: u32, state: u32) -> usize {
    let mut data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        lParam: windows::Win32::Foundation::LPARAM(state as isize),
        ..Default::default()
    };
    // SAFETY: `data` is initialised and outlives the call.
    unsafe { SHAppBarMessage(message, &mut data) }
}

/// Whether the Windows taskbar hides itself.
pub fn taskbar_auto_hide() -> bool {
    appbar_message(ABM_GETSTATE, 0) as u32 & ABS_AUTOHIDE != 0
}

pub fn set_taskbar_auto_hide(on: bool) {
    appbar_message(ABM_SETSTATE, if on { ABS_AUTOHIDE } else { 0 });
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Loftbar";

/// The command Windows runs at sign-in: this executable, quoted.
fn autostart_command() -> Result<String> {
    Ok(format!("\"{}\"", std::env::current_exe()?.display()))
}

/// Whether Loftbar starts with Windows, from this very executable. Installed from
/// Microsoft Store, it is the package's startup task that starts it.
pub fn autostart() -> bool {
    if crate::package::packaged() {
        return crate::package::startup_task_enabled();
    }
    let stored = CURRENT_USER.open(RUN_KEY).and_then(|key| key.get_string(RUN_VALUE)).ok();
    stored.is_some() && stored == autostart_command().ok()
}

pub fn set_autostart(on: bool) -> Result<()> {
    if crate::package::packaged() {
        return crate::package::set_startup_task(on);
    }
    let key = CURRENT_USER.create(RUN_KEY)?;
    if on {
        key.set_string(RUN_VALUE, &autostart_command()?)?;
    } else if key.get_string(RUN_VALUE).is_ok() {
        key.remove_value(RUN_VALUE)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of one colour, `width` × `height`, written as the plainest file there
    /// is for one: a bitmap of three bytes a pixel.
    fn bitmap_file(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
        let row = (width * 3).div_ceil(4) * 4;
        let pixels = row * height;
        let mut file = Vec::with_capacity(54 + pixels as usize);
        file.extend_from_slice(b"BM");
        file.extend_from_slice(&(54 + pixels).to_le_bytes());
        file.extend_from_slice(&[0; 4]);
        file.extend_from_slice(&54u32.to_le_bytes());
        file.extend_from_slice(&40u32.to_le_bytes());
        file.extend_from_slice(&width.to_le_bytes());
        file.extend_from_slice(&height.to_le_bytes());
        file.extend_from_slice(&[1, 0, 24, 0]);
        file.extend_from_slice(&[0; 4]);
        file.extend_from_slice(&pixels.to_le_bytes());
        file.extend_from_slice(&[0; 16]);
        file.resize(54 + pixels as usize, 0x90);
        let path = dir.join(name);
        std::fs::write(&path, file).expect("written");
        path
    }

    /// A directory of a test's own, removed with what is in it at the end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("loftbar-shell-{name}-{}", std::process::id()));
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

    #[test]
    fn a_whole_picture_keeps_its_proportions_and_its_corners() {
        let _com = com_apartment();
        let scratch = Scratch::new("whole");
        let path = bitmap_file(&scratch.0, "wide.bmp", 256, 128);

        let whole = file_picture(&path, 64).expect("a picture of the picture");
        assert_eq!((whole.width, whole.height), (64, 32), "fitted into the square, twice as wide as tall still");
        assert_eq!(whole.bgra[3], 255, "to its very corner: whoever shows it gives it a shape");

        let tile = file_icon(&path, 64, true).expect("a thumbnail of the picture");
        assert_eq!(tile.bgra[3], 0, "the thumbnail of a tile has its corners rounded");
    }

    #[test]
    fn a_file_without_a_picture_of_itself_has_no_whole_picture() {
        let _com = com_apartment();
        let scratch = Scratch::new("none");
        let path = scratch.0.join("words.txt");
        std::fs::write(&path, "words").expect("written");
        assert!(file_picture(&path, 64).is_none(), "an icon is not handed out in a picture's place");
        assert!(file_icon(&path, 64, true).is_some(), "as it is where a tile shows whatever the file has");
    }

    #[test]
    fn a_whole_picture_may_be_larger_than_an_icon_but_not_without_end() {
        let _com = com_apartment();
        let scratch = Scratch::new("large");
        let path = bitmap_file(&scratch.0, "tall.bmp", 400, 1200);
        let whole = file_picture(&path, 600).expect("larger than any icon");
        assert_eq!((whole.width, whole.height), (200, 600));
        assert!(file_icon(&path, 600, true).is_none(), "an icon is never asked for at that size");
        assert!(file_picture(&path, MAX_THUMBNAIL + 1).is_none());
        assert!(file_picture(Path::new("tall.bmp"), 64).is_none(), "nor for a path that does not say where it is");
    }

    #[test]
    fn an_icon_without_transparency_is_made_opaque() {
        assert_eq!(premultiplied(vec![1, 2, 3, 0, 4, 5, 6, 0]), [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn colour_is_multiplied_by_alpha() {
        assert_eq!(
            premultiplied(vec![255, 100, 0, 255, 255, 100, 0, 128, 255, 100, 0, 0]),
            [255, 100, 0, 255, 128, 50, 0, 128, 0, 0, 0, 0]
        );
    }

    #[test]
    fn the_listed_version_follows_the_program_only_for_its_own_install() {
        let key = format!("Software\\Loftbar.Test.{}", std::process::id());
        let entry = CURRENT_USER.create(&key).expect("a scratch key");
        entry.set_string("InstallLocation", "C:\\Apps\\Loftbar\\").expect("written");
        entry.set_string("DisplayVersion", "0.2.0").expect("written");
        let listed = || CURRENT_USER.open(&key).and_then(|entry| entry.get_string("DisplayVersion")).expect("readable");

        note_installed_version(&key, Path::new("D:\\Elsewhere"), "0.3.0");
        assert_eq!(listed(), "0.2.0", "another copy's entry is left alone");
        note_installed_version(&key, Path::new("c:\\apps\\loftbar"), "0.3.0");
        assert_eq!(listed(), "0.3.0");
        note_installed_version("Software\\Loftbar.Test.Missing", Path::new("C:\\Apps\\Loftbar"), "0.3.0");
        assert!(CURRENT_USER.open("Software\\Loftbar.Test.Missing").is_err(), "no entry is made where there was none");
        CURRENT_USER.remove_tree(&key).expect("removed");
    }

    #[test]
    fn only_absolute_paths_are_shown_in_explorer() {
        assert!(reveal(Path::new("relative.txt")).is_err());
        assert!(reveal(Path::new("C:\\no-such-folder-7c1f\\nothing.xyz")).is_err());
    }

    #[test]
    fn only_https_addresses_are_handed_to_the_browser() {
        for refused in
            ["", "http://example.com", "file:///C:/Windows/notepad.exe", "C:\\Windows\\notepad.exe", "https://a b", "https://a\nb"]
        {
            assert!(open_url(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn icons_are_fetched_only_for_absolute_paths_and_sane_sizes() {
        assert_eq!(file_icon(Path::new("relative.txt"), 32, false), None);
        assert_eq!(file_icon(Path::new("C:\\Windows\\explorer.exe"), 4, false), None);
        assert_eq!(file_icon(Path::new("C:\\Windows\\explorer.exe"), 100_000, true), None);
    }

    #[test]
    fn a_program_has_an_icon_of_the_size_asked_for() {
        let _com = com_apartment();
        let icon = file_icon(Path::new("C:\\Windows\\explorer.exe"), 32, false).expect("Explorer has an icon");
        assert_eq!((icon.width, icon.height), (32, 32));
        assert_eq!(icon.bgra.len(), 32 * 32 * 4);
        assert!(icon.bgra.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0), "something is drawn");
        assert!(
            icon.bgra.as_chunks::<4>().0.iter().all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]),
            "colour is premultiplied by alpha"
        );
    }

    #[test]
    fn pixels_that_came_multiplied_are_not_multiplied_again() {
        let multiplied = vec![128, 50, 0, 128, 0, 0, 0, 0, 200, 200, 200, 255];
        assert_eq!(premultiplied(multiplied.clone()), multiplied);
    }

    #[test]
    fn a_picture_that_fills_its_rectangle_gets_rounded_corners_and_an_icon_does_not() {
        let (w, h) = (16, 10);
        let mut photo = vec![255u8; w * h * 4];
        round_corners(&mut photo, w, h, 4);
        let alpha = |pixels: &[u8], x: usize, y: usize| pixels[(y * w + x) * 4 + 3];
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            assert!(alpha(&photo, x, y) < 40, "corner {x},{y} is cut away");
        }
        assert_eq!((alpha(&photo, 8, 5), alpha(&photo, 4, 0), alpha(&photo, 0, 4)), (255, 255, 255), "the rest is whole");
        assert!(photo.as_chunks::<4>().0.iter().all(|p| p[0] <= p[3]), "still multiplied by alpha");

        let mut icon = vec![255u8; w * h * 4];
        icon[3] = 0;
        let before = icon.clone();
        round_corners(&mut icon, w, h, 4);
        assert_eq!(icon, before, "something with transparency of its own is left alone");
    }

    #[test]
    fn a_picture_is_fetched_as_a_small_picture_of_itself_with_its_proportions_kept() {
        let _com = com_apartment();
        // A bitmap twice as wide as it is tall, written by hand: 8 × 4 pixels of plain red.
        let (w, h) = (8u32, 4u32);
        let mut bmp = Vec::new();
        let pixels = w * h * 4;
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(54 + pixels).to_le_bytes());
        bmp.extend_from_slice(&[0; 4]);
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&(w as i32).to_le_bytes());
        bmp.extend_from_slice(&(h as i32).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&32u16.to_le_bytes());
        bmp.extend_from_slice(&[0; 24]);
        for _ in 0..w * h {
            bmp.extend_from_slice(&[0, 0, 255, 255]);
        }
        let path = std::env::temp_dir().join(format!("loftbar-thumb-{}.bmp", std::process::id()));
        std::fs::write(&path, bmp).expect("the picture is written");
        let thumb = file_icon(&path, 64, true);
        let _ = std::fs::remove_file(&path);
        let thumb = thumb.expect("a picture has a thumbnail, or at least an icon");
        assert!(thumb.width <= 64 && thumb.height <= 64 && thumb.bgra.len() == (thumb.width * thumb.height * 4) as usize);
        assert!(thumb.bgra.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0), "something is drawn");
    }

    #[test]
    fn a_recycled_file_leaves_its_place_and_lies_in_the_recycle_bin() {
        let _com = com_apartment();
        let path = std::env::temp_dir().join(format!("loftbar-recycle-{}.txt", std::process::id()));
        std::fs::write(&path, "to be recycled").expect("the file is written");
        let landed = recycle_to(&path).expect("a file on the system drive can be recycled");
        assert!(!path.exists(), "it is gone from where it was");
        assert_eq!(std::fs::read_to_string(&landed).expect("it lies in the Recycle Bin"), "to be recycled");

        // The test tidies up after itself: the item, and the note the Recycle Bin keeps
        // beside it under the same name with an I in place of the R.
        let note = landed.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix("$R")).map(|rest| format!("$I{rest}"));
        let _ = std::fs::remove_file(&landed);
        if let Some(note) = note {
            let _ = std::fs::remove_file(landed.with_file_name(note));
        }
    }

    #[test]
    fn nothing_is_recycled_that_is_not_there_or_not_named_in_full() {
        let _com = com_apartment();
        assert!(recycle(Path::new("relative.txt")).is_err());
        assert!(recycle(Path::new("C:\\no-such-folder-7c1f\\nothing.xyz")).is_err());
    }

    #[test]
    fn a_file_that_is_not_there_has_no_icon() {
        let _com = com_apartment();
        assert_eq!(file_icon(Path::new("C:\\no-such-folder-7c1f\\nothing.xyz"), 32, false), None);
    }

    #[test]
    fn windows_has_a_name_for_every_kind_of_file_and_none_for_what_is_no_extension() {
        let text = type_name(".txt", false).expect("a name for text files");
        assert!(!text.is_empty());
        assert_ne!(type_name("", true).expect("a name for folders"), text);
        assert!(
            type_name(".loftbar-no-such-kind", false).is_some_and(|name| !name.is_empty()),
            "an unknown kind is named after its letters"
        );
        assert_eq!(type_name(&format!(".{}", "x".repeat(80)), false), None);
        assert_eq!(type_name(".txt\\..\\other", false), None);
    }

    #[test]
    fn the_clock_of_the_place_is_within_a_day_of_universal_time_and_whole_quarters_of_an_hour() {
        // 7 September 2025, 12:00 universal, as the file system counts.
        let moment = (1_757_246_400u64 + 11_644_473_600) * 10_000_000;
        let ahead = local_shift(moment);
        assert!(ahead.abs() <= 14 * 3600 && ahead % 900 == 0, "{ahead}");
        assert_eq!(local_shift(u64::MAX), 0, "a moment Windows cannot name");
    }
}
