//! The shell around the core: it feeds events to the reducer, carries out the effects
//! the reducer asks for, and shows what the views describe. It decides nothing itself.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use loftbar_core::config::{Config, FolderConfig, Hotkey, Position};
use loftbar_core::i18n::{Lang, Strings, fill};
use loftbar_core::model::{ICON_SOURCES, PICTURE_EXTS};
use loftbar_core::release::Manifest;
use loftbar_core::state::{
    AppState, EditMsg, Effect, Failure, Mods, Msg, Pointer, PointerKind, SharedEdges, Surface as Place, SystemToggles, TimerId,
};
use loftbar_core::update::update;
use loftbar_core::view;
use loftbar_platform::{
    AppBar, DropZone, EDIT_WINDOW, EdgeSensor, EditEvent, EditField, Event, FolderWatch, Gfx, Interaction, KnownFolder, Monitor, MouseKind,
    Result, Shortcut, Slide, Surface, SurfaceKind, SystemWatch, WindowId,
};

use crate::fonts;
use crate::log;
use crate::paths::{AFTER_UPDATE, Paths};
use crate::update::UpdateError;
use crate::worker::{Done, Job, Worker};

const PANEL: WindowId = WindowId(0);
const FLYOUT: WindowId = WindowId(1);
const MENU: WindowId = WindowId(2);
const SETTINGS: WindowId = WindowId(3);
const TOAST: WindowId = WindowId(4);
const CONFIRM: WindowId = WindowId(5);
const TIP: WindowId = WindowId(6);
const PREVIEW: WindowId = WindowId(7);
/// Edge sensors, one for each monitor the panel is not on, are numbered from here.
const FIRST_SENSOR: u8 = 16;
const MAX_SENSORS: usize = 15;

/// Timers of the shell itself, clear of the reducer's.
const SAVE_TIMER: u32 = 100;
const SYSTEM_TIMER: u32 = 101;
const SENSOR_TIMER: u32 = 102;
const SCREEN_TIMER: u32 = 103;
const DROP_TIMER: u32 = 104;
const RESTART_TIMER: u32 = 105;
/// A program that came to the front may fill its monitor only a moment later: it is
/// looked at again after each of these waits.
const SCREEN_SETTLE_MS: [u32; 3] = [600, 2000, 5000];
/// While a program has a monitor to itself, how often it is asked whether it still does:
/// it may leave without the user's work changing hands.
const SCREEN_WATCH_MS: u32 = 2000;
/// Settings are written once things have been quiet for this long: a slider drag is one save.
const SAVE_DELAY_MS: u32 = 400;
/// Windows announces one change of appearance with a burst of messages.
const SYSTEM_SETTLE_MS: u32 = 200;

const WEBSITE: &str = "https://github.com/Kushisusumita/loftbar";
const EXPORT_NAME: &str = "loftbar-settings.toml";

/// How often a new version that waits for Windows to finish a copy looks again.
const RESTART_RETRY_MS: u32 = 2000;

/// How the program leaves.
#[derive(Clone, Copy)]
enum Leave {
    /// Now, whatever is going on.
    AtOnce,
    /// With its windows gone now, and the process once Windows has finished moving
    /// or copying what was dropped on a folder.
    WhenWorkIsDone,
}

/// How long after dragged files left a window, or were let go on it, the program looks
/// at whether the user is with it at all.
const DROP_SETTLE_MS: u32 = 600;

const TIMERS: [TimerId; 11] = [
    TimerId::Hold,
    TimerId::Reveal,
    TimerId::Toast,
    TimerId::Die,
    TimerId::UpdateCheck,
    TimerId::Tip,
    TimerId::Search,
    TimerId::Refresh,
    TimerId::DragScroll,
    TimerId::Recheck,
    TimerId::Spring,
];

fn timer_code(id: TimerId) -> u32 {
    match id {
        TimerId::Hold => 1,
        TimerId::Reveal => 2,
        TimerId::Toast => 3,
        TimerId::Die => 4,
        TimerId::UpdateCheck => 5,
        TimerId::Tip => 6,
        TimerId::Search => 7,
        TimerId::Refresh => 8,
        TimerId::DragScroll => 9,
        TimerId::Recheck => 10,
        TimerId::Spring => 11,
    }
}

fn timer_id(code: u32) -> Option<TimerId> {
    TIMERS.into_iter().find(|id| timer_code(*id) == code)
}

/// The folders a first run starts with, named in the user's language. Their icons are
/// the ones their names suggest.
fn starter_folders(t: &Strings) -> Vec<FolderConfig> {
    loftbar_platform::known_folders()
        .into_iter()
        .map(|(kind, path)| {
            let title = match kind {
                KnownFolder::Music => t.music,
                KnownFolder::Downloads => t.downloads,
                KnownFolder::Documents => t.documents,
                KnownFolder::Pictures => t.pictures,
                KnownFolder::Videos => t.videos,
            };
            FolderConfig { path, title: title.to_owned(), icon: None, pinned: true, id: None, picture: None, query: None }
        })
        .collect()
}

/// Reads the settings. A first run gets the starter folders; a file that cannot be
/// understood is set aside, not overwritten, and defaults are used.
fn load_config(paths: &Paths, t: &Strings) -> Config {
    let fresh = || Config { folders: starter_folders(t), ..Config::default() };
    let small = fs::metadata(&paths.config).is_ok_and(|m| m.len() <= Config::MAX_BYTES as u64);
    let Some(text) = small.then(|| fs::read_to_string(&paths.config).ok()).flatten() else {
        if paths.config.exists() {
            log::error("the settings file is too large or unreadable; starting with defaults");
        }
        return fresh();
    };
    Config::from_toml(&text).unwrap_or_else(|error| {
        log::error(&format!("{error}; the file is kept as config.toml.bad"));
        let _ = fs::copy(&paths.config, paths.config.with_extension("toml.bad"));
        fresh()
    })
}

