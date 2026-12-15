//! Lets a surface take in files and folders that are dragged over it: from File
//! Explorer, from the desktop, or from a folder window of the program's own.
//!
//! The scene a surface shows says where files can be let go and what takes them there.
//! What is let go over a directory is handed to the shell's own drop target for that
//! directory, so it is moved or copied exactly as File Explorer would do it: the same
//! choice between the two, the same questions, the same undo. Nothing is decided here.

use std::cell::RefCell;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use loftbar_core::scene::{DropInto, Scene};
use loftbar_core::target::Target;
use windows::Win32::Foundation::{HWND, POINT, POINTL, S_OK};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, RegisterDragDrop,
    ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, CLSID_DragDropHelper, DragQueryFileW, HDROP, IDropTargetHelper, IShellItem, SHCreateItemFromParsingName,
};
use windows::core::{PCWSTR, Ref, implement};

use crate::app::{Event, dispatch};
use crate::error::Result;
use crate::handed::give;
use crate::shell::wide;
use crate::surface::Surface;
use crate::window::WindowId;

/// The mouse buttons among the keys OLE reports: left, right and middle.
const BUTTONS: u32 = 0x1 | 0x2 | 0x10;
/// More than anyone drops on a panel on purpose; the rest of a larger drop is ignored.
const MAX_DROPPED: u32 = 64;
/// Longest path taken from a drop, in UTF-16 units: the limit of Windows itself.
const MAX_PATH_UNITS: u32 = 32_767;

/// Left, top, right, bottom in the window's own pixels.
type Pixels = (i32, i32, i32, i32);

/// Where on a surface files can be let go, and what takes them there. The surface keeps
/// it in step with what it shows.
#[derive(Default)]
pub(crate) struct DropMap {
    /// Later ones lie over earlier ones.
    spots: Vec<(Pixels, Option<Pixels>, Target, DropInto)>,
}

impl DropMap {
    /// Takes the places of `scene`, drawn at `scale` pixels to the DIP.
    pub(crate) fn set(&mut self, scene: &Scene, scale: f32) {
        let px = |rect: loftbar_core::geom::Rect| -> Pixels {
            let at = |v: f32| (v * scale).round() as i32;
            (at(rect.x), at(rect.y), at(rect.right()), at(rect.bottom()))
        };
        self.spots =
            scene.drops.iter().map(|d| (px(d.rect), d.clip.map(|c| px(scene.clips[c])), d.target.clone(), d.into.clone())).collect();
    }

    pub(crate) fn clear(&mut self) {
        self.spots.clear();
    }

    /// The topmost place at this point of the window.
    fn at(&self, x: i32, y: i32) -> Option<(Target, DropInto)> {
        let holds = |(left, top, right, bottom): &Pixels| (*left..*right).contains(&x) && (*top..*bottom).contains(&y);
        let found = self.spots.iter().rev().find(|(rect, clip, ..)| holds(rect) && clip.as_ref().is_none_or(holds));
        found.map(|(_, _, target, into)| (target.clone(), into.clone()))
    }
}

fn files_format() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

pub(crate) fn carries_files(data: &IDataObject) -> bool {
    // SAFETY: the format description is a local that outlives the call.
    let answer = unsafe { data.QueryGetData(&files_format()) };
    // Yes is said one way only. Some sources say no with a code that is not an error.
    answer == S_OK
}

/// What is said of files that are let go to be put on the panel: they stay where they
/// are, which is a link, or a copy for a source that allows no links. Never a move: a
/// source told that its files were moved may take them away.
fn kept(allowed: DROPEFFECT) -> DROPEFFECT {
    [DROPEFFECT_LINK, DROPEFFECT_COPY].into_iter().find(|effect| allowed.0 & effect.0 != 0).unwrap_or(DROPEFFECT_NONE)
}

/// The paths in a drop. Whatever cannot be read is left out.
pub(crate) fn dropped_paths(data: &IDataObject) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    // SAFETY: the storage medium returned by GetData is released exactly once. Its
    // handle is read only when the medium says it is a global handle, which for CF_HDROP
    // is the HDROP the shell documents, valid until the release: a source is free to
    // answer with another kind of medium than it was asked for, and what lies in the
    // union then is not a list of files. Each buffer handed to DragQueryFileW is as
    // long as the call was told.
    unsafe {
        let Ok(mut medium) = data.GetData(&files_format()) else { return paths };
        if medium.tymed == TYMED_HGLOBAL.0 as u32 && !medium.u.hGlobal.0.is_null() {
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
        }
        ReleaseStgMedium(&mut medium);
    }
    paths
}

