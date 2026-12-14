//! Loftbar: a folder panel for the Windows desktop.
//!
//! This crate is the composition root. It owns no rules (those are in `loftbar-core`)
//! and no Windows calls (those are in `loftbar-platform`); it wires the two together and
//! does the file work on a background thread.
#![forbid(unsafe_code)]
// A background application: no console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod files;
mod fonts;
mod index;
mod log;
mod paths;
mod shell;
mod update;
mod worker;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use loftbar_platform::InstanceGuard;
use paths::Paths;
use shell::Shell;

/// How long a version started by an update waits for the one it replaces to leave.
const HANDOVER: Duration = Duration::from_secs(10);

/// Claims the place of the one panel a session has. A version started by an update
/// waits for its predecessor to step down; any other second start gives way at once.
fn claim_instance(after_update: bool) -> Option<InstanceGuard> {
    let deadline = Instant::now() + if after_update { HANDOVER } else { Duration::ZERO };
    loop {
        match loftbar_platform::single_instance() {
            Some(instance) => return Some(instance),
            None if Instant::now() >= deadline => return None,
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn main() -> ExitCode {
    let args = match paths::parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(reason) => {
            log::error(&reason);
            return ExitCode::from(2);
        }
    };
    if args.quit {
        // Tell the running copy to leave, and return once it has let go of its place:
        // whoever asked (an uninstaller) may then remove the program.
        loftbar_platform::ask_running_instance_to_quit();
        drop(claim_instance(true));
        return ExitCode::SUCCESS;
    }
    let paths = match Paths::resolve(args.data_dir) {
        Ok(paths) => paths,
        Err(reason) => {
            log::error(&reason);
            return ExitCode::from(2);
        }
    };
    log::init(paths.log.clone());
    std::panic::set_hook(Box::new(|info| log::error(&format!("panic: {info}"))));

    // One panel per session. Whoever starts the program again is looking for the panel
    // that is already there: it is asked to show itself.
    let Some(instance) = claim_instance(args.after_update) else {
        loftbar_platform::summon_running_instance();
        return ExitCode::SUCCESS;
    };

    let run = loftbar_platform::run(move || {
        let mut shell = Shell::new(paths)?;
        // The place in the session goes with the panel, not with the process: once the
        // panel is gone the program can be started again, even while this process
        // stays to see through a copy that Windows is doing for it.
        Ok(Box::new(move |event| {
            let _place = &instance;
            shell.handle(event);
        }))
    });
    match run {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error(&error.to_string());
            ExitCode::FAILURE
        }
    }
}