/// The keys of a setting as Windows is asked for them.
fn shortcut(keys: Hotkey) -> Option<Shortcut> {
    // The numbers Windows knows the space bar and the key left of the figures under.
    const SPACE: u16 = 0x20;
    const BACKQUOTE: u16 = 0xC0;
    let none = Shortcut { ctrl: false, alt: false, shift: false, win: false, key: SPACE };
    match keys {
        Hotkey::Off => None,
        Hotkey::CtrlAltSpace => Some(Shortcut { ctrl: true, alt: true, ..none }),
        Hotkey::CtrlShiftSpace => Some(Shortcut { ctrl: true, shift: true, ..none }),
        Hotkey::AltBackquote => Some(Shortcut { alt: true, key: BACKQUOTE, ..none }),
        Hotkey::WinAltSpace => Some(Shortcut { win: true, alt: true, ..none }),
    }
}

fn system_toggles() -> SystemToggles {
    SystemToggles { taskbar_auto_hide: loftbar_platform::taskbar_auto_hide(), autostart: loftbar_platform::autostart() }
}

/// A surface that could not be drawn is logged; the others still are.
fn report(result: Result<()>) {
    if let Err(error) = result {
        log::error(&error.to_string());
    }
}

/// Whether a pointer at `cursor` (screen pixels) rests on `edge` of the monitor with
/// these bounds (left, top, right, bottom).
fn at_edge((left, top, right, bottom): (i32, i32, i32, i32), edge: Position, (x, y): (i32, i32)) -> bool {
    let inside = (left..right).contains(&x) && (top..bottom).contains(&y);
    inside
        && match edge {
            Position::Top => y == top,
            Position::Left => x == left,
            Position::Right => x == right - 1,
        }
}

/// Why an update did not happen, in the user's language.
fn update_error_text(error: &UpdateError, t: &Strings) -> String {
    match error {
        UpdateError::Network(detail) => {
            log::error(&format!("update: {detail}"));
            t.err_network.to_owned()
        }
        UpdateError::Untrusted => t.err_signature.to_owned(),
        UpdateError::NoWriteAccess => t.err_no_write_access.to_owned(),
        UpdateError::Closing => String::new(),
    }
}

/// Where the edge sensors lie: recomputed only when one of these changes.
#[derive(Clone, PartialEq)]
struct SensorPlan {
    others: Vec<Monitor>,
    edge: Position,
}

pub struct Shell {
    state: AppState,
    gfx: Rc<Gfx>,
    /// Every monitor of the desktop; the panel is on `monitor`.
    monitors: Vec<Monitor>,
    monitor: Monitor,
    panel: Surface,
    flyout: Surface,
    menu: Surface,
    settings: Surface,
    confirm: Surface,
    toast: Surface,
    tip: Surface,
    /// A look at a file: it lies over the folder window and leaves it the keyboard.
    preview: Surface,
    sensors: Vec<EdgeSensor>,
    sensor_plan: Option<SensorPlan>,
    /// The sensor the pointer is resting on, waiting out the dwell.
    summoned_by: Option<usize>,
    /// The panel was just moved under a resting pointer and must be told so.
    poke_panel: bool,
    /// The full-screen program the log was last told about.
    held_back_by: Option<isize>,
    /// The monitors, by id, that a full-screen program has to itself.
    taken: Vec<isize>,
    /// The panel is asked to keep to the desktop, and a program is in front.
    off_desktop: bool,
    /// How many of the looks after a change of program are still to come.
    screen_looks: usize,
    edit: EditField,
    appbar: AppBar,
    /// The panel and the folder window take in files that are dragged onto them.
    _drop_zones: Vec<DropZone>,
    worker: Worker,
    watch: Option<SystemWatch>,
    /// The directories the shell tells us about, and the standing request for it.
    watched: Vec<PathBuf>,
    folder_watch: Option<FolderWatch>,
    paths: Paths,
    /// The newer version the last look for updates found.
    found: Option<Manifest>,
    /// There were no settings yet: this is the first time the program runs here.
    first_run: bool,
    /// Messages produced while carrying out effects, waiting for their turn.
    inbox: VecDeque<Msg>,
}

impl Shell {
    pub fn new(paths: Paths) -> Result<Self> {
        let gfx = Rc::new(Gfx::new()?);
        let monitors = loftbar_platform::monitors();
        let monitor = monitors.first().copied().unwrap_or_else(loftbar_platform::monitor);
        let surface = |id, kind| Surface::new(Rc::clone(&gfx), id, kind, monitor);
        let panel = surface(PANEL, SurfaceKind::Panel)?;
        let flyout = surface(FLYOUT, SurfaceKind::Popup)?;
        let takes_drops = |surface: &Surface, window| {
            DropZone::new(surface, window).inspect_err(|e| log::error(&format!("nothing can be dropped on a window: {e}"))).ok()
        };
        let drop_zones = [takes_drops(&panel, PANEL), takes_drops(&flyout, FLYOUT)].into_iter().flatten().collect();

        let first_run = !paths.config.exists();
        let system_lang = Lang::from_locale(&loftbar_platform::user_language());
        let mut state = AppState::new(load_config(&paths, system_lang.strings()), monitor.size, system_lang);
        state.taskbar = monitor.bottom_reserved;
        state.pictures_dir = paths.pictures.clone();
        state.sys = loftbar_platform::system_look();
        state.toggles = system_toggles();

        let waker = loftbar_platform::waker();
        Ok(Self {
            state,
            flyout,
            menu: surface(MENU, SurfaceKind::Menu)?,
            settings: surface(SETTINGS, SurfaceKind::Popup)?,
            confirm: surface(CONFIRM, SurfaceKind::Menu)?,
            toast: surface(TOAST, SurfaceKind::Passive)?,
            tip: surface(TIP, SurfaceKind::Said)?,
            preview: surface(PREVIEW, SurfaceKind::Passive)?,
            sensors: Vec::new(),
            sensor_plan: None,
            summoned_by: None,
            poke_panel: false,
            held_back_by: None,
            taken: Vec::new(),
            off_desktop: false,
            screen_looks: 0,
            edit: EditField::new()?,
            appbar: AppBar::new(&panel),
            _drop_zones: drop_zones,
            panel,
            monitors,
            monitor,
            worker: Worker::start(paths.clone(), move || waker.wake()),
            watch: SystemWatch::new(waker).inspect_err(|e| log::error(&format!("colour changes are not watched: {e}"))).ok(),
            gfx,
            paths,
            watched: Vec::new(),
            folder_watch: None,
            found: None,
            first_run,
            inbox: VecDeque::new(),
        })
    }

