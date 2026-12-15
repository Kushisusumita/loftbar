//! The background threads: everything that touches the disk, the shell's icon handlers
//! or the network happens here, so the interface never waits on it. Jobs go in through
//! channels and results come back through one; the threads share nothing else.
//!
//! File work runs on one thread, in the order it was asked for. Icons have a thread of
//! their own, so that a folder being listed never queues behind them, and so has a
//! search, which may walk a great many directories. A look for updates, which may wait
//! on the network for a long time, gets a thread for itself.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use loftbar_core::config::{Config, Order};
use loftbar_core::model::{DirId, Entry, TabId};
use loftbar_core::release::{Manifest, Version};
use loftbar_core::state::{Failure, Found, FsOutcome, FsRequest};
use loftbar_platform::{IconBitmap, IconKey, IconRequest};

use crate::files::{self, write_atomically};
use crate::fonts;
use crate::index;
use crate::log;
use crate::paths::Paths;
use crate::update::{self, Swap, UpdateError};

#[derive(Debug)]
pub enum Job {
    /// Read a directory, in the order its window shows it in.
    List {
        dir: PathBuf,
        order: Order,
        /// Hidden entries are shown too.
        hidden: bool,
    },
    /// Look below `dir` for names holding `query`; the search before it is given up.
    Search {
        dir: PathBuf,
        query: String,
        hidden: bool,
    },
    StopSearch,
    /// Get the names below `dir` ready: a search is about to be typed there.
    Index {
        dir: PathBuf,
        hidden: bool,
    },
    /// Read the width and height of pictures below `dir` from the heads of their files:
    /// each named as it lies there, with the attributes Windows keeps for it.
    Sizes {
        dir: PathBuf,
        wanted: Vec<(String, u32)>,
    },
    /// Read the beginning of a file as text, for a look at it.
    Peek(PathBuf),
    /// Look at a folder's directory. If it is not there and its identity is known, look
    /// for where on its drive it went. `again` marks a second look at one found gone.
    Count {
        tab: TabId,
        dir: PathBuf,
        known: Option<DirId>,
        again: bool,
        /// Hidden entries are counted too.
        hidden: bool,
    },
    Fs(FsRequest),
    /// Take a picture file the user chose in among their own.
    KeepPicture(PathBuf),
    /// Delete the picture of the user's own that is kept under this name.
    DeletePicture(String),
    /// Write this text as the settings file.
    Save(String),
    /// Write the settings to a file the user chose.
    Export {
        path: PathBuf,
        text: String,
    },
    /// Read settings from a file the user chose.
    Import(PathBuf),
    /// Find the folders behind things dropped on the panel.
    Dropped(Vec<PathBuf>),
    Icon(IconRequest),
    /// Look for a new version; a quiet look is skipped when one was made lately.
    CheckUpdate {
        manual: bool,
    },
    /// Fetch a family from Google Fonts: a link to it, or its name.
    FetchFont(String),
    InstallUpdate(Manifest),
}

/// What the thread that searches is asked for.
enum Sought {
    /// What `query` finds below `dir`; `turn` tells whether anyone still waits for it.
    Find { turn: u64, dir: PathBuf, query: String, hidden: bool },
    /// The names below `dir`, read before anything is asked.
    Ready { dir: PathBuf, hidden: bool },
}

/// How long the names of searched folders are kept after the last search.
const SEARCH_REST: Duration = Duration::from_secs(600);

