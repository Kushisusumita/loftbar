//! Whether Loftbar runs from an MSIX package, as it does when installed from Microsoft
//! Store, and the one Windows service that changes with it: at sign-in Windows starts a
//! packaged program through the startup task its package declares, not through the
//! `Run` key, which a package's private registry would hide from Windows.

use std::sync::OnceLock;

use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::core::HSTRING;

use crate::error::{Error, Result};

/// The startup task declared in `installer/msix/AppxManifest.xml`.
const STARTUP_TASK: &str = "LoftbarStartup";

/// Whether this process belongs to an installed package. A program installed from the
/// Store is updated by the Store and starts at sign-in by its startup task.
pub fn packaged() -> bool {
    static PACKAGED: OnceLock<bool> = OnceLock::new();
    *PACKAGED.get_or_init(|| {
        let mut length = 0u32;
        // SAFETY: with no buffer the call writes only the length the name would need
        // into `length`, which outlives the call.
        let error = unsafe { GetCurrentPackageFullName(&mut length, None) };
        error != APPMODEL_ERROR_NO_PACKAGE
    })
}

fn startup_task() -> Result<StartupTask> {
    Ok(StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK))?.join()?)
}

fn is_on(state: StartupTaskState) -> bool {
    state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
}

/// Whether Windows starts the package at sign-in.
pub(crate) fn startup_task_enabled() -> bool {
    startup_task().and_then(|task| Ok(task.State()?)).is_ok_and(is_on)
}

/// Asks Windows to start the package at sign-in, or not to. Windows keeps the last word:
/// a task the user switched off in Settings → Apps → Startup is switched on again only
/// there.
pub(crate) fn set_startup_task(on: bool) -> Result<()> {
    let task = startup_task()?;
    if !on {
        task.Disable()?;
        return Ok(());
    }
    let state = task.RequestEnableAsync()?.join()?;
    if is_on(state) {
        Ok(())
    } else {
        Err(Error::new("Windows keeps Loftbar from starting with it: switch it on in Settings → Apps → Startup"))
    }
}
