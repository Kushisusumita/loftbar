//! Has Windows take in what was dropped on a folder, and knows while it is still at it.
//!
//! Files let go over a folder are moved or copied by the shell's own drop target for
//! that folder. Left to itself the shell may do that on a thread of its own, after the
//! drop has returned, and nothing then tells when it is done: a program that left in
//! the meantime would cut a copy short. So the shell is called on a thread of the
//! program's own, and is not handed the dragged data itself but a stand-in that passes
//! everything on and has no word on work that outlasts a drop. With that the shell does
//! all of its work inside the one call, and the call's return is the end of it.
//!
//! The source of the drag is not kept waiting for it where it does not have to be: one
//! that allows work to outlast the drop is told that such work has started, and later
//! that it is done; the program's own windows go on answering meanwhile.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use windows::Win32::Foundation::{E_FAIL, E_UNEXPECTED, HWND, LPARAM, POINTL, S_OK, WPARAM};
use windows::Win32::System::Com::Marshal::CoMarshalInterThreadInterfaceInStream;
use windows::Win32::System::Com::StructuredStorage::CoGetInterfaceAndReleaseStream;
use windows::Win32::System::Com::{
    FORMATETC, IAdviseSink, IBindCtx, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, IStream, STGMEDIUM,
};
use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_MOVE, DROPEFFECT_NONE};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::IDataObjectAsyncCapability;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage, QS_ALLINPUT,
    TranslateMessage, WM_QUIT,
};
use windows::core::{BOOL, HRESULT, Interface, Ref, implement};

use crate::app::{WM_CHANGED, leaving_at_once, main_window};
use crate::drop::shell_taker;
use crate::shell::com_apartment;

/// How many drops the shell has been handed and has not finished with.
static AT_WORK: AtomicUsize = AtomicUsize::new(0);

/// Windows is in the middle of moving or copying what was dropped on the program: to
/// end the process now would cut that short.
pub fn shell_at_work() -> bool {
    AT_WORK.load(Ordering::Acquire) > 0
}

thread_local! {
    /// What the stand-ins made on this thread stand for. A stand-in is answered on the
    /// thread that made it, so nothing of this is ever shared.
    static STOOD_FOR: RefCell<HashMap<u32, IDataObject>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u32> = const { Cell::new(0) };
}

/// Passes everything on to the data it stands for, and is nothing but data: whoever is
/// handed it has to be done with it by the time the drop returns.
///
/// It belongs to the thread that made it, where what it stands for is kept: a call
/// from another thread is brought over to that one, as for any object of an apartment.
#[implement(IDataObject, Agile = false)]
struct StandIn {
    id: u32,
}

impl StandIn {
    /// What this stands for. It is taken out of the table before it is called, since a
    /// call may come back in here.
    fn data(&self) -> windows::core::Result<IDataObject> {
        STOOD_FOR.with_borrow(|all| all.get(&self.id).cloned()).ok_or_else(|| E_UNEXPECTED.into())
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        // What it stood for is let go of outside the look at the table.
        let gone = STOOD_FOR.with_borrow_mut(|all| all.remove(&self.id));
        drop(gone);
    }
}

impl IDataObject_Impl for StandIn_Impl {
    fn GetData(&self, format: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        // SAFETY: the caller's pointer is passed on as it came, for the same call.
        unsafe { self.data()?.GetData(format) }
    }

    fn GetDataHere(&self, format: *const FORMATETC, medium: *mut STGMEDIUM) -> windows::core::Result<()> {
        // SAFETY: the caller's pointers are passed on as they came, for the same call.
        unsafe { self.data()?.GetDataHere(format, medium) }
    }

    fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
        match self.data() {
            // SAFETY: the caller's pointer is passed on as it came, for the same call.
            Ok(data) => unsafe { data.QueryGetData(format) },
            Err(error) => error.code(),
        }
    }

    fn GetCanonicalFormatEtc(&self, format: *const FORMATETC, canonical: *mut FORMATETC) -> HRESULT {
        match self.data() {
            // SAFETY: the caller's pointers are passed on as they came, for the same call.
            Ok(data) => unsafe { data.GetCanonicalFormatEtc(format, canonical) },
            Err(error) => error.code(),
        }
    }

    fn SetData(&self, format: *const FORMATETC, medium: *const STGMEDIUM, release: BOOL) -> windows::core::Result<()> {
        // SAFETY: the caller's pointers are passed on as they came, and with them the
        // word on who lets go of the medium.
        unsafe { self.data()?.SetData(format, medium, release.as_bool()) }
    }

    fn EnumFormatEtc(&self, direction: u32) -> windows::core::Result<IEnumFORMATETC> {
        // SAFETY: no pointers.
        unsafe { self.data()?.EnumFormatEtc(direction) }
    }

    fn DAdvise(&self, format: *const FORMATETC, flags: u32, sink: Ref<IAdviseSink>) -> windows::core::Result<u32> {
        // SAFETY: the caller's pointer is passed on as it came, for the same call.
        unsafe { self.data()?.DAdvise(format, flags, sink.as_ref()) }
    }

    fn DUnadvise(&self, connection: u32) -> windows::core::Result<()> {
        // SAFETY: no pointers.
        unsafe { self.data()?.DUnadvise(connection) }
    }

    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        // SAFETY: no pointers.
        unsafe { self.data()?.EnumDAdvise() }
    }
}