#[derive(Debug, PartialEq)]
pub enum Done {
    Listed {
        dir: PathBuf,
        result: Result<Vec<Entry>, Failure>,
        /// How many entries the directory has; the listing may hold fewer.
        total: usize,
    },
    /// The sizes of the pictures asked about, every one answered.
    Sized {
        dir: PathBuf,
        sizes: Vec<(String, (u32, u32))>,
    },
    /// The first lines of a file read for a look at it; none when it is not text.
    Peeked {
        path: PathBuf,
        lines: Option<Vec<String>>,
    },
    Counted {
        tab: TabId,
        found: Found,
        id: Option<DirId>,
        again: bool,
    },
    Moved {
        from: PathBuf,
        to: PathBuf,
    },
    Found {
        dir: PathBuf,
        query: String,
        entries: Vec<Entry>,
    },
    Fs(Result<FsOutcome, Failure>),
    /// The pictures of the user's own found when the worker started.
    Pictures(Vec<String>),
    /// Under what name a chosen picture is kept, or why it was not taken.
    PictureKept(Result<String, Failure>),
    Exported(Result<(), Failure>),
    /// `None` when the file is not a settings file.
    Imported(Option<Config>),
    Folders(Vec<PathBuf>),
    Icon {
        key: IconKey,
        bitmap: Option<IconBitmap>,
    },
    /// An icon that was asked for was given up before anyone fetched it.
    IconSkipped(IconKey),
    /// The newer version on offer, if there is one.
    Update(Result<Option<Manifest>, UpdateError>),
    /// The files of a font that was fetched, now kept beside the settings.
    FontFetched(Result<Vec<PathBuf>, Failure>),
    Installed(Result<(), UpdateError>),
}

/// How many threads fetch icons and thumbnails. The shell does the work in processes of
/// its own, so a few requests at once get through a screenful much sooner than one.
const ICON_THREADS: usize = 3;
/// The most requests left waiting. A folder of thousands scrolled through quickly asks
/// for far more than anyone will look at; the oldest are given up.
const ICON_BACKLOG: usize = 360;

/// Icons waiting to be fetched, shared by the threads that fetch them. What was asked
/// for last is what is on screen now, so it is taken first.
#[derive(Default)]
struct IconQueue {
    waiting: Mutex<(Vec<IconRequest>, bool)>,
    ready: Condvar,
}

impl IconQueue {
    /// Adds a request. If that makes one too many, the oldest is handed back, not to be
    /// fetched.
    fn push(&self, request: IconRequest) -> Option<IconRequest> {
        let mut waiting = self.waiting.lock().ok()?;
        waiting.0.push(request);
        let dropped = (waiting.0.len() > ICON_BACKLOG).then(|| waiting.0.remove(0));
        self.ready.notify_one();
        dropped
    }

    /// The newest request, waiting for one if there is none; `None` once closed.
    fn pop(&self) -> Option<IconRequest> {
        let mut waiting = self.waiting.lock().ok()?;
        loop {
            if waiting.1 {
                return None;
            }
            if let Some(request) = waiting.0.pop() {
                return Some(request);
            }
            waiting = self.ready.wait(waiting).ok()?;
        }
    }

    fn close(&self) {
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.1 = true;
        }
        self.ready.notify_all();
    }
}