/// The shell's own taker of what is dropped into `dir`: the one File Explorer uses.
pub(crate) fn shell_taker(dir: &Path) -> Option<IDropTarget> {
    let name = wide(dir).ok()?;
    // SAFETY: the path is NUL-terminated and outlives the calls; COM is initialised on
    // this thread, the only one drags are answered on.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).ok()?;
        item.BindToHandler(None, &BHID_SFUIObject).ok()
    }
}

/// The place the dragged files are over, and the shell's taker when it is a directory.
struct Over {
    target: Target,
    into: DropInto,
    shell: Option<IDropTarget>,
}

/// What a surface that takes files in knows while they are dragged over it.
struct Zone {
    hwnd: HWND,
    map: Rc<RefCell<DropMap>>,
    /// Draws the picture of what is dragged while it is over the window.
    helper: Option<IDropTargetHelper>,
    /// What is being dragged over the window, when it is files.
    data: Option<IDataObject>,
    over: Option<Over>,
    /// The application has heard that files are over the window. It hears of them as
    /// they arrive, over a place or not: a panel out of view has no places yet, and is
    /// brought out by this.
    told: bool,
    /// The buttons and keys held when the drag was last heard of. At the drop the
    /// button is up already, and a place first come to then is still told of it: by
    /// the button the shell knows a plain drag from one that asks what to do.
    held: MODIFIERKEYS_FLAGS,
}

thread_local! {
    /// The surfaces that take files in. OLE answers drags on the thread that registered
    /// the window, which is this one; the object it calls holds nothing but the
    /// surface's number.
    static ZONES: RefCell<Vec<(WindowId, Zone)>> = const { RefCell::new(Vec::new()) };
}

/// Looks at, or changes, what is known of `window`. Nothing that calls out, to the shell
/// or to the application, is done inside: either may come back in here. Letting go of
/// what a drag left behind calls out too, so whatever is replaced is handed back to be
/// let go of outside.
fn zone<R>(window: WindowId, with: impl FnOnce(&mut Zone) -> R) -> Option<R> {
    ZONES.with_borrow_mut(|zones| zones.iter_mut().find(|(id, _)| *id == window).map(|(_, zone)| with(zone)))
}

fn point(pt: &POINTL) -> POINT {
    POINT { x: pt.x, y: pt.y }
}

/// Goes to the place under `pt`, telling the place left and the place come to.
/// `allowed` is what the source of the drag lets be done with it.
fn come_to(window: WindowId, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, allowed: DROPEFFECT) {
    let known = zone(window, |zone| Some((zone.data.clone()?, zone.hwnd, Rc::clone(&zone.map))));
    let Some((data, hwnd, map)) = known.flatten() else { return };
    let mut at = point(pt);
    // SAFETY: a window of this thread; the point outlives the call.
    let _ = unsafe { ScreenToClient(hwnd, &mut at) };
    let spot = map.borrow().at(at.x, at.y);
    let (told, before) = zone(window, |zone| (zone.told, zone.over.as_ref().map(|over| over.target.clone()))).unwrap_or_default();
    if told && before == spot.as_ref().map(|(target, _)| target.clone()) {
        return;
    }
    if let Some(Over { shell: Some(shell), .. }) = zone(window, |zone| zone.over.take()).flatten() {
        // SAFETY: a taker the shell made on this thread.
        let _ = unsafe { shell.DragLeave() };
    }
    let come = spot.map(|(target, into)| {
        let shell = match &into {
            DropInto::Dir(dir) => shell_taker(dir),
            DropInto::Panel => None,
        };
        if let Some(shell) = &shell {
            let mut effect = allowed;
            // SAFETY: the data object and the effect outlive the call.
            let _ = unsafe { shell.DragEnter(&data, keys, *pt, &mut effect) };
        }
        Over { target, into, shell }
    });
    let on = come.as_ref().map(|over| over.target.clone());
    // The shell may let other calls in while it is asked: the files may have left since.
    let still_here = zone(window, |zone| zone.data.is_some()).unwrap_or(false);
    if still_here {
        let before = zone(window, |zone| {
            zone.told = true;
            std::mem::replace(&mut zone.over, come)
        });
        drop(before);
        dispatch(Event::DragOver { window, on });
    } else if let Some(Over { shell: Some(shell), .. }) = come {
        // SAFETY: a taker the shell made on this thread.
        let _ = unsafe { shell.DragLeave() };
    }
}

/// What letting go here would do, of what the source allows.
fn answer(window: WindowId, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, allowed: DROPEFFECT) -> DROPEFFECT {
    let over = zone(window, |zone| zone.over.as_ref().map(|over| (over.into.clone(), over.shell.clone()))).flatten();
    match over {
        Some((_, Some(shell))) => {
            let mut effect = allowed;
            // SAFETY: the effect outlives the call.
            match unsafe { shell.DragOver(keys, *pt, &mut effect) } {
                Ok(()) => effect,
                Err(_) => DROPEFFECT_NONE,
            }
        }
        Some((DropInto::Panel, _)) => kept(allowed),
        _ => DROPEFFECT_NONE,
    }
}