    pub fn handle(&mut self, event: Event) {
        match event {
            Event::Started => {
                // Before anything is drawn: the font the settings name may be one of ours.
                self.reload_fonts();
                self.send(Msg::SystemFolders(loftbar_platform::system_folders()));
                self.send(Msg::Neighbours(self.shared_edges(&self.monitor)));
                self.look_at_screens();
                self.send(Msg::Started);
                // A panel that hides shows nothing at all when first started; the
                // settings window says that it is here and what it can do.
                if self.first_run {
                    self.send(Msg::Summon);
                }
            }
            Event::Summoned => self.send(Msg::Summon),
            Event::DiskChanged => self.send(Msg::DiskChanged),
            Event::Mouse { window, kind, .. } if window.0 >= FIRST_SENSOR => self.sensor(usize::from(window.0 - FIRST_SENSOR), kind),
            Event::Mouse { window, kind, x, y, mods } => self.mouse(window, kind, x, y, mods),
            Event::Key { window, key, mods } => {
                if let Some((_, place)) = self.surface(window) {
                    self.send(Msg::Key { surface: place, key, mods });
                }
            }
            // One of our windows closing hands the foreground to a stranger for a moment
            // before another of ours takes it. What counts is where the user is by the
            // time the news is read: if that is one of our windows, nobody left.
            Event::Activation { active: false, within_app: false, .. } | Event::WentElsewhere => {
                if !loftbar_platform::foreground_is_ours() {
                    self.send(Msg::Deactivated);
                }
                // Another program in front may be one that fills a monitor, now or in a
                // moment, or the first one that is not the desktop.
                self.look_at_screens();
                self.screen_looks = SCREEN_SETTLE_MS.len();
                loftbar_platform::set_timer(SCREEN_TIMER, SCREEN_SETTLE_MS[0]);
            }
            Event::Activation { .. } => {}
            Event::Timer(SAVE_TIMER) => self.worker.send(Job::Save(self.state.config().to_toml())),
            Event::Timer(SYSTEM_TIMER) => self.refresh_system(),
            Event::Timer(SENSOR_TIMER) => self.summon(),
            Event::Timer(SCREEN_TIMER) => {
                self.look_at_screens();
                self.screen_looks = self.screen_looks.saturating_sub(1);
                let settling = SCREEN_SETTLE_MS.len().checked_sub(self.screen_looks).and_then(|next| SCREEN_SETTLE_MS.get(next));
                match settling.filter(|_| self.screen_looks > 0) {
                    Some(wait) => loftbar_platform::set_timer(SCREEN_TIMER, *wait),
                    None if !self.taken.is_empty() => loftbar_platform::set_timer(SCREEN_TIMER, SCREEN_WATCH_MS),
                    None => {}
                }
            }
            // Files dragged from another program bring the panel out, and a folder
            // window with it, without the user ever being in them. With the files gone
            // and the user still elsewhere, nothing else would put them away again.
            Event::Timer(DROP_TIMER) => {
                if self.state.dropping.is_none() && !loftbar_platform::foreground_is_ours() {
                    self.send(Msg::Deactivated);
                }
            }
            // The copy the new version waited for may be over: the reducer decides again
            // whether this is a moment that interrupts nothing.
            Event::Timer(RESTART_TIMER) => {
                if loftbar_platform::shell_at_work() {
                    loftbar_platform::set_timer(RESTART_TIMER, RESTART_RETRY_MS);
                } else {
                    self.send(Msg::UpdateInstalled);
                }
            }
            Event::Timer(code) => {
                if let Some(id) = timer_id(code) {
                    self.send(Msg::Timer(id));
                }
            }
            Event::Wake => self.wake(),
            Event::SlideDone(window) if window == PANEL => report(self.panel.slide_done()),
            Event::SlideDone(_) => {}
            Event::ExitDone(window) => {
                if let Some((surface, _)) = self.surface(window) {
                    report(surface.exit_done());
                }
            }
            Event::Settled(window) => {
                if let Some((surface, _)) = self.surface(window) {
                    surface.settle();
                }
            }
            Event::Edit(edit) => self.send(Msg::Edit(match edit {
                EditEvent::Changed(text) => EditMsg::Changed(text),
                EditEvent::Commit => EditMsg::Commit,
                EditEvent::Cancel => EditMsg::Cancel,
                EditEvent::Blur => EditMsg::Blur,
            })),
            Event::DragOver { window, on } => {
                if let Some((_, place)) = self.surface(window) {
                    // Something dragged to the edge brings the panel out at once: the
                    // hand is already there, holding what it means to drop.
                    if place == Place::Panel && self.state.dropping.as_ref().is_none_or(|over| over.surface != place) {
                        self.reveal_now();
                    }
                    loftbar_platform::cancel_timer(DROP_TIMER);
                    self.send(Msg::DropOver { surface: place, on });
                }
            }
            Event::DragLeft { window } => {
                if let Some((_, place)) = self.surface(window) {
                    self.send(Msg::DropLeft { surface: place });
                    if place == Place::Panel {
                        self.send(Msg::PanelHover(false));
                    }
                    loftbar_platform::set_timer(DROP_TIMER, DROP_SETTLE_MS);
                }
            }
            Event::Dropped(paths) => self.worker.send(Job::Dropped(paths)),
            Event::DragEnded => self.send(Msg::DragEnded),
            Event::Shortcut => self.send(Msg::Hotkey),
            Event::ClipboardChanged => self.send(Msg::ClipboardChanged),
            Event::Pasted(taken) => self.send(Msg::Pasted(taken)),
            Event::SystemChanged => loftbar_platform::set_timer(SYSTEM_TIMER, SYSTEM_SETTLE_MS),
            // Windows is ending the session, or whoever removes the program asks it to
            // go: neither waits.
            Event::Quit => self.quit(Leave::AtOnce),
        }
        self.present();
    }