/// How a thread hands a result to the interface thread and wakes it.
#[derive(Clone)]
struct Reporter {
    outbox: Sender<Done>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Reporter {
    fn send(&self, result: Done) {
        // The receiver only goes away when the application is shutting down.
        if self.outbox.send(result).is_ok() {
            (self.wake)();
        }
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Option<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(work)
        .inspect_err(|error| log::error(&format!("the {name} thread could not start: {error}")))
        .ok()
}

pub struct Worker {
    files: Option<Sender<Job>>,
    icons: Arc<IconQueue>,
    searches: Option<Sender<Sought>>,
    /// The number of the search last asked for. One that finds a later number here
    /// has been given up, and stops.
    search_turn: Arc<AtomicU64>,
    done: Receiver<Done>,
    reporter: Reporter,
    threads: Vec<JoinHandle<()>>,
    paths: Paths,
    swap: Swap,
}

impl Worker {
    /// `wake` is called, on a background thread, each time a result is ready.
    pub fn start(paths: Paths, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (outbox, done) = channel::<Done>();
        let reporter = Reporter { outbox, wake: Arc::new(wake) };

        let (files, file_jobs) = channel::<Job>();
        let (report, home) = (reporter.clone(), paths.clone());
        let file_thread = spawn("loftbar-files", move || {
            // Installed from Microsoft Store, the program is the Store's to update and
            // to list among the installed apps.
            if !loftbar_platform::packaged()
                && let Ok(exe) = std::env::current_exe()
            {
                update::clean_up(&exe);
                if let Some(folder) = exe.parent() {
                    loftbar_platform::note_installed_version(update::UNINSTALL_KEY, folder, loftbar_core::VERSION);
                }
            }
            // The Recycle Bin is reached through COM.
            let _com = loftbar_platform::com_apartment();
            files::retire_own_trash(&home.old_trash, &|path| files::recycle(path, &home.data, &[]));
            report.send(Done::Pictures(files::pictures(&home.pictures)));
            for job in file_jobs {
                if let Some(result) = run(job, &home) {
                    report.send(result);
                }
            }
        });

        let icons = Arc::new(IconQueue::default());
        let icon_threads: Vec<_> = (0..ICON_THREADS)
            .filter_map(|_| {
                let (report, queue) = (reporter.clone(), icons.clone());
                spawn("loftbar-icons", move || {
                    let _com = loftbar_platform::com_apartment();
                    while let Some(IconRequest { key, path, px, thumb, whole }) = queue.pop() {
                        let bitmap =
                            if whole { loftbar_platform::file_picture(&path, px) } else { loftbar_platform::file_icon(&path, px, thumb) };
                        report.send(Done::Icon { key, bitmap });
                    }
                })
            })
            .collect();

        let (searches, search_jobs) = channel::<Sought>();
        let search_turn = Arc::new(AtomicU64::new(0));
        let (report, latest) = (reporter.clone(), search_turn.clone());
        let search_thread = spawn("loftbar-search", move || {
            // The names of the folders that were searched are kept ready here, and let
            // go when nobody has searched for a while.
            let mut kept = index::Kept::default();
            loop {
                match search_jobs.recv_timeout(SEARCH_REST) {
                    Ok(Sought::Find { turn, dir, query, hidden }) => {
                        let given_up = || latest.load(Ordering::SeqCst) != turn;
                        if let Some(entries) = kept.search(&dir, &query, hidden, &given_up) {
                            report.send(Done::Found { dir, query, entries });
                        }
                    }
                    Ok(Sought::Ready { dir, hidden }) => kept.prepare(&dir, hidden),
                    Err(RecvTimeoutError::Timeout) => kept.clear(),
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        let threads = file_thread.into_iter().chain(icon_threads).chain(search_thread).collect();
        let (files, searches) = (Some(files), Some(searches));
        Self { files, icons, searches, search_turn, done, reporter, threads, paths, swap: Swap::default() }
    }

    pub fn send(&self, job: Job) {
        // A send fails only if the thread is gone, and then there is nobody to do the job.
        match job {
            Job::Icon(request) => {
                if let Some(given_up) = self.icons.push(request) {
                    self.reporter.send(Done::IconSkipped(given_up.key));
                }
            }
            Job::Search { dir, query, hidden } => {
                let turn = self.search_turn.fetch_add(1, Ordering::SeqCst) + 1;
                let _ = self.searches.as_ref().map(|searches| searches.send(Sought::Find { turn, dir, query, hidden }));
            }
            Job::Index { dir, hidden } => {
                let _ = self.searches.as_ref().map(|searches| searches.send(Sought::Ready { dir, hidden }));
            }
            Job::StopSearch => {
                self.search_turn.fetch_add(1, Ordering::SeqCst);
            }
            Job::CheckUpdate { manual } => self.check_update(manual),
            Job::FetchFont(asked) => self.fetch_font(asked),
            Job::InstallUpdate(manifest) => self.install_update(manifest),
            job => {
                let _ = self.files.as_ref().map(|files| files.send(job));
            }
        }
    }

    /// The network is slow and may not answer: a font is fetched on a thread of its own.
    fn fetch_font(&self, asked: String) {
        let (report, dir) = (self.reporter.clone(), self.paths.fonts.clone());
        spawn("loftbar-font", move || report.send(Done::FontFetched(fonts::fetch(&asked, &dir))));
    }

    fn check_update(&self, manual: bool) {
        // Microsoft Store brings new versions of a copy it installed: nothing to look for.
        if loftbar_platform::packaged() {
            self.reporter.send(Done::Update(Ok(None)));
            return;
        }
        let (report, stamp) = (self.reporter.clone(), self.paths.update_stamp.clone());
        spawn("loftbar-update", move || {
            let Some(current) = Version::parse(loftbar_core::VERSION) else { return };
            // Nothing new at the last look, and that was not long ago: still nothing new.
            let result = if !manual && update::checked_recently(&stamp) { Ok(None) } else { update::check(current) };
            if result == Ok(None) {
                update::mark_checked(&stamp);
            }
            report.send(Done::Update(result));
        });
    }

    fn install_update(&self, manifest: Manifest) {
        // A package's files are not the program's to replace.
        if loftbar_platform::packaged() {
            self.reporter.send(Done::Installed(Err(UpdateError::NoWriteAccess)));
            return;
        }
        let (report, swap) = (self.reporter.clone(), self.swap.clone());
        spawn("loftbar-update", move || {
            let exe = std::env::current_exe().map_err(|_| UpdateError::NoWriteAccess);
            report.send(Done::Installed(exe.and_then(|exe| update::install(&manifest, &exe, &swap))));
        });
    }

    /// Results that have arrived since the last call.
    pub fn results(&self) -> impl Iterator<Item = Done> + '_ {
        self.done.try_iter()
    }

    /// Lets the file thread finish what it was given, then stops the threads. Pending
    /// saves are written, and no update replaces the executable from here on.
    pub fn finish(&mut self) {
        (self.files, self.searches) = (None, None);
        self.icons.close();
        self.search_turn.fetch_add(1, Ordering::SeqCst);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        self.swap.close();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.finish();
    }
}

fn run(job: Job, paths: &Paths) -> Option<Done> {
    match job {
        Job::List { dir, order, hidden } => Some(match files::list(&dir, files::LIST_LIMIT, order, hidden) {
            Ok((entries, total)) => Done::Listed { dir, result: Ok(entries), total },
            Err(error) => Done::Listed { dir, result: Err(files::explain(&error)), total: 0 },
        }),
        Job::Sizes { dir, wanted } => {
            let sizes = files::picture_sizes(&dir, wanted);
            Some(Done::Sized { dir, sizes })
        }
        Job::Peek(path) => {
            let lines = files::text_head(&path);
            Some(Done::Peeked { path, lines })
        }
        Job::Count { tab, dir, known, again, hidden } => Some(match files::look(&dir, hidden) {
            found @ Found::Holds(_) => Done::Counted { tab, found, id: loftbar_platform::dir_id(&dir), again },
            found => match known.and_then(|id| files::moved_to(&dir, id)) {
                Some(to) => Done::Moved { from: dir, to },
                None => Done::Counted { tab, found, id: None, again },
            },
        }),
        Job::Fs(request) => Some(Done::Fs(file_job(request, paths))),
        Job::KeepPicture(source) => Some(Done::PictureKept(files::keep_picture(&source, &paths.pictures).map_err(|error| {
            // A file that is not a usable picture is said to be just that.
            if error.kind() == io::ErrorKind::InvalidInput { Failure::NotAPicture } else { files::explain(&error) }
        }))),
        Job::DeletePicture(name) => {
            // Nothing wears it any more; a file that stayed behind is only said in the log.
            if let Err(error) = files::delete_picture(&paths.pictures, &name) {
                log::error(&format!("a picture was not deleted: {error}"));
            }
            None
        }
        Job::Save(text) => {
            let saved = fs::create_dir_all(&paths.data).and_then(|()| write_atomically(&paths.config, &text));
            if let Err(error) = saved {
                log::error(&format!("settings were not saved: {error}"));
            }
            None
        }
        Job::Export { path, text } => Some(Done::Exported(write_atomically(&path, &text).map_err(|e| files::explain(&e)))),
        Job::Import(path) => Some(Done::Imported(files::read_settings(&path))),
        Job::Dropped(paths) => Some(Done::Folders(files::folders_of(paths))),
        // These have threads of their own; `Worker::send` never routes them here.
        Job::Icon(_)
        | Job::Search { .. }
        | Job::Index { .. }
        | Job::StopSearch
        | Job::CheckUpdate { .. }
        | Job::InstallUpdate(_)
        | Job::FetchFont(_) => None,
    }
}

fn file_job(request: FsRequest, paths: &Paths) -> Result<FsOutcome, Failure> {
    let done = match request {
        FsRequest::Recycle { paths: items } => {
            // A refusal of ours, or nothing there, is said as what it is; anything else
            // means the Recycle Bin did not take the item, and so it was not deleted.
            // The first that will not go stops the rest: what went before it is gone.
            let kept = loftbar_platform::system_folders();
            let mut names = Vec::with_capacity(items.len());
            for path in items {
                files::recycle(&path, &paths.data, &kept).map_err(|error| match error.kind() {
                    io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied | io::ErrorKind::InvalidInput => files::explain(&error),
                    _ => Failure::NotRecycled,
                })?;
                names.push(path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default());
            }
            return Ok(FsOutcome::Recycled { names });
        }
        FsRequest::Rename { dir, from, to } => files::rename(&dir, &from, &to).map(|()| FsOutcome::Renamed { name: to }),
        // One after another; the first that cannot be moved stops the rest where they are.
        FsRequest::Move { moves, undo } => moves
            .into_iter()
            .map(|(from, to_dir)| files::move_into(&from, &to_dir).map(|to| (from, to)))
            .collect::<io::Result<Vec<_>>>()
            .map(|moved| FsOutcome::Moved { moved, undo }),
        FsRequest::MakeDir { dir, name } => files::make_dir(&dir, &name).map(|()| FsOutcome::MadeDir { name }),
        FsRequest::CreatePanelFolder { name } => fs::create_dir_all(&paths.home).and_then(|()| {
            let name = files::free_name(&paths.home, &name);
            files::make_dir(&paths.home, &name).map(|()| FsOutcome::PanelFolderCreated { path: paths.home.join(name) })
        }),
    };
    done.map_err(|e| files::explain(&e))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    use super::*;
    use crate::files::testing::TempDir;

    /// A worker in a temp directory, with a channel that ticks whenever it reports.
    struct Rig {
        tmp: TempDir,
        worker: Worker,
        ticks: Receiver<()>,
    }

    fn rig(label: &str) -> Rig {
        crate::files::testing::keep_com();
        let tmp = TempDir::new(label);
        let paths = Paths::resolve(Some(tmp.path().join("data"))).expect("absolute");
        let (tick, ticks): (Sender<()>, _) = channel();
        let tick = std::sync::Mutex::new(tick);
        let worker = Worker::start(paths, move || {
            let _ = tick.lock().map(|tick| tick.send(()));
        });
        let mut rig = Rig { tmp, worker, ticks };
        assert_eq!(rig.next(), Done::Pictures(vec![]), "the worker says first which pictures the user has");
        rig
    }

    impl Rig {
        fn next(&mut self) -> Done {
            self.ticks.recv_timeout(Duration::from_secs(10)).expect("the worker wakes the loop");
            self.worker.results().next().expect("a result is waiting")
        }

        fn ask(&mut self, job: Job) -> Done {
            self.worker.send(job);
            self.next()
        }

        fn fs(&mut self, request: FsRequest) -> Result<FsOutcome, Failure> {
            match self.ask(Job::Fs(request)) {
                Done::Fs(result) => result,
                other => panic!("unexpected {other:?}"),
            }
        }
    }

    fn list(dir: &Path) -> Job {
        Job::List { dir: dir.to_owned(), order: Order::default(), hidden: false }
    }

    fn new_panel_folder() -> FsRequest {
        FsRequest::CreatePanelFolder { name: "Новая папка".into() }
    }

    #[test]
    fn a_listing_comes_back_for_the_directory_asked() {
        let mut rig = rig("worker-list");
        rig.tmp.file("box/a.txt", "");
        let dir = rig.tmp.path().join("box");
        match rig.ask(list(&dir)) {
            Done::Listed { dir: listed, result, total } => {
                assert_eq!((listed, total), (dir.clone(), 1));
                assert_eq!(result.expect("readable").len(), 1);
            }
            other => panic!("unexpected {other:?}"),
        }
        let id = loftbar_platform::dir_id(&dir);
        let count = |tab, dir: &Path, known, again| Job::Count { tab: TabId(tab), dir: dir.to_owned(), known, again, hidden: false };
        assert_eq!(rig.ask(count(3, &dir, None, false)), Done::Counted { tab: TabId(3), found: Found::Holds(1), id, again: false });
        let gone = rig.tmp.path().join("gone");
        assert_eq!(rig.ask(count(4, &gone, None, true)), Done::Counted { tab: TabId(4), found: Found::Gone, id: None, again: true });

        // A directory that has been renamed is reported at its new place.
        if let Some(id) = id {
            let renamed = rig.tmp.path().join("crate");
            fs::rename(&dir, &renamed).expect("renamed");
            match rig.ask(count(3, &dir, Some(id), false)) {
                Done::Moved { from, to } => {
                    assert_eq!(from, dir);
                    assert_eq!((to.file_name(), loftbar_platform::dir_id(&to)), (renamed.file_name(), Some(id)));
                }
                other => panic!("unexpected {other:?}"),
            }
        }
    }

    #[test]
    fn an_unreadable_directory_is_reported_as_what_went_wrong() {
        let mut rig = rig("worker-missing");
        let dir = rig.tmp.path().join("nope");
        assert_eq!(rig.ask(list(&dir)), Done::Listed { dir, result: Err(Failure::NotFound), total: 0 });
    }

    #[test]
    fn deleting_goes_through_the_worker_and_says_what_was_deleted() {
        let mut rig = rig("worker-recycle");
        // A link is taken away without the Recycle Bin, which keeps the test out of the real one.
        let kept = rig.tmp.file("target/kept.txt", "still here");
        let link = rig.tmp.path().join("link");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(rig.tmp.path().join("target")).output();
        assert!(made.expect("mklink runs").status.success());
        assert_eq!(rig.fs(FsRequest::Recycle { paths: vec![link.clone()] }), Ok(FsOutcome::Recycled { names: vec!["link".into()] }));
        assert!(link.symlink_metadata().is_err() && kept.exists());
        assert_eq!(rig.fs(FsRequest::Recycle { paths: vec![link] }), Err(Failure::NotFound));
        let data = rig.tmp.path().join("data");
        fs::create_dir_all(&data).expect("dirs");
        assert_eq!(rig.fs(FsRequest::Recycle { paths: vec![data] }), Err(Failure::Refused), "not the folder the settings live in");
    }

    #[test]
    fn several_things_are_moved_in_one_go_and_the_first_that_cannot_be_stops_the_rest() {
        let mut rig = rig("worker-many");
        let (a, b) = (rig.tmp.file("box/a.txt", ""), rig.tmp.file("box/b.txt", ""));
        let to = rig.tmp.path().join("to");
        fs::create_dir_all(&to).expect("dirs");
        let moved = rig.fs(FsRequest::Move { moves: vec![(a.clone(), to.clone()), (b.clone(), to.clone())], undo: false });
        assert_eq!(moved, Ok(FsOutcome::Moved { moved: vec![(a, to.join("a.txt")), (b, to.join("b.txt"))], undo: false }));
        assert!(to.join("a.txt").is_file() && to.join("b.txt").is_file());

        let (gone, c) = (rig.tmp.path().join("box").join("none.txt"), rig.tmp.file("box/c.txt", ""));
        let stopped = rig.fs(FsRequest::Move { moves: vec![(gone, to.clone()), (c.clone(), to.clone())], undo: false });
        assert_eq!(stopped, Err(Failure::NotFound));
        assert!(c.is_file(), "what came after it stays where it was");
    }

    #[test]
    fn rename_move_and_new_folder_report_what_happened() {
        let mut rig = rig("worker-ops");
        rig.tmp.file("box/a.txt", "");
        let dir = rig.tmp.path().join("box");

        assert_eq!(rig.fs(FsRequest::MakeDir { dir: dir.clone(), name: "sub".into() }), Ok(FsOutcome::MadeDir { name: "sub".into() }));
        let renamed = rig.fs(FsRequest::Rename { dir: dir.clone(), from: "a.txt".into(), to: "b.txt".into() });
        assert_eq!(renamed, Ok(FsOutcome::Renamed { name: "b.txt".into() }));

        let (from, to_dir) = (dir.join("b.txt"), dir.join("sub"));
        let moved = rig.fs(FsRequest::Move { moves: vec![(from.clone(), to_dir.clone())], undo: false });
        assert_eq!(moved, Ok(FsOutcome::Moved { moved: vec![(from, to_dir.join("b.txt"))], undo: false }));
    }

    #[test]
    fn a_failed_operation_says_what_kind_of_failure_it_was() {
        let mut rig = rig("worker-fail");
        let dir = rig.tmp.dir("box");
        let failed = rig.fs(FsRequest::Rename { dir, from: "ghost.txt".into(), to: "b.txt".into() });
        assert_eq!(failed, Err(Failure::NotFound));
    }

    #[test]
    fn panel_folders_are_created_in_the_home_folder_under_free_names() {
        let mut rig = rig("worker-home");
        let home = rig.tmp.path().join("data").join("Folders");
        assert_eq!(rig.fs(new_panel_folder()), Ok(FsOutcome::PanelFolderCreated { path: home.join("Новая папка") }));
        assert_eq!(rig.fs(new_panel_folder()), Ok(FsOutcome::PanelFolderCreated { path: home.join("Новая папка (2)") }));
        assert!(home.join("Новая папка (2)").is_dir());
    }

    #[test]
    fn settings_are_written_before_the_worker_stops() {
        let mut rig = rig("worker-save");
        rig.worker.send(Job::Save("first".into()));
        rig.worker.send(Job::Save("last".into()));
        rig.worker.finish();
        let config = rig.tmp.path().join("data").join("config.toml");
        assert_eq!(fs::read_to_string(config).expect("saved"), "last");
    }

    #[test]
    fn exported_settings_can_be_imported_again() {
        let mut rig = rig("worker-export");
        let mut config = Config::default();
        config.behavior.stretch = true;
        let path = rig.tmp.path().join("my settings.toml");
        assert_eq!(rig.ask(Job::Export { path: path.clone(), text: config.to_toml() }), Done::Exported(Ok(())));
        assert_eq!(rig.ask(Job::Import(path)), Done::Imported(Some(config)));
    }

    #[test]
    fn a_file_that_is_not_settings_is_not_imported() {
        let mut rig = rig("worker-import");
        let odd = rig.tmp.file("notes.toml", "look = [this is not valid");
        assert_eq!(rig.ask(Job::Import(odd)), Done::Imported(None));
        assert_eq!(rig.ask(Job::Import(rig.tmp.path().join("missing.toml"))), Done::Imported(None));
    }

    #[test]
    fn exporting_to_a_place_that_cannot_be_written_fails_in_words() {
        let mut rig = rig("worker-export-fail");
        let nowhere = rig.tmp.path().join("no-such-folder").join("settings.toml");
        assert_eq!(rig.ask(Job::Export { path: nowhere, text: String::new() }), Done::Exported(Err(Failure::NotFound)));
    }

    #[test]
    fn dropped_things_become_the_folders_to_add() {
        let mut rig = rig("worker-drop");
        let file = rig.tmp.file("box/a.txt", "");
        let dir = rig.tmp.dir("other");
        let done = rig.ask(Job::Dropped(vec![file, dir.clone(), rig.tmp.path().join("gone")]));
        assert_eq!(done, Done::Folders(vec![rig.tmp.path().join("box"), dir]));
    }

    #[test]
    fn icons_are_fetched_on_their_own_thread() {
        let mut rig = rig("worker-icon");
        let program = Path::new("C:\\Windows\\explorer.exe");
        let request = IconRequest { key: IconKey::new(program, 32, false), path: program.to_owned(), px: 32, thumb: false, whole: false };
        match rig.ask(Job::Icon(request.clone())) {
            Done::Icon { key, bitmap } => {
                assert_eq!(key, request.key);
                assert_eq!(bitmap.map(|icon| (icon.width, icon.height)), Some((32, 32)));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn a_search_runs_on_its_own_thread_and_answers_for_the_words_it_was_given() {
        let mut rig = rig("worker-search");
        rig.tmp.file("box/deep/down/Отчёт.docx", "");
        rig.tmp.file("box/notes.txt", "");
        let dir = rig.tmp.path().join("box");
        match rig.ask(Job::Search { dir: dir.clone(), query: "отч".into(), hidden: false }) {
            Done::Found { dir: searched, query, entries } => {
                assert_eq!((searched, query.as_str()), (dir, "отч"));
                assert_eq!(entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["deep\\down\\Отчёт.docx"]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn a_search_given_up_before_it_starts_reports_nothing() {
        let rig = rig("worker-search-stop");
        rig.tmp.file("box/a.txt", "");
        let dir = rig.tmp.path().join("box");
        // The first is overtaken by the second before the thread can have finished both.
        rig.worker.send(Job::Search { dir: dir.clone(), query: "zzz".into(), hidden: false });
        rig.worker.send(Job::Search { dir: dir.clone(), query: "a".into(), hidden: false });
        let mut answers = Vec::new();
        while let Ok(()) = rig.ticks.recv_timeout(Duration::from_millis(600)) {
            answers.extend(rig.worker.results());
        }
        let last = answers.last().expect("the latest search answers");
        assert!(matches!(last, Done::Found { query, entries, .. } if query == "a" && entries.len() == 1), "{answers:?}");
    }

    #[test]
    fn a_chosen_picture_is_taken_in_and_a_file_that_is_not_one_is_refused() {
        let mut rig = rig("worker-picture");
        let picture = rig.tmp.file("logo.png", "pixels");
        let Done::PictureKept(Ok(name)) = rig.ask(Job::KeepPicture(picture)) else { panic!("kept") };
        assert!(rig.tmp.path().join("data").join("icons").join(&name).is_file());
        let text = rig.tmp.file("notes.txt", "words");
        assert_eq!(rig.ask(Job::KeepPicture(text)), Done::PictureKept(Err(Failure::NotAPicture)));
    }

    #[test]
    fn the_newest_icon_request_is_served_first_and_a_backlog_too_long_loses_its_oldest() {
        let queue = IconQueue::default();
        let request = |n: usize| {
            let path = PathBuf::from(format!("C:\\pictures\\{n}.png"));
            IconRequest { key: IconKey::new(&path, 40, true), path, px: 40, thumb: true, whole: false }
        };
        assert_eq!(queue.push(request(1)), None);
        assert_eq!(queue.push(request(2)), None);
        assert_eq!(queue.pop(), Some(request(2)), "what was asked for last is what is on screen now");
        assert_eq!(queue.pop(), Some(request(1)));

        let given_up: Vec<_> = (0..ICON_BACKLOG + 2).filter_map(|n| queue.push(request(n))).collect();
        assert_eq!(given_up, [request(0), request(1)], "the oldest are handed back, not fetched");
        queue.close();
        assert_eq!(queue.pop(), None, "a closed queue lets its threads go");
    }

    #[test]
    fn a_quiet_look_for_updates_made_lately_is_answered_without_the_network() {
        let mut rig = rig("worker-update");
        let stamp = rig.tmp.path().join("data").join("update-check");
        fs::create_dir_all(stamp.parent().expect("parent")).expect("dirs");
        update::mark_checked(&stamp);
        assert_eq!(rig.ask(Job::CheckUpdate { manual: false }), Done::Update(Ok(None)));
    }
}