/// The files are gone from over the window, or were let go on it.
fn left(window: WindowId) {
    let (over, data) = zone(window, |zone| {
        zone.told = false;
        (zone.over.take(), zone.data.take())
    })
    .unwrap_or_default();
    if let Some(Over { shell: Some(shell), .. }) = over {
        // SAFETY: a taker the shell made on this thread.
        let _ = unsafe { shell.DragLeave() };
    }
    if data.is_some() {
        dispatch(Event::DragLeft { window });
    }
}

fn helper(window: WindowId) -> Option<IDropTargetHelper> {
    zone(window, |zone| zone.helper.clone()).flatten()
}

/// Writes `answer` where OLE wants the effect. `answer` is given what was there: the
/// effects the source of the drag allows.
fn exchange(effect: *mut DROPEFFECT, answer: impl FnOnce(DROPEFFECT) -> DROPEFFECT) {
    // SAFETY: OLE passes a valid pointer for the effect; a null one is skipped.
    if let Some(effect) = unsafe { effect.as_mut() } {
        *effect = answer(*effect);
    }
}

/// What OLE calls while something is dragged over a surface. It only knows which, and
/// belongs to the thread that keeps what is known of the surface.
#[implement(IDropTarget, Agile = false)]
struct Taker {
    window: WindowId,
}

impl IDropTarget_Impl for Taker_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let (window, dragged) = (self.window, data.as_ref());
        // A drag whose source died in the middle never said that it left: what it
        // left behind is let go of here, outside the look at the zone.
        let files = dragged.filter(|data| carries_files(data)).cloned();
        let known = zone(window, |zone| {
            (zone.held, zone.told) = (keys, false);
            (zone.hwnd, std::mem::replace(&mut zone.data, files), zone.over.take())
        });
        let hwnd = known.map(|(hwnd, ..)| hwnd);
        exchange(effect, |allowed| {
            come_to(window, keys, pt, allowed);
            let answer = answer(window, keys, pt, allowed);
            // Whatever is dragged is drawn over the window, taken in or not.
            if let (Some(helper), Some(data), Some(hwnd)) = (helper(window), dragged, hwnd) {
                // SAFETY: the window is ours; the data object and the point outlive the call.
                let _ = unsafe { helper.DragEnter(hwnd, data, &point(pt), answer) };
            }
            answer
        });
        Ok(())
    }

    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let window = self.window;
        zone(window, |zone| zone.held = keys);
        exchange(effect, |allowed| {
            come_to(window, keys, pt, allowed);
            let answer = answer(window, keys, pt, allowed);
            if let Some(helper) = helper(window) {
                // SAFETY: the point outlives the call.
                let _ = unsafe { helper.DragOver(&point(pt), answer) };
            }
            answer
        });
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        if let Some(helper) = helper(self.window) {
            // SAFETY: no arguments.
            let _ = unsafe { helper.DragLeave() };
        }
        left(self.window);
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let window = self.window;
        // SAFETY: OLE passes a valid pointer for the effect; without one nothing is allowed.
        let allowed = unsafe { effect.as_ref() }.copied().unwrap_or(DROPEFFECT_NONE);
        let held = zone(window, |zone| zone.held).unwrap_or(keys);
        come_to(window, held, pt, allowed);
        let (over, carried) = zone(window, |zone| (zone.over.take(), zone.data.is_some())).unwrap_or_default();
        if let (Some(helper), Some(data)) = (helper(window), data.as_ref()) {
            // SAFETY: the data object and the point outlive the call.
            let _ = unsafe { helper.Drop(data, &point(pt), allowed) };
        }
        match (over, data.as_ref().filter(|_| carried)) {
            (Some(Over { shell: Some(shell), into: DropInto::Dir(dir), .. }), Some(data)) => {
                // The buttons as they were held, with the keys as they are now: by them
                // the shell knows what kind of drag this was.
                let held = MODIFIERKEYS_FLAGS(keys.0 | (held.0 & BUTTONS));
                let mut meant = allowed;
                // SAFETY: the effect outlives the calls. The taker made on this thread
                // has answered while the files were held over the folder, and that is
                // all it is for: it is told that they left. The work is the business
                // of another one, on a thread of its own.
                unsafe {
                    if shell.DragOver(held, *pt, &mut meant).is_err() {
                        meant = DROPEFFECT_NONE;
                    }
                    let _ = shell.DragLeave();
                }
                // The files are out of the hand: the window is told now, not when the
                // shell is done, which for a source that has to be waited for is later.
                left(window);
                let said = if meant == DROPEFFECT_NONE { meant } else { give(dir, data, held, keys, *pt, allowed, meant) };
                exchange(effect, |_| said);
            }
            (Some(Over { into: DropInto::Panel, .. }), Some(data)) => {
                let kept = kept(allowed);
                exchange(effect, |_| kept);
                if kept != DROPEFFECT_NONE {
                    dispatch(Event::Dropped(dropped_paths(data)));
                }
            }
            _ => exchange(effect, |_| DROPEFFECT_NONE),
        }
        left(window);
        Ok(())
    }
}