/// Something to hand to the shell in place of `data`: the same to whoever reads it.
fn stand_in(data: &IDataObject) -> IDataObject {
    let id = NEXT.replace(NEXT.get().wrapping_add(1));
    STOOD_FOR.with_borrow_mut(|all| all.insert(id, data.clone()));
    StandIn { id }.into()
}

/// The dragged data on its way to the thread that will hand it to the shell.
struct OnItsWay(IStream);

// SAFETY: the stream is made by CoMarshalInterThreadInterfaceInStream for exactly this:
// to be carried to another thread and read there, once. Nobody touches it in between.
unsafe impl Send for OnItsWay {}

/// One drop for the shell to take in.
struct Dropped {
    dir: PathBuf,
    data: OnItsWay,
    /// The source of the drag was told that work has started which outlasts the drop,
    /// and is owed the word that it is done.
    outlasts: bool,
    /// The buttons and keys while the files were held over the folder, and at the drop.
    held: MODIFIERKEYS_FLAGS,
    keys: MODIFIERKEYS_FLAGS,
    at: POINTL,
    allowed: DROPEFFECT,
    /// The window that hears that the disk has changed, as a number: 0 for none.
    tell: isize,
}

/// Counts as work of the shell's for as long as it lives.
struct Working;

impl Working {
    fn begin() -> Self {
        AT_WORK.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        AT_WORK.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Hands one drop to the shell, on the calling thread, and returns what the shell says
/// it did. The shell is done with all of it when this returns.
fn take_in(dropped: Dropped) -> DROPEFFECT {
    // A thread that has only just started is refused COM for want of memory at most,
    // and then nothing can be said to anyone: not even that nothing was done.
    let Some(_com) = com_apartment() else { return DROPEFFECT_NONE };
    // The call that reads the stream lets go of it too: it must not be let go of twice.
    let stream = ManuallyDrop::new(dropped.data.0);
    // SAFETY: COM is initialised on this thread for as long as `_com` lives, which is
    // longer than everything made here. The stream is read once, here, by the call that
    // also releases it. The effects outlive the calls they are passed to.
    unsafe {
        let Ok(data) = CoGetInterfaceAndReleaseStream::<_, IDataObject>(&*stream) else { return DROPEFFECT_NONE };
        let done = (|| {
            let taker = shell_taker(&dropped.dir)?;
            let stand_in = stand_in(&data);
            let mut effect = dropped.allowed;
            taker.DragEnter(&stand_in, dropped.held, dropped.at, &mut effect).ok()?;
            let mut effect = dropped.allowed;
            taker.Drop(&stand_in, dropped.keys, dropped.at, &mut effect).ok()?;
            Some(effect)
        })();
        if dropped.outlasts
            && let Ok(source) = data.cast::<IDataObjectAsyncCapability>()
        {
            let result = if done.is_some() { S_OK } else { E_FAIL };
            let _ = source.EndOperation(result, None::<&IBindCtx>, done.unwrap_or(DROPEFFECT_NONE).0);
        }
        done.unwrap_or(DROPEFFECT_NONE)
    }
}

/// What the source of a drag is told from a drop whose work goes on: what is meant to
/// be done, except a move. The shell moves the files itself, and a source told of a
/// move might take them away on its own account.
fn told(meant: DROPEFFECT) -> DROPEFFECT {
    if meant == DROPEFFECT_MOVE { DROPEFFECT_NONE } else { meant }
}

/// Has the shell take `data` into `dir`, the way File Explorer takes in what is let go
/// over a folder, on a thread of the program's own. `meant` is what the shell answered
/// while the files were held there. Returns what to tell the source of the drag.
///
/// A source that allows work to outlast the drop is answered at once. Any other may
/// take its data away as soon as the drop returns, so the return waits for the shell,
/// with the messages of this thread let through meanwhile.
pub(crate) fn give(
    dir: PathBuf,
    data: &IDataObject,
    held: MODIFIERKEYS_FLAGS,
    keys: MODIFIERKEYS_FLAGS,
    at: POINTL,
    allowed: DROPEFFECT,
    meant: DROPEFFECT,
) -> DROPEFFECT {
    // SAFETY: COM is initialised on this thread, which answers drags. The data object
    // outlives the calls made on it here.
    let (carried, source) = unsafe {
        let Ok(stream) = CoMarshalInterThreadInterfaceInStream(&IDataObject::IID, data) else { return DROPEFFECT_NONE };
        let source = data.cast::<IDataObjectAsyncCapability>().ok().filter(|source| source.GetAsyncMode().is_ok_and(BOOL::as_bool));
        // Told before the work starts, so that the word that it is done cannot come first.
        (OnItsWay(stream), source.filter(|source| source.StartOperation(None::<&IBindCtx>).is_ok()))
    };
    let outlasts = source.is_some();
    let dropped = Dropped { dir, data: carried, outlasts, held, keys, at, allowed, tell: main_window().0 as isize };
    let (done, heard) = channel();
    let working = Working::begin();
    let started = std::thread::Builder::new().name("loftbar-drop".into()).spawn(move || {
        let tell = dropped.tell;
        let effect = take_in(dropped);
        // Over before anyone is told: whoever hears of it may leave at once.
        drop(working);
        let _ = done.send(effect);
        if tell != 0 {
            // SAFETY: posting to a window by its handle is allowed from any thread; a
            // window that is gone by now makes the call fail, which is ignored.
            let _ = unsafe { PostMessageW(Some(HWND(tell as *mut _)), WM_CHANGED, WPARAM(0), LPARAM(0)) };
        }
    });
    match (started, source) {
        (Ok(_), Some(_)) => told(meant),
        (Ok(_), None) => wait_for(&heard),
        // No thread could be started: nothing was done, and a source that was told of
        // work is told that it is over.
        (Err(_), source) => {
            if let Some(source) = source {
                // SAFETY: no pointers but the absent binding context.
                let _ = unsafe { source.EndOperation(E_FAIL, None::<&IBindCtx>, DROPEFFECT_NONE.0) };
            }
            DROPEFFECT_NONE
        }
    }
}

/// Waits for the word of a drop that the shell is taking in on another thread. A
/// program that has been told to leave at once waits no longer: its source is told
/// that nothing was done, which is the safe thing to say of work cut short.
fn wait_for(heard: &Receiver<DROPEFFECT>) -> DROPEFFECT {
    let mut effect = DROPEFFECT_NONE;
    let_through_until(|| match heard.try_recv() {
        Ok(done) => {
            effect = done;
            true
        }
        Err(TryRecvError::Empty) => leaving_at_once(),
        Err(TryRecvError::Disconnected) => true,
    });
    effect
}

/// Lets the messages of this thread through until `done`. The calls other threads make
/// into what lives on this one arrive as such messages, so a thread that waits for
/// another without this may wait for ever. A request to end the message loop that
/// comes by is not acted on here: it is made again afterwards, for the loop it was
/// meant for.
fn let_through_until(mut done: impl FnMut() -> bool) {
    let mut leave = None;
    loop {
        let mut message = MSG::default();
        // SAFETY: the message outlives the calls; it is this thread's own queue.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    leave = Some(message.wParam.0 as i32);
                    continue;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if done() {
            break;
        }
        // SAFETY: waits on no handles, only for a message or the time to pass.
        unsafe { MsgWaitForMultipleObjects(None, false, 50, QS_ALLINPUT) };
    }
    if let Some(code) = leave {
        // SAFETY: no preconditions; posts WM_QUIT to this thread.
        unsafe { PostQuitMessage(code) };
    }
}

/// Waits, on the thread whose message loop has ended, until the shell is done with
/// everything it was handed.
pub(crate) fn see_through() {
    let_through_until(|| !shell_at_work());
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK};

    use super::*;

    #[test]
    fn a_source_is_never_told_of_a_move_while_the_work_goes_on() {
        assert_eq!(told(DROPEFFECT_MOVE), DROPEFFECT_NONE);
        assert_eq!(told(DROPEFFECT_COPY), DROPEFFECT_COPY);
        assert_eq!(told(DROPEFFECT_LINK), DROPEFFECT_LINK);
        assert_eq!(told(DROPEFFECT_NONE), DROPEFFECT_NONE);
    }

    #[test]
    fn a_request_to_end_the_loop_that_comes_by_during_a_wait_is_made_again_afterwards() {
        // SAFETY: posts to, and reads, this thread's own queue.
        unsafe {
            PostQuitMessage(7);
            let mut rounds = 0;
            let_through_until(|| {
                rounds += 1;
                rounds > 1
            });
            let mut message = MSG::default();
            assert!(PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool(), "it is in the queue again");
            assert_eq!((message.message, message.wParam.0), (WM_QUIT, 7), "as it came");
        }
    }

    #[test]
    fn the_shell_is_at_work_for_as_long_as_something_handed_to_it_is_not_done() {
        let before = AT_WORK.load(Ordering::Acquire);
        let first = Working::begin();
        let second = Working::begin();
        assert!(shell_at_work());
        drop(first);
        assert!(shell_at_work(), "one of two is still under way");
        drop(second);
        assert_eq!(AT_WORK.load(Ordering::Acquire), before);
    }
}