    fn surface(&mut self, window: WindowId) -> Option<(&mut Surface, Place)> {
        match window {
            PANEL => Some((&mut self.panel, Place::Panel)),
            FLYOUT => Some((&mut self.flyout, Place::Flyout)),
            MENU => Some((&mut self.menu, Place::Menu)),
            SETTINGS => Some((&mut self.settings, Place::Settings)),
            // Neither has anything to scroll; their wheel turns go to the menu, which is
            // not open while they are, and are ignored there.
            TOAST => Some((&mut self.toast, Place::Menu)),
            CONFIRM => Some((&mut self.confirm, Place::Menu)),
            TIP => Some((&mut self.tip, Place::Menu)),
            PREVIEW => Some((&mut self.preview, Place::Menu)),
            _ => None,
        }
    }

    fn mouse(&mut self, window: WindowId, kind: MouseKind, x: i32, y: i32, mods: Mods) {
        let Some((surface, place)) = self.surface(window) else { return };
        let interactions = match surface.pointer(kind, x, y) {
            Ok(interactions) => interactions,
            Err(error) => return log::error(&error.to_string()),
        };
        for interaction in interactions {
            let pointer = |kind, target, at, rect| Msg::Pointer(Pointer { kind, target, at, rect, mods });
            let msg = match interaction {
                Interaction::Hover(inside) if window == PANEL => {
                    // A game or a presentation has the screen, or the panel keeps to the
                    // desktop and a program is in front: the edge does not summon the panel.
                    if inside && !self.state.panel_shown() && self.edge_closed(self.monitor) {
                        continue;
                    }
                    // Coming back to a panel that still stands there needs no dwell.
                    if inside && self.panel.is_lingering() {
                        self.reveal_now();
                        continue;
                    }
                    Msg::PanelHover(inside)
                }
                Interaction::Hover(false) => Msg::PointerLeft,
                Interaction::Hover(true) => continue,
                Interaction::Enter { target, rect } => pointer(PointerKind::Enter, target, Default::default(), rect),
                Interaction::Click { target, at, rect } => pointer(PointerKind::Click, target, at, rect),
                Interaction::Context { target, at, rect } => pointer(PointerKind::Context, target, at, rect),
                Interaction::Drag { target, fraction, spot } => Msg::Drag { target, fraction, spot },
                Interaction::Grab { target, at, rect } => Msg::Grab { surface: place, target, at, rect },
                Interaction::Carry(at) => Msg::Carry { at },
                Interaction::Release => Msg::Release,
                // With Ctrl held the wheel does not scroll: it brings what is shown
                // closer or sets it further off, as it does in File Explorer.
                Interaction::Wheel(delta) if mods.ctrl => Msg::Zoom { surface: place, closer: delta < 0.0 },
                Interaction::Wheel(delta) => Msg::Wheel { surface: place, delta },
            };
            self.send(msg);
        }
    }

    /// Looks at what is on the monitors now: which of them a game, a film or a slide show
    /// has to itself, and whether the panel, asked to keep to the desktop, has a program
    /// in front of it. The edges of the screen follow from that: see [`Self::closed`].
    /// What has a monitor goes to the log once: a panel that will not come out can then
    /// be explained.
    fn look_at_screens(&mut self) {
        let apps = loftbar_platform::fullscreen_apps_on(&self.monitors);
        if let Some(app) = apps.iter().flatten().next()
            && self.held_back_by != Some(app.id)
        {
            self.held_back_by = Some(app.id);
            log::note(&format!("the screen edge summons nothing while {} has the monitor", app.what));
        }
        let taken = |(monitor, app): (&Monitor, &Option<_>)| app.is_some().then_some(monitor.id);
        self.taken = self.monitors.iter().zip(&apps).filter_map(taken).collect();
        let keeps_to_desktop = self.state.behavior.desktop_only && self.state.behavior.auto_hide;
        self.off_desktop = keeps_to_desktop && !loftbar_platform::desktop_in_front() && !loftbar_platform::foreground_is_ours();
        if !self.taken.is_empty() && self.screen_looks == 0 {
            loftbar_platform::set_timer(SCREEN_TIMER, SCREEN_WATCH_MS);
        }
    }

    /// Whether the edge of the monitor with this id summons nothing just now. The panel's
    /// own window and the sensors keep away from such an edge altogether, so that the
    /// pointer there stays the business of the program under it.
    fn closed(&self, monitor: isize) -> bool {
        self.off_desktop || self.taken.contains(&monitor)
    }

    /// Looks again, and says whether the edge of `monitor` is closed.
    fn edge_closed(&mut self, monitor: Monitor) -> bool {
        self.look_at_screens();
        self.closed(monitor.id)
    }

    /// Brings the panel out without the dwell the screen edge normally asks for.
    fn reveal_now(&mut self) {
        self.send(Msg::PanelHover(true));
        self.send(Msg::Timer(TimerId::Reveal));
    }

    // ── Other monitors ──────────────────────────────────────────────────────────

    /// The pointer came onto, or left, the edge of a monitor the panel is not on.
    fn sensor(&mut self, index: usize, kind: MouseKind) {
        match kind {
            MouseKind::Move if self.summoned_by != Some(index) => {
                self.summoned_by = Some(index);
                loftbar_platform::set_timer(SENSOR_TIMER, self.state.behavior.reveal_ms());
            }
            MouseKind::Leave if self.summoned_by == Some(index) => {
                self.summoned_by = None;
                loftbar_platform::cancel_timer(SENSOR_TIMER);
            }
            _ => {}
        }
    }

    /// The edges of `monitor` that another monitor lies beyond.
    fn shared_edges(&self, monitor: &Monitor) -> SharedEdges {
        let others: Vec<_> = self.monitors.iter().filter(|m| m.id != monitor.id).map(|m| m.bounds()).collect();
        SharedEdges::of(monitor.bounds(), &others)
    }