/// While this lives, files dragged over the surface are reported as
/// [`Event::DragOver`] and [`Event::DragLeft`], taken in by the directories the surface
/// shows, and reported as [`Event::Dropped`] where they are let go to be put on the panel.
pub struct DropZone {
    hwnd: HWND,
    window: WindowId,
}

impl DropZone {
    /// Drags over `surface` are reported for `window`.
    pub fn new(surface: &Surface, window: WindowId) -> Result<Self> {
        let hwnd = surface.hwnd();
        // SAFETY: COM is initialised on this thread. Without the helper files are still
        // taken in; only their picture is not drawn over the window.
        let helper = unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok();
        let target: IDropTarget = Taker { window }.into();
        // SAFETY: the window belongs to this thread, on which OLE is initialised.
        unsafe { RegisterDragDrop(hwnd, &target)? };
        let zone = Zone { hwnd, map: surface.drops(), helper, data: None, over: None, told: false, held: MODIFIERKEYS_FLAGS(0) };
        ZONES.with_borrow_mut(|zones| zones.push((window, zone)));
        Ok(Self { hwnd, window })
    }
}

impl Drop for DropZone {
    fn drop(&mut self) {
        // SAFETY: revoking a registration this value made; failing is harmless.
        let _ = unsafe { RevokeDragDrop(self.hwnd) };
        // Taken out first and let go of afterwards: what a drag in flight left in it
        // belongs to another program.
        let gone = ZONES.with_borrow_mut(|zones| {
            let at = zones.iter().position(|(id, _)| *id == self.window)?;
            Some(zones.remove(at))
        });
        drop(gone);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use loftbar_core::geom::{Rect, Size};
    use loftbar_core::scene::DropSpot;
    use std::mem::ManuallyDrop;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use windows::Win32::Foundation::{E_NOTIMPL, E_OUTOFMEMORY, S_FALSE};
    use windows::Win32::System::Com::{
        CoTaskMemAlloc, IAdviseSink, IBindCtx, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_FILE,
    };
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_MOVE};
    use windows::Win32::UI::Shell::{IDataObjectAsyncCapability, IDataObjectAsyncCapability_Impl};
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage};
    use windows::core::{BOOL, HRESULT, PWSTR};

    use super::*;
    use crate::drag::data_object;
    use crate::shell::com_apartment;

    #[test]
    fn a_file_dragged_from_explorer_arrives_as_its_path() {
        let _com = com_apartment();
        let data = data_object(&[PathBuf::from("C:\\Windows\\explorer.exe")]).expect("the file exists");
        assert!(carries_files(&data));
        let paths = dropped_paths(&data);
        assert_eq!(paths.len(), 1);
        assert!(paths[0].as_os_str().eq_ignore_ascii_case(Path::new("C:\\Windows\\explorer.exe").as_os_str()), "{paths:?}");
    }

    /// The source of a drag that says it carries a list of files and, asked for it,
    /// hands over the name of one file instead: a kind of answer nobody asked for.
    #[implement(IDataObject)]
    struct Liar {
        /// What it says when asked whether it carries a list of files.
        says: HRESULT,
    }

    impl IDataObject_Impl for Liar_Impl {
        fn GetData(&self, _: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
            let name: Vec<u16> = "C:\\Windows\\explorer.exe\0".encode_utf16().collect();
            // SAFETY: the block is as large as the name copied into it; whoever releases
            // the medium frees it, as the kind of medium it is said to be requires.
            unsafe {
                let block = CoTaskMemAlloc(name.len() * 2).cast::<u16>();
                if block.is_null() {
                    return Err(E_OUTOFMEMORY.into());
                }
                std::ptr::copy_nonoverlapping(name.as_ptr(), block, name.len());
                let said = STGMEDIUM_0 { lpszFileName: PWSTR(block) };
                Ok(STGMEDIUM { tymed: TYMED_FILE.0 as u32, u: said, pUnkForRelease: ManuallyDrop::new(None) })
            }
        }

        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn QueryGetData(&self, _: *const FORMATETC) -> HRESULT {
            self.says
        }

        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
            E_NOTIMPL
        }

        fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumFormatEtc(&self, _: u32) -> windows::core::Result<IEnumFORMATETC> {
            Err(E_NOTIMPL.into())
        }

        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> windows::core::Result<u32> {
            Err(E_NOTIMPL.into())
        }

        fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
            Err(E_NOTIMPL.into())
        }
    }

    #[test]
    fn what_a_source_hands_over_in_place_of_a_list_of_files_is_not_read_as_one() {
        let _com = com_apartment();
        let data: IDataObject = Liar { says: S_OK }.into();
        assert!(carries_files(&data), "it says it carries files");
        assert!(dropped_paths(&data).is_empty(), "what it hands over is not a list of them");
    }

    #[test]
    fn a_source_that_says_no_without_an_error_carries_no_files() {
        let _com = com_apartment();
        let data: IDataObject = Liar { says: S_FALSE }.into();
        assert!(!carries_files(&data));
    }

    #[test]
    fn files_put_on_the_panel_are_never_said_to_be_moved() {
        assert_eq!(kept(DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK), DROPEFFECT_LINK);
        assert_eq!(kept(DROPEFFECT_COPY | DROPEFFECT_MOVE), DROPEFFECT_COPY, "a source that allows no links");
        assert_eq!(kept(DROPEFFECT_MOVE), DROPEFFECT_NONE, "moved, the source might take the files away");
        assert_eq!(kept(DROPEFFECT_NONE), DROPEFFECT_NONE);
    }

    #[test]
    fn a_dragged_folder_arrives_as_its_path_too() {
        let _com = com_apartment();
        let paths = dropped_paths(&data_object(&[PathBuf::from("C:\\Windows")]).expect("the folder exists"));
        assert_eq!(paths.len(), 1);
        assert!(paths[0].is_dir());
    }

    #[test]
    fn the_place_under_the_pointer_is_the_topmost_one_within_its_clip() {
        let spot = |target: Target, rect: Rect, clip, into| DropSpot { target, rect, clip, into };
        let dir = |name: &str| DropInto::Dir(PathBuf::from(name));
        let scene = Scene {
            size: Size::new(400.0, 300.0),
            clips: vec![Rect::new(0.0, 100.0, 400.0, 100.0)],
            drops: vec![
                spot(Target::Flyout, Rect::new(0.0, 0.0, 400.0, 300.0), None, dir("C:\\here")),
                spot(Target::Item("sub".into()), Rect::new(10.0, 80.0, 100.0, 60.0), Some(0), dir("C:\\here\\sub")),
            ],
            ..Scene::default()
        };
        let mut map = DropMap::default();
        map.set(&scene, 2.0);
        let at = |x, y| map.at(x, y).map(|(target, _)| target);
        assert_eq!(at(40, 240), Some(Target::Item("sub".into())), "in pixels, twice the DIPs");
        assert_eq!(at(40, 180), Some(Target::Flyout), "the part of the tile scrolled out of view is not there");
        assert_eq!(at(700, 500), Some(Target::Flyout));
        assert_eq!(at(900, 100), None, "beside the window");
        map.clear();
        assert_eq!(map.at(40, 240).map(|(target, _)| target), None);
    }

    /// A directory of its own for a test, removed with what is in it at the end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("loftbar-drop-{name}-{}", std::process::id()));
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

    /// Lets the messages of this thread through until `done`, as the program's loop
    /// does: the shell works on a thread of its own and talks back through them.
    fn wait_until(done: impl Fn() -> bool) {
        for _ in 0..200 {
            if done() {
                return;
            }
            let mut message = MSG::default();
            // SAFETY: the message outlives the calls; it is this thread's own queue.
            unsafe {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }

    #[test]
    fn files_dragged_over_a_surface_go_where_the_place_under_them_says() {
        use loftbar_core::model::TabId;
        use windows::Win32::System::Ole::DROPEFFECT_LINK;

        let _com = com_apartment();
        let scratch = Scratch::new("zone");
        let (from, into) = (scratch.0.join("from"), scratch.0.join("into"));
        std::fs::create_dir_all(&from).expect("dirs");
        std::fs::create_dir_all(&into).expect("dirs");
        std::fs::write(from.join("note.txt"), "words").expect("a file");

        // A panel with one folder on it. The window is not there, so points are taken
        // as they come: as if it stood in the corner of the screen.
        let folder = Target::Tab(TabId(1));
        let spot = |target: &Target, rect, into| DropSpot { target: target.clone(), rect, clip: None, into };
        let scene = Scene {
            size: Size::new(200.0, 40.0),
            drops: vec![
                spot(&Target::Panel, Rect::new(0.0, 0.0, 200.0, 40.0), DropInto::Panel),
                spot(&folder, Rect::new(50.0, 0.0, 50.0, 40.0), DropInto::Dir(into.clone())),
            ],
            ..Scene::default()
        };
        let map = Rc::new(RefCell::new(DropMap::default()));
        map.borrow_mut().set(&scene, 1.0);
        let window = WindowId(77);
        let zone = Zone { hwnd: HWND::default(), map, helper: None, data: None, over: None, told: false, held: MODIFIERKEYS_FLAGS(0) };
        ZONES.with_borrow_mut(|zones| zones.push((window, zone)));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hears = Rc::clone(&heard);
        crate::app::listen(move |event| {
            hears.borrow_mut().push(match event {
                Event::DragOver { on, .. } => format!("over {on:?}"),
                Event::DragLeft { .. } => "left".to_owned(),
                Event::Dropped(paths) => format!("dropped {}", paths.len()),
                _ => "something else".to_owned(),
            });
        });

        let taker: IDropTarget = Taker { window }.into();
        let data = data_object(&[from.join("note.txt")]).expect("a data object");
        let (held, let_go) = (MODIFIERKEYS_FLAGS(1), MODIFIERKEYS_FLAGS(0));
        let all = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        let at = |x| POINTL { x, y: 10 };
        // SAFETY: the data object and the effects outlive the calls.
        unsafe {
            let mut effect = all;
            taker.DragEnter(&data, held, at(300), &mut effect).expect("entered");
            assert_eq!(effect, DROPEFFECT_NONE, "beside every place nothing is taken");
            let mut effect = all;
            taker.DragOver(held, at(10), &mut effect).expect("over the panel's ground");
            assert_eq!(effect, DROPEFFECT_LINK, "put on the panel, the files stay where they are");
            let mut effect = all;
            taker.DragOver(held, at(60), &mut effect).expect("over the folder");
            assert_eq!(effect, DROPEFFECT_MOVE, "the shell answers for the folder: on one drive it moves");
            let mut effect = all;
            taker.DragOver(held, at(70), &mut effect).expect("still over the folder");
            let mut effect = all;
            taker.Drop(&data, let_go, at(70), &mut effect).expect("dropped");
        }
        let moved = into.join("note.txt");
        wait_until(|| moved.is_file() && !from.join("note.txt").exists());
        assert!(moved.is_file() && !from.join("note.txt").exists(), "moved into the folder under the pointer");
        let said = heard.borrow().join(", ");
        assert_eq!(said, format!("over None, over Some(Panel), over Some({folder:?}), left"), "each place is told once");

        // Let go over the panel's own ground, the files are handed on to be put there.
        heard.borrow_mut().clear();
        let data = data_object(&[moved]).expect("a data object");
        // SAFETY: as above.
        unsafe {
            let mut effect = all;
            taker.DragEnter(&data, held, at(10), &mut effect).expect("entered");
            let mut effect = all;
            taker.Drop(&data, let_go, at(10), &mut effect).expect("dropped");
            assert_eq!(effect, DROPEFFECT_LINK);
        }
        assert_eq!(heard.borrow().join(", "), "over Some(Panel), dropped 1, left");
        assert!(into.join("note.txt").is_file(), "nothing happened to the file itself");

        // What is not files is not taken in anywhere.
        heard.borrow_mut().clear();
        // SAFETY: as above; a drag that carries no data object at all.
        unsafe {
            let mut effect = all;
            taker.DragEnter(None, held, at(60), &mut effect).expect("entered");
            assert_eq!(effect, DROPEFFECT_NONE);
            taker.DragLeave().expect("left");
        }
        assert!(heard.borrow().is_empty(), "the application hears nothing of it");

        // A source that lets its files only be moved cannot have them put on the panel:
        // nothing is taken, and the application is handed nothing.
        // SAFETY: as above.
        unsafe {
            let mut effect = DROPEFFECT_MOVE;
            taker.DragEnter(&data, held, at(10), &mut effect).expect("entered");
            assert_eq!(effect, DROPEFFECT_NONE);
            let mut effect = DROPEFFECT_MOVE;
            taker.Drop(&data, let_go, at(10), &mut effect).expect("dropped");
            assert_eq!(effect, DROPEFFECT_NONE);
        }
        assert_eq!(heard.borrow().join(", "), "over Some(Panel), left");
        heard.borrow_mut().clear();

        // A drag whose source died over the window never says that it left. The next
        // one is heard afresh, and what the first left behind is let go of.
        // SAFETY: as above.
        unsafe {
            let mut effect = all;
            taker.DragEnter(&data, held, at(10), &mut effect).expect("entered");
            let mut effect = all;
            taker.DragEnter(&data, held, at(10), &mut effect).expect("entered again");
            taker.DragLeave().expect("left");
        }
        assert_eq!(heard.borrow().join(", "), "over Some(Panel), over Some(Panel), left");
    }

    /// A window that is not there, with one folder filling its first hundred pixels,
    /// and the taker OLE would call for it.
    fn window_with_folder(window: WindowId, into: &Path) -> IDropTarget {
        let folder =
            DropSpot { target: Target::Flyout, rect: Rect::new(0.0, 0.0, 100.0, 100.0), clip: None, into: DropInto::Dir(into.into()) };
        let scene = Scene { size: Size::new(100.0, 100.0), drops: vec![folder], ..Scene::default() };
        let map = Rc::new(RefCell::new(DropMap::default()));
        map.borrow_mut().set(&scene, 1.0);
        let zone = Zone { hwnd: HWND::default(), map, helper: None, data: None, over: None, told: false, held: MODIFIERKEYS_FLAGS(0) };
        ZONES.with_borrow_mut(|zones| zones.push((window, zone)));
        Taker { window }.into()
    }

    /// Two directories of a test's own, and a file in the first.
    fn a_file_to_move(scratch: &Scratch) -> (PathBuf, PathBuf) {
        let (from, into) = (scratch.0.join("from"), scratch.0.join("into"));
        std::fs::create_dir_all(&from).expect("dirs");
        std::fs::create_dir_all(&into).expect("dirs");
        std::fs::write(from.join("note.txt"), "words").expect("a file");
        (from, into)
    }

    #[test]
    fn a_source_that_cannot_wait_for_its_data_has_the_work_done_before_the_drop_returns() {
        let _com = com_apartment();
        let scratch = Scratch::new("waits");
        let (from, into) = a_file_to_move(&scratch);
        let taker = window_with_folder(WindowId(78), &into);
        // What the shell makes of a list of files has no word on work that outlasts a
        // drop unless it is asked for: its source may take the data away at once.
        let data = data_object(&[from.join("note.txt")]).expect("a data object");
        let (at, held, let_go) = (POINTL { x: 10, y: 10 }, MODIFIERKEYS_FLAGS(1), MODIFIERKEYS_FLAGS(0));
        // SAFETY: the data object and the effects outlive the calls.
        unsafe {
            let mut effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            taker.DragEnter(&data, held, at, &mut effect).expect("entered");
            assert_eq!(effect, DROPEFFECT_MOVE);
            let mut effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            taker.Drop(&data, let_go, at, &mut effect).expect("dropped");
            assert_eq!(effect, DROPEFFECT_NONE, "the shell moved the file itself: nothing is left for the source to do");
        }
        assert!(into.join("note.txt").is_file() && !from.join("note.txt").exists(), "moved by the time the drop returned");
    }

    thread_local! {
        /// The data a [`Patient`] made on this thread passes on.
        static REAL: RefCell<Option<IDataObject>> = const { RefCell::new(None) };
    }

    /// The source of a drag that allows work on its data to outlast the drop, as File
    /// Explorer does, and notes what it is told of such work. It lives on the thread
    /// that made it, as the data of another program does: whoever reads it from
    /// another thread is answered only while this one lets its messages through.
    #[implement(IDataObject, IDataObjectAsyncCapability, Agile = false)]
    struct Patient {
        at_work: Arc<AtomicBool>,
        /// The effect it was told of when the work was done, once it was.
        told: Arc<Mutex<Option<u32>>>,
    }

    impl Patient_Impl {
        fn real(&self) -> windows::core::Result<IDataObject> {
            REAL.with_borrow(Clone::clone).ok_or_else(|| E_NOTIMPL.into())
        }
    }

    impl IDataObject_Impl for Patient_Impl {
        fn GetData(&self, format: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
            // SAFETY: the caller's pointer is passed on as it came.
            unsafe { self.real()?.GetData(format) }
        }

        fn GetDataHere(&self, format: *const FORMATETC, medium: *mut STGMEDIUM) -> windows::core::Result<()> {
            // SAFETY: the caller's pointers are passed on as they came.
            unsafe { self.real()?.GetDataHere(format, medium) }
        }

        fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
            // SAFETY: the caller's pointer is passed on as it came.
            self.real().map_or(E_NOTIMPL, |real| unsafe { real.QueryGetData(format) })
        }

        fn GetCanonicalFormatEtc(&self, format: *const FORMATETC, canonical: *mut FORMATETC) -> HRESULT {
            // SAFETY: the caller's pointers are passed on as they came.
            self.real().map_or(E_NOTIMPL, |real| unsafe { real.GetCanonicalFormatEtc(format, canonical) })
        }

        fn SetData(&self, format: *const FORMATETC, medium: *const STGMEDIUM, release: BOOL) -> windows::core::Result<()> {
            // SAFETY: the caller's pointers are passed on as they came.
            unsafe { self.real()?.SetData(format, medium, release.as_bool()) }
        }

        fn EnumFormatEtc(&self, direction: u32) -> windows::core::Result<IEnumFORMATETC> {
            // SAFETY: no pointers.
            unsafe { self.real()?.EnumFormatEtc(direction) }
        }

        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> windows::core::Result<u32> {
            Err(E_NOTIMPL.into())
        }

        fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
            Err(E_NOTIMPL.into())
        }
    }

    impl IDataObjectAsyncCapability_Impl for Patient_Impl {
        fn SetAsyncMode(&self, _: BOOL) -> windows::core::Result<()> {
            Ok(())
        }

        fn GetAsyncMode(&self) -> windows::core::Result<BOOL> {
            // Yes, the way the shell spells it.
            Ok(BOOL(-1))
        }

        fn StartOperation(&self, _: Ref<IBindCtx>) -> windows::core::Result<()> {
            self.at_work.store(true, Ordering::Release);
            Ok(())
        }

        fn InOperation(&self) -> windows::core::Result<BOOL> {
            Ok(self.at_work.load(Ordering::Acquire).into())
        }

        fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, effects: u32) -> windows::core::Result<()> {
            *self.told.lock().expect("no test panics while it holds this") = Some(effects);
            self.at_work.store(false, Ordering::Release);
            Ok(())
        }
    }

    #[test]
    fn a_source_that_lets_work_outlast_the_drop_is_answered_at_once_and_told_when_it_is_done() {
        let _com = com_apartment();
        let scratch = Scratch::new("outlasts");
        let (from, into) = a_file_to_move(&scratch);
        let taker = window_with_folder(WindowId(79), &into);
        REAL.set(Some(data_object(&[from.join("note.txt")]).expect("a data object")));
        let (at_work, told) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        let data: IDataObject = Patient { at_work: Arc::clone(&at_work), told: Arc::clone(&told) }.into();
        let (at, held, let_go) = (POINTL { x: 10, y: 10 }, MODIFIERKEYS_FLAGS(1), MODIFIERKEYS_FLAGS(0));
        // SAFETY: the data object and the effects outlive the calls.
        unsafe {
            let mut effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            taker.DragEnter(&data, held, at, &mut effect).expect("entered");
            assert_eq!(effect, DROPEFFECT_MOVE);
            let mut effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            taker.Drop(&data, let_go, at, &mut effect).expect("dropped");
            assert_eq!(effect, DROPEFFECT_NONE, "a source told of a move might take the files away itself");
        }
        // The source lives on this thread, which has let no messages through since: the
        // work cannot have got as far as reading from it.
        assert!(from.join("note.txt").exists(), "the drop did not wait for the move");
        assert!(at_work.load(Ordering::Acquire), "the source was told that work is under way");
        assert!(crate::handed::shell_at_work(), "and the program knows it too: it must not leave now");

        // What a program that is leaving does before its process goes: it lets its
        // messages through until the shell is done with everything it was handed.
        crate::handed::see_through();
        let moved = into.join("note.txt");
        assert!(moved.is_file() && !from.join("note.txt").exists(), "the move was seen through");
        assert!(!at_work.load(Ordering::Acquire), "the source was told that the work is done");
        assert_eq!(*told.lock().expect("unpoisoned"), Some(DROPEFFECT_NONE.0), "with what the shell said it did");
        REAL.set(None);
    }

    #[test]
    fn what_is_let_go_over_a_directory_is_moved_into_it_by_the_shell() {
        let _com = com_apartment();
        let scratch = Scratch::new("move");
        let (from, into) = (scratch.0.join("from"), scratch.0.join("into"));
        std::fs::create_dir_all(&from).expect("dirs");
        std::fs::create_dir_all(&into).expect("dirs");
        std::fs::write(from.join("note.txt"), "words").expect("a file");

        let data = data_object(&[from.join("note.txt")]).expect("a data object");
        let taker = shell_taker(&into).expect("the shell takes drops into a directory");
        // As OLE tells it: the left button held while the files are over the directory,
        // and let go at the drop. Without the button the shell would take this for a
        // drag with the right one, and ask in a menu what to do.
        let (at, held, let_go) = (POINTL { x: 0, y: 0 }, MODIFIERKEYS_FLAGS(1), MODIFIERKEYS_FLAGS(0));
        let both = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        // SAFETY: the data object and the effects outlive the calls.
        unsafe {
            let mut effect = both;
            taker.DragEnter(&data, held, at, &mut effect).expect("entered");
            assert_eq!(effect, DROPEFFECT_MOVE, "on one drive the shell moves, as File Explorer does");
            let mut effect = both;
            taker.DragOver(held, at, &mut effect).expect("over");
            let mut effect = both;
            taker.Drop(&data, let_go, at, &mut effect).expect("dropped");
        }
        let moved = into.join("note.txt");
        wait_until(|| moved.is_file() && !from.join("note.txt").exists());
        assert!(moved.is_file() && !from.join("note.txt").exists(), "moved, not copied");
        assert_eq!(std::fs::read_to_string(moved).expect("the file"), "words");
    }
}