    /// The pointer stayed on another monitor's edge: the panel moves there and comes out.
    fn summon(&mut self) {
        let wanted = self.summoned_by.take().and_then(|index| self.sensor_plan.as_ref()?.others.get(index).copied());
        let Some(monitor) = wanted else { return };
        let still_there = at_edge(monitor.bounds(), self.state.look.position, loftbar_platform::cursor());
        if !still_there || self.state.busy() || self.edge_closed(monitor) {
            return;
        }
        self.monitor = monitor;
        self.send(Msg::Screen { size: monitor.size, taskbar: monitor.bottom_reserved });
        self.send(Msg::Neighbours(self.shared_edges(&monitor)));
        self.reveal_now();
        self.poke_panel = true;
    }

    /// Lays a sensor along the panel's edge of every monitor the panel is not on, while
    /// the panel hides itself. A panel that is always on screen stays where it is.
    fn arrange_sensors(&mut self) {
        let hiding = self.state.behavior.auto_hide;
        let (edge, mind) = (self.state.look.position, self.state.behavior.mind_monitors);
        // Not on a monitor whose edge another monitor lies beyond: the pointer must
        // cross there freely.
        let free = |m: &&Monitor| !(mind && self.shared_edges(m).has(edge));
        let elsewhere = self.monitors.iter().filter(|m| hiding && m.id != self.monitor.id && !self.closed(m.id));
        let others: Vec<Monitor> = elsewhere.filter(free).take(MAX_SENSORS).copied().collect();
        let plan = SensorPlan { others, edge };
        if self.sensor_plan.as_ref() == Some(&plan) {
            return;
        }
        while self.sensors.len() < plan.others.len() {
            match EdgeSensor::new(WindowId(FIRST_SENSOR + self.sensors.len() as u8)) {
                Ok(sensor) => self.sensors.push(sensor),
                Err(error) => return log::error(&format!("a screen edge is not watched: {error}")),
            }
        }
        for (index, sensor) in self.sensors.iter().enumerate() {
            match plan.others.get(index) {
                Some(monitor) => sensor.watch(*monitor, plan.edge),
                None => sensor.rest(),
            }
        }
        self.sensor_plan = Some(plan);
    }

    // ── The reducer and its effects ─────────────────────────────────────────────

    /// Runs a message through the reducer, carries out its effects, and does the same
    /// for whatever messages those effects produce.
    fn send(&mut self, msg: Msg) {
        self.inbox.push_back(msg);
        while let Some(msg) = self.inbox.pop_front() {
            for effect in update(&mut self.state, msg, &*self.gfx) {
                self.run(effect);
            }
        }
    }

    fn notice(&mut self, template: &str, detail: &str) {
        self.inbox.push_back(Msg::Notice(fill(template, &[detail])));
    }

    /// The window a system dialog belongs over, so that it does not open behind it.
    fn dialog_owner(&self) -> Option<&Surface> {
        self.settings.is_visible().then_some(&self.settings)
    }

    fn run(&mut self, effect: Effect) {
        let t = self.state.t();
        match effect {
            Effect::ListDir(dir) => {
                let (order, hidden) = (self.state.behavior.order(), self.state.behavior.show_hidden);
                self.worker.send(Job::List { dir, order, hidden });
            }
            Effect::ReadSizes { dir, wanted } => self.worker.send(Job::Sizes { dir, wanted }),
            Effect::ReadText(path) => self.worker.send(Job::Peek(path)),
            Effect::Search { dir, query } => self.worker.send(Job::Search { dir, query, hidden: self.state.behavior.show_hidden }),
            Effect::StopSearch => self.worker.send(Job::StopSearch),
            Effect::PrepareSearch(dir) => self.worker.send(Job::Index { dir, hidden: self.state.behavior.show_hidden }),
            Effect::CountDir { tab, dir, id, again } => {
                let hidden = self.state.behavior.show_hidden;
                self.worker.send(Job::Count { tab, dir, known: id, again, hidden });
            }
            Effect::FetchFont(asked) => self.worker.send(Job::FetchFont(asked)),
            Effect::Fs(request) => self.worker.send(Job::Fs(request)),
            Effect::Open(path) => {
                if let Err(error) = loftbar_platform::open(&path) {
                    self.notice(t.err_open, &error.to_string());
                }
            }
            Effect::Reveal(path) => {
                if let Err(error) = loftbar_platform::reveal(&path) {
                    self.notice(t.err_open, &error.to_string());
                }
            }
            Effect::CopyFiles { paths, cut } => {
                if let Err(error) = loftbar_platform::copy_files(&paths, cut) {
                    self.notice(t.err_failed, &error.to_string());
                }
            }
            Effect::Paste(dir) => loftbar_platform::paste_into(dir),
            Effect::CopyText(text) => {
                if let Err(error) = loftbar_platform::set_clipboard_text(&text) {
                    log::note(&format!("the clipboard did not take the text: {error}"));
                }
            }
            Effect::PickPicture => {
                self.present();
                let kinds: Vec<&str> = PICTURE_EXTS.iter().chain(&ICON_SOURCES).copied().collect();
                match loftbar_platform::open_picture(self.dialog_owner(), t.pictures_kind, &kinds) {
                    Some(path) => self.worker.send(Job::KeepPicture(path)),
                    // Nothing was chosen: nothing is waiting for a picture any more.
                    None => self.inbox.push_back(Msg::PictureKept(Ok(None))),
                }
            }
            Effect::DeletePicture(name) => self.worker.send(Job::DeletePicture(name)),
            Effect::DragOut(paths) => {
                // Windows runs the drag from here on: the window lets go of what the
                // button was pressed on.
                if let Err(error) = self.flyout.hand_over() {
                    log::error(&error.to_string());
                }
                loftbar_platform::drag_out(paths);
            }
            Effect::Properties(path) => {
                self.present();
                if let Err(error) = loftbar_platform::properties(&path) {
                    self.notice(t.err_open, &error.to_string());
                }
            }
            Effect::SaveConfig => loftbar_platform::set_timer(SAVE_TIMER, SAVE_DELAY_MS),
            Effect::Timer(id, ms) => loftbar_platform::set_timer(timer_code(id), ms),
            Effect::CancelTimer(id) => loftbar_platform::cancel_timer(timer_code(id)),
            Effect::PickFolder => {
                self.present();
                let picked = loftbar_platform::pick_folder(self.dialog_owner());
                self.inbox.push_back(Msg::FolderPicked(picked));
            }
            Effect::SetTaskbarAutoHide(on) => {
                loftbar_platform::set_taskbar_auto_hide(on);
                loftbar_platform::set_timer(SYSTEM_TIMER, SYSTEM_SETTLE_MS);
            }
            Effect::SetHotkey(keys) => {
                if loftbar_platform::set_shortcut(shortcut(keys)).is_err() {
                    self.inbox.push_back(Msg::HotkeyRefused);
                }
            }
            Effect::SetAutostart(on) => {
                if let Err(error) = loftbar_platform::set_autostart(on) {
                    self.notice(t.err_autostart, &error.to_string());
                }
                self.inbox.push_back(Msg::Toggles(system_toggles()));
            }
            Effect::ExportConfig => {
                self.present();
                if let Some(path) = loftbar_platform::save_file(self.dialog_owner(), EXPORT_NAME, t.export) {
                    self.worker.send(Job::Export { path, text: self.state.config().to_toml() });
                }
            }
            Effect::ImportConfig => {
                self.present();
                if let Some(path) = loftbar_platform::open_file(self.dialog_owner(), t.import) {
                    self.worker.send(Job::Import(path));
                }
            }
            Effect::CheckUpdate { manual } => self.worker.send(Job::CheckUpdate { manual }),
            Effect::InstallUpdate => match self.found {
                Some(manifest) => self.worker.send(Job::InstallUpdate(manifest)),
                None => self.inbox.push_back(Msg::UpdateFound(None)),
            },
            Effect::Restart => {
                // Windows is still moving or copying what was dropped on a folder: the
                // new version takes over when that is done, not in the middle of it.
                if loftbar_platform::shell_at_work() {
                    loftbar_platform::set_timer(RESTART_TIMER, RESTART_RETRY_MS);
                } else {
                    self.restart();
                }
            }
            Effect::OpenWebsite => {
                if let Err(error) = loftbar_platform::open_url(WEBSITE) {
                    self.notice(t.err_open, &error.to_string());
                }
            }
            Effect::Quit => self.quit(Leave::WhenWorkIsDone),
        }
    }

    fn wake(&mut self) {
        let results: Vec<Done> = self.worker.results().collect();
        for done in results {
            let t = self.state.t();
            let msg = match done {
                Done::Listed { dir, result, total } => Msg::Listed { dir, result, total },
                Done::Sized { dir, sizes } => Msg::Sized { dir, sizes },
                Done::Peeked { path, lines } => Msg::TextRead { path, lines },
                Done::Counted { tab, found, id, again } => Msg::Counted { tab, found, id, again },
                Done::Pictures(names) => Msg::Pictures(names),
                Done::PictureKept(result) => Msg::PictureKept(result.map(Some)),
                Done::Moved { from, to } => Msg::DirMoved { from, to },
                Done::Found { dir, query, entries } => Msg::Found { dir, query, entries },
                Done::Fs(result) => Msg::Fs(result),
                Done::Exported(Ok(())) => Msg::Exported(true),
                Done::Exported(Err(failure)) => Msg::Notice(failure.text(t)),
                Done::Imported(config) => Msg::Imported(config),
                Done::FontFetched(Ok(files)) => {
                    // The family is called what its own files call it, not what was asked for.
                    let family = self.gfx.families_of(&files).into_iter().next();
                    self.reload_fonts();
                    Msg::FontFetched(family.ok_or(Failure::FontNotFetched))
                }
                Done::FontFetched(Err(failure)) => Msg::FontFetched(Err(failure)),
                Done::Folders(folders) => Msg::FoldersDropped(folders),
                Done::Icon { key, bitmap } => {
                    self.gfx.store_file_icon(key, bitmap);
                    // The stand-in on screen gives way to the icon at the next draw, wherever
                    // it is shown: a folder window, the panel, the icon picker, settings, a
                    // look at a file.
                    for surface in [&mut self.flyout, &mut self.panel, &mut self.menu, &mut self.settings, &mut self.preview] {
                        surface.invalidate();
                    }
                    continue;
                }
                Done::IconSkipped(key) => {
                    self.gfx.forget_file_icon(&key);
                    continue;
                }
                Done::Update(Ok(found)) => {
                    self.found = found;
                    Msg::UpdateFound(found.map(|manifest| manifest.version.to_string()))
                }
                Done::Update(Err(error)) | Done::Installed(Err(error)) => Msg::UpdateFailed(update_error_text(&error, t)),
                Done::Installed(Ok(())) => Msg::UpdateInstalled,
            };
            self.send(msg);
        }
        if self.watch.as_ref().is_some_and(SystemWatch::take_changed) {
            loftbar_platform::set_timer(SYSTEM_TIMER, SYSTEM_SETTLE_MS);
        }
    }

    /// Asks Windows again what it looks like and which screens there are.
    fn refresh_system(&mut self) {
        self.monitors = loftbar_platform::monitors();
        // The panel stays on its monitor while that one is connected.
        let current = self.monitors.iter().find(|m| m.id == self.monitor.id).or(self.monitors.first());
        self.monitor = current.copied().unwrap_or_else(loftbar_platform::monitor);
        self.sensor_plan = None;
        self.look_at_screens();
        self.send(Msg::Screen { size: self.monitor.size, taskbar: self.monitor.bottom_reserved });
        self.send(Msg::Neighbours(self.shared_edges(&self.monitor)));
        self.send(Msg::SystemLook(loftbar_platform::system_look()));
        self.send(Msg::Toggles(system_toggles()));
    }

    /// Shows the current state on every surface. Surfaces whose frame did not change
    /// return at once.
    /// Keeps the shell's change notices pointed at what is on the panel now: each
    /// folder and the directory it lies in, and the directory the folder window shows.
    fn watch_folders(&mut self) {
        let mut wanted: Vec<PathBuf> = Vec::new();
        let folders = self.state.pinned().flat_map(|f| [f.path.parent().map(Path::to_path_buf), Some(f.path.clone())]);
        // In the view in columns the directories above the open one are on show too.
        let above = self.state.open.as_ref().map_or(0, |open| open.panes.len());
        let columns = (0..above).filter_map(|level| self.state.dir_at(level));
        for dir in folders.flatten().chain(columns).chain(self.state.open_dir()) {
            if !wanted.contains(&dir) {
                wanted.push(dir);
            }
        }
        if wanted != self.watched {
            // The old request is withdrawn before the new one is made.
            self.folder_watch = None;
            self.folder_watch = FolderWatch::start(&wanted);
            self.watched = wanted;
        }
    }

    /// Everything on screen is drawn again from nothing: the font under it changed.
    fn redraw_all(&mut self) {
        let surfaces = [
            &mut self.panel,
            &mut self.flyout,
            &mut self.settings,
            &mut self.preview,
            &mut self.menu,
            &mut self.confirm,
            &mut self.toast,
            &mut self.tip,
        ];
        surfaces.into_iter().for_each(Surface::redraw);
    }

    /// Takes the fonts kept beside the settings as families to write in, and tells the
    /// reducer what families there are: those of Windows and those.
    fn reload_fonts(&mut self) {
        let mut fetched = self.gfx.load_fonts(&fonts::kept(&self.paths.fonts));
        let mut system = self.gfx.system_fonts();
        for names in [&mut system, &mut fetched] {
            names.sort_by_key(|name| name.to_lowercase());
            names.dedup();
        }
        self.redraw_all();
        self.send(Msg::Fonts { system, fetched });
    }

    fn present(&mut self) {
        self.watch_folders();
        self.gfx.set_language(self.state.lang());
        let (family, scale) = (self.state.look.family().map(str::to_owned), self.state.look.text_scale());
        loftbar_platform::set_edit_font(family.as_deref(), scale);
        if self.gfx.set_font(family.as_deref(), scale) {
            self.redraw_all();
        }
        let (state, measure, monitor) = (&self.state, &*self.gfx, self.monitor);
        let motion = state.behavior.motion;
        let edge = state.look.position;

        // A panel that never hides still makes way for a full-screen program on its
        // monitor, unless the user has something of the panel's open over it.
        let made_way = self.taken.contains(&monitor.id) && !state.panel_pinned();
        let slide = Slide { shown: state.panel_shown() && !made_way, edge, listens: !self.closed(monitor.id) };
        let panel = view::panel::build(state, measure);
        let flyout = view::flyout::build(state, measure);
        let menu = view::menu::build(state, measure);
        let panel_edit = panel.scene.edit.clone();
        let flyout_edit = flyout.as_ref().and_then(|f| f.scene.edit.clone());
        let menu_edit = menu.as_ref().and_then(|f| f.scene.edit.clone());

        // Later surfaces lie over earlier ones when they appear together.
        let shown = [
            self.panel.present(Some(panel), monitor, motion, Some(slide)),
            self.flyout.present(flyout, monitor, motion, None),
            self.settings.present(view::settings::build(state, measure), monitor, motion, None),
            self.preview.present(view::preview::build(state, measure), monitor, motion, None),
            self.menu.present(menu, monitor, motion, None),
            self.confirm.present(view::confirm::build(state, measure), monitor, motion, None),
            self.toast.present(view::toast::build(state, measure), monitor, motion, None),
            self.tip.present(view::tip::build(state, measure).filter(|_| state.panel_shown()), monitor, motion, None),
        ];
        shown.into_iter().for_each(report);

        // A panel that never hides keeps its strip of the desktop to itself.
        if state.behavior.auto_hide {
            self.appbar.release();
        } else {
            self.appbar.reserve(&self.panel, edge);
        }
        self.arrange_sensors();
        if std::mem::take(&mut self.poke_panel) && !self.panel.poke_pointer() {
            // The pointer left while the panel was on its way over.
            self.inbox.push_back(Msg::PanelHover(false));
        }

        // A menu or a question that is going away hands the keyboard to the window it
        // lay over. Left to Windows, it could go to whatever program was in front before
        // ours, and then everything of ours would close as if the user had left.
        if [&self.menu, &self.confirm].into_iter().any(Surface::leaves_with_the_keyboard) {
            let ours = [&self.menu, &self.confirm, &self.settings, &self.flyout];
            if let Some(heir) = ours.into_iter().find(|surface| surface.is_visible()) {
                heir.take_keyboard();
            }
        }

        match (panel_edit, menu_edit, flyout_edit) {
            (Some(slot), _, _) => self.edit.show(&self.panel, &slot),
            (None, Some(slot), _) => self.edit.show(&self.menu, &slot),
            (None, None, Some(slot)) => self.edit.show(&self.flyout, &slot),
            // The keyboard goes back to the window the field lay over: or, when that was
            // a menu which has closed with it, to the window the menu belonged to.
            (None, None, None) => {
                let ours = [&self.menu, &self.settings, &self.flyout];
                self.edit.hide(ours.into_iter().find(|surface| surface.is_visible()));
            }
        }

        // Icons the scenes wanted and did not have are fetched in the background. The
        // newest request is served first, so they are handed over last to first: what
        // stands first on screen is then first to arrive.
        for request in self.gfx.take_icon_requests().into_iter().rev() {
            self.worker.send(Job::Icon(request));
        }
    }

    /// Starts the version an update has just put in place, and leaves.
    fn restart(&mut self) {
        let started = std::env::current_exe().and_then(|exe| {
            let mut next = std::process::Command::new(exe);
            next.arg(AFTER_UPDATE);
            if let Some(dir) = &self.paths.given {
                next.arg("--data-dir").arg(dir);
            }
            next.spawn()
        });
        match started {
            Ok(_) => self.quit(Leave::WhenWorkIsDone),
            // The update is on disk all the same; it takes over at the next start.
            Err(error) => log::error(&format!("the new version could not be started: {error}")),
        }
    }

    /// Writes the settings, lets the worker finish, and ends the loop. The panel is
    /// gone at once either way; a process that may wait stays until Windows is done
    /// with what was dropped on a folder, so that a copy is not cut short.
    fn quit(&mut self, leave: Leave) {
        self.worker.send(Job::Save(self.state.config().to_toml()));
        self.worker.finish();
        self.appbar.release();
        match leave {
            Leave::AtOnce => loftbar_platform::quit_at_once(),
            Leave::WhenWorkIsDone => {
                if loftbar_platform::shell_at_work() {
                    log::note("leaving once Windows is done with what was dropped on a folder");
                }
                loftbar_platform::quit();
            }
        }
    }
}

/// The window the text field reports under is not a surface or a sensor; nothing routes to it.
const _: () = assert!(EDIT_WINDOW.0 > FIRST_SENSOR + MAX_SENSORS as u8 && TIP.0 < FIRST_SENSOR);

#[cfg(test)]
mod tests {
    use loftbar_core::icons::Icon;

    use super::*;
    use crate::files::testing::TempDir;

    fn ru() -> &'static Strings {
        Lang::Ru.strings()
    }

    #[test]
    fn timer_codes_round_trip_and_stay_clear_of_the_shell_timers() {
        for id in TIMERS {
            assert_eq!(timer_id(timer_code(id)), Some(id));
            assert!(![SAVE_TIMER, SYSTEM_TIMER, SENSOR_TIMER, SCREEN_TIMER, DROP_TIMER, RESTART_TIMER].contains(&timer_code(id)));
        }
        assert_eq!(timer_id(SAVE_TIMER), None);
    }

    fn paths(tmp: &TempDir) -> Paths {
        Paths::resolve(Some(tmp.path().to_path_buf())).expect("absolute")
    }

    #[test]
    fn saved_settings_are_read_back() {
        let tmp = TempDir::new("config-load");
        let mut saved = Config::default();
        saved.behavior.stretch = true;
        saved.folders = vec![FolderConfig {
            path: "C:\\Games".into(),
            title: "Игры".into(),
            icon: Some(Icon::Pad),
            pinned: true,
            id: None,
            picture: None,
            query: None,
        }];
        tmp.file("config.toml", &saved.to_toml());
        assert_eq!(load_config(&paths(&tmp), ru()), saved);
    }

    #[test]
    fn settings_written_by_the_first_version_are_still_read() {
        let tmp = TempDir::new("config-old");
        let old = "[look]\ntheme = \"light\"\nbar_height = 56\n\n[behavior]\nauto_hide = false\n\n[[folders]]\npath = 'C:\\Games'\ntitle = \"Игры\"\nicon = \"pad\"\n";
        tmp.file("config.toml", old);
        let config = load_config(&paths(&tmp), ru());
        assert_eq!((config.look.bar_height.get(), config.behavior.auto_hide, config.folders.len()), (56, false, 1));
        assert_eq!(config.look.theme, Default::default(), "the theme that is gone follows Windows");
        assert!(config.behavior.thumbnails && config.behavior.drag_reorder, "what the old file did not know gets its default");
    }

    #[test]
    fn a_first_run_starts_with_default_settings_and_folders_named_in_the_users_language() {
        let tmp = TempDir::new("config-first");
        let config = load_config(&paths(&tmp), ru());
        assert_eq!((config.look, config.behavior), (Default::default(), Default::default()));
        assert!(config.folders.iter().all(|f| f.pinned && f.path.is_absolute()));
        let titles = [ru().music, ru().downloads, ru().documents, ru().pictures, ru().videos];
        assert!(config.folders.iter().all(|f| titles.contains(&f.title.as_str())), "{:?}", config.folders);
    }

    #[test]
    fn in_every_language_the_starter_folders_get_icons_that_fit_them() {
        for lang in Lang::ALL {
            let t = lang.strings();
            let suggested = [t.music, t.downloads, t.documents, t.pictures, t.videos].map(Icon::for_folder_name);
            assert_eq!(suggested, [Icon::Note, Icon::Down, Icon::Doc, Icon::Img, Icon::Film], "{lang:?}");
        }
    }

    #[test]
    fn a_broken_settings_file_is_set_aside_not_lost() {
        let tmp = TempDir::new("config-bad");
        tmp.file("config.toml", "look = [this is not valid");
        let config = load_config(&paths(&tmp), ru());
        assert_eq!(config.look, Default::default());
        let kept = fs::read_to_string(tmp.path().join("config.toml.bad")).expect("kept");
        assert_eq!(kept, "look = [this is not valid");
    }

    #[test]
    fn an_oversized_settings_file_is_not_read() {
        let tmp = TempDir::new("config-huge");
        tmp.file("config.toml", &"#".repeat(Config::MAX_BYTES + 1));
        assert_eq!(load_config(&paths(&tmp), ru()).behavior, Default::default());
    }

    #[test]
    fn the_pointer_summons_the_panel_only_from_its_own_edge_of_a_monitor() {
        // A second monitor to the right of a 2560-pixel-wide first one.
        let second = (2560, 0, 4480, 1080);
        assert!(at_edge(second, Position::Top, (3000, 0)));
        assert!(!at_edge(second, Position::Top, (3000, 1)), "one pixel below the edge");
        assert!(!at_edge(second, Position::Top, (100, 0)), "the top edge of another monitor");
        assert!(at_edge(second, Position::Left, (2560, 500)));
        assert!(at_edge(second, Position::Right, (4479, 500)));
        assert!(!at_edge(second, Position::Right, (4480, 500)), "past the monitor");
    }

    #[test]
    fn update_failures_are_told_in_the_users_words() {
        assert_eq!(update_error_text(&UpdateError::Untrusted, ru()), ru().err_signature);
        assert_eq!(update_error_text(&UpdateError::NoWriteAccess, ru()), ru().err_no_write_access);
        assert_eq!(update_error_text(&UpdateError::Network("ERROR_WINHTTP_TIMEOUT".into()), ru()), ru().err_network);
    }
}
