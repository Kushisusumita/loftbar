//! The whole state of the application, and the messages and effects that move it.

use std::path::{Path, PathBuf};

use crate::color::Hsv;
use crate::config::{Behavior, Config, Hotkey, IconChoice, Look, Position, SCHEMA};
use crate::geom::{Point, Rect, Size};
use crate::i18n::{Lang, Language, Strings, fill};
use crate::icons::Icon;
use crate::model::{DirId, Entry, Folder, Group, TabId, folders_from_config, folders_to_config, is_picture_name};
use crate::target::{SettingsTab, Target};
use crate::theme::{Palette, SystemLook, palette};

/// How many folders inside panel folders may carry an icon of their own.
pub const MAX_ICON_CHOICES: usize = 512;

#[derive(Clone, Debug, PartialEq)]
pub struct AppState {
    pub language: Language,
    /// The language Windows speaks; used when `language` says to follow it.
    pub system_lang: Lang,
    pub look: Look,
    pub behavior: Behavior,
    pub sys: SystemLook,
    pub toggles: SystemToggles,
    /// The monitor the panel is on, in DIPs.
    pub screen: Size,
    /// Height the Windows taskbar keeps at the bottom of that monitor; zero when it hides.
    pub taskbar: f32,
    /// Every folder the user has added, in panel order. Unpinned ones are kept, hidden.
    pub folders: Vec<Folder>,
    /// Icons the user chose for folders inside panel folders.
    pub icon_choices: Vec<IconChoice>,
    pub open: Option<OpenFolder>,
    /// An item picked up with "Move…", waiting for a destination.
    pub moving: Option<MoveOp>,
    pub menu: Option<Menu>,
    pub tab_rename: Option<TabRename>,
    pub toast: Option<Toast>,
    pub settings: Option<SettingsTab>,
    pub settings_scroll: f32,
    pub strip_scroll: f32,
    /// A question waiting for yes or no.
    pub confirm: Option<Confirm>,
    /// A folder being dragged to a new place.
    pub drag: Option<Drag>,
    /// The user's own pictures, by the names they are kept under, and the folder they
    /// are kept in.
    pub pictures: Vec<String>,
    pub pictures_dir: PathBuf,
    /// What a picture is being chosen for, while the file dialog is open.
    pub(crate) picture_for: Option<IconFor>,
    /// Where other monitors touch the panel's own.
    pub shared_edges: SharedEdges,
    /// Files are being held over one of the program's windows.
    pub dropping: Option<DropOver>,
    /// What the program itself is carrying out of a folder window, until it is let go.
    pub carried: Vec<PathBuf>,
    /// What was cut out of a folder window and waits on the clipboard to be pasted
    /// somewhere: shown paler until it is, or until the clipboard holds something else.
    pub cut: Vec<PathBuf>,
    /// The file being looked at without being opened.
    pub preview: Option<Preview>,
    /// What a tooltip is saying.
    pub tip: Option<Tip>,
    /// What a folder is dragged along is scrolling under it, step by step.
    pub(crate) drag_scrolling: bool,
    /// The folders Windows itself keeps for the user: the profile, the desktop, the
    /// libraries. They can leave the list, and are never deleted from the disk.
    pub system_folders: Vec<PathBuf>,
    /// The families installed in Windows, by name, and those fetched from Google Fonts.
    pub fonts: Vec<String>,
    pub fonts_fetched: Vec<String>,
    /// A font is being fetched.
    pub font_busy: bool,
    /// The font the settings name was asked for once already in this run.
    pub(crate) font_asked: bool,
    /// A second look at folders found gone is on its way.
    pub(crate) recheck_due: bool,
    /// How many folders the toast on screen says were found gone and forgotten.
    pub(crate) forgotten: usize,
    /// The folder to take off the list once its directory has been recycled.
    pub(crate) forget_when_recycled: Option<TabId>,
    /// A look at the disk is due: something on it changed a moment ago.
    pub(crate) refresh_due: bool,
    /// The folder the pointer rests on, if its name is worth saying once it has rested.
    pub(crate) tip_for: Option<Tip>,
    pub update: UpdateState,
    pub presence: Presence,
    pub(crate) next_tab: u32,
    pub(crate) generation: u32,
    pub(crate) last_settings_tab: SettingsTab,
    /// The folder that was open last: the one the keys that call the panel bring back.
    pub(crate) last_tab: Option<TabId>,
    /// A new version is in place; restart as soon as nothing is open.
    pub(crate) restart_when_idle: bool,
    /// The user pressed the update button: no need to wait for a quiet moment.
    pub(crate) update_by_hand: bool,
}

/// Windows settings the panel can flip but does not own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemToggles {
    pub taskbar_auto_hide: bool,
    pub autostart: bool,
}

/// Why the panel is on screen. With auto-hide on, it shows while any of these holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    /// Something on the panel just changed: linger instead of vanishing under the hand.
    pub hold: bool,
    pub hovered: bool,
    /// The pointer came to the edge and stayed, or is still on the revealed panel.
    pub revealed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenFolder {
    pub tab: TabId,
    /// Path below the panel folder's directory; empty at its top level.
    pub rel: Vec<String>,
    pub listing: Listing,
    /// How many entries the directory really has; the listing may hold fewer.
    pub total: usize,
    pub scroll: f32,
    pub rename: Option<Rename>,
    pub ask: Option<Ask>,
    /// Playing their exit before they go to the Recycle Bin.
    pub dying: Vec<String>,
    /// Just created, renamed or moved in: highlighted once.
    pub flash: Option<String>,
    /// What is being looked for in this directory and below it.
    pub search: Option<Search>,
    /// How many entries to make room for while the directory is still being read.
    pub expected: usize,
    /// The entry the keyboard is on, counted along what is on show.
    pub cursor: Option<usize>,
    /// Put the keyboard on this entry as soon as it shows up in the listing.
    pub(crate) pending_cursor: Option<String>,
    /// Start renaming this entry as soon as it shows up in the listing.
    pub(crate) pending_rename: Option<String>,
    /// The entries picked out to be dealt with together, by name, in the order picked.
    pub selected: Vec<String>,
    /// Where a run of picked entries began: Shift picks from there to the entry clicked.
    pub(crate) anchor: Option<usize>,
    /// The groups the entries of the directory stand in, when they are gathered into
    /// groups: worked out whenever the entries or their order change.
    pub groups: Vec<Group>,
    /// How far the reading of picture sizes has got, for the wall of pictures.
    pub(crate) sizing: Sizing,
    /// In the view in columns: the directories above the one the window is in, from
    /// the top down, one for every part of `rel`. Empty in every other view.
    pub panes: Vec<Pane>,
    /// The column of a directory above that the pointer is over: the wheel turns that
    /// one. `None` over the column of the directory the window is in.
    pub(crate) over_pane: Option<usize>,
    pub generation: u32,
}

/// A look at an entry of the folder window without opening it.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    /// The entry, by its name among those on show, and where it lies on the disk.
    pub name: String,
    pub path: PathBuf,
    pub shows: Shows,
}

/// What a look at a file shows of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Shows {
    /// A picture of what is in it, as large as there is room for.
    Picture,
    /// What it begins with, line by line; nothing yet while that is being read.
    Text(Option<Vec<String>>),
    /// Nothing of what is in it: its icon, and what is known of it.
    Card,
}

/// A directory above the one a folder window is in, shown as a column of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub listing: Listing,
    pub scroll: f32,
}

/// How far the reading of the sizes of pictures has got in what a folder window shows.
/// The sizes are read away from the interface, a batch at a time, from the top down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sizing {
    /// A batch has been asked for and not answered yet.
    pub asked: bool,
    /// What `upto` was counted in: what a search found or the directory itself, and
    /// how many entries of it. Anything else on show is counted afresh.
    pub of: (bool, usize),
    /// Every entry before this one has its size, or has none to read.
    pub upto: usize,
}

/// A search of the open directory and everything below it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    pub query: String,
    /// The field is open for typing.
    pub typing: bool,
    /// What was found for `query`; `None` while the search is still running.
    pub found: Option<Vec<Entry>>,
    /// How many entries were on show when the search last started: the window keeps
    /// room for that many until the answer is in.
    pub keep: usize,
    /// The groups what was found stands in.
    pub groups: Vec<Group>,
    /// The words have changed and what they find is not in yet. What was found for the
    /// words before stays on show meanwhile, paler: nothing blinks while one types.
    pub pending: bool,
}

impl OpenFolder {
    /// A search with something to look for is on.
    pub fn searched(&self) -> bool {
        self.search.as_ref().is_some_and(|search| !search.query.trim().is_empty())
    }

    /// The entries on show, to be changed in place.
    pub(crate) fn shown_mut(&mut self) -> &mut [Entry] {
        match &mut self.search {
            Some(search) if !search.query.trim().is_empty() => search.found.as_deref_mut().unwrap_or_default(),
            _ => match &mut self.listing {
                Listing::Ready(entries) => entries,
                _ => &mut [],
            },
        }
    }

    /// What is on show was found for other words than those in the field now, and the
    /// answer to these is on its way.
    pub fn awaits_an_answer(&self) -> bool {
        self.searched() && self.search.as_ref().is_some_and(|search| search.pending && search.found.is_some())
    }

    /// The groups the entries on show stand in; none when they are not grouped.
    pub fn shown_groups(&self) -> &[Group] {
        match &self.search {
            Some(search) if !search.query.trim().is_empty() => &search.groups,
            _ => &self.groups,
        }
    }

    /// The entries on show: what a search found, or what the directory holds.
    pub fn shown(&self) -> &[Entry] {
        match &self.search {
            Some(search) if !search.query.trim().is_empty() => search.found.as_deref().unwrap_or_default(),
            _ => self.listing.entries(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Listing {
    Loading,
    Ready(Vec<Entry>),
    Failed(Failure),
}

impl Listing {
    pub fn entries(&self) -> &[Entry] {
        match self {
            Listing::Ready(entries) => entries,
            Listing::Loading | Listing::Failed(_) => &[],
        }
    }
}

/// Why something on disk did not work. Worded for the user where it is shown, in the
/// language in use at that moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NotFound,
    Denied,
    Exists,
    /// The request itself was not acceptable: a bad name, a folder into itself.
    Refused,
    /// The Recycle Bin would not take the item, so it was left where it is.
    NotRecycled,
    /// The file offered as a picture is not one, or is too large to keep.
    NotAPicture,
    /// What was given as a font is neither a Google Fonts link nor the name of a family.
    NotAFont,
    /// The font could not be fetched: no network, no such family, or not a font at all.
    FontNotFetched,
    Other(String),
}

impl Failure {
    pub fn text(&self, t: &Strings) -> String {
        match self {
            Failure::NotFound => t.err_not_found.to_owned(),
            Failure::Denied => t.err_denied.to_owned(),
            Failure::Exists => t.err_exists.to_owned(),
            Failure::Refused => t.err_refused.to_owned(),
            Failure::NotRecycled => t.err_not_recycled.to_owned(),
            Failure::NotAPicture => t.err_picture.to_owned(),
            Failure::NotAFont => t.err_not_a_font.to_owned(),
            Failure::FontNotFetched => t.err_font.to_owned(),
            Failure::Other(detail) => fill(t.err_failed, &[detail]),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rename {
    pub name: String,
    pub value: String,
    pub error: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// What is to be deleted: one entry, or several picked together.
    pub names: Vec<String>,
    pub dont_ask: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MoveOp {
    /// Directory the items are in now.
    pub dir: PathBuf,
    /// What is being moved: one entry, or several picked together.
    pub names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabRename {
    pub tab: TabId,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub kind: MenuKind,
    pub anchor: Anchor,
    pub scroll: f32,
    /// The item the keyboard is on.
    pub cursor: Option<usize>,
}

/// What a colour is being picked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorFor {
    Icons,
    Tint,
    Accent,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuKind {
    Tab(TabId),
    /// A folder in the list in settings, whether or not it is on the panel.
    Folder(TabId),
    Panel,
    AllFolders,
    AddFolder,
    Crumbs,
    Item(String),
    /// What can be done in the directory the folder window is in: opened on its ground.
    Window,
    /// What the entries of the folder window are ordered by.
    Sort,
    Languages,
    /// The keys that call the panel, to choose among.
    Hotkeys,
    /// What can be done with the settings as a whole, and with the program.
    SettingsActions,
    /// A grid of icons to choose from.
    Icons(IconFor),
    /// How the folder window shows its entries.
    View,
    /// The families installed in Windows.
    Fonts,
    /// The families fetched from Google Fonts.
    GoogleFonts,
    /// A field for a Google Fonts link, or the name of a family there; `typing` is what
    /// it holds.
    FontLink {
        typing: String,
    },
    /// A colour picker: a square and a line of hues to point at, and a field to type a
    /// colour into. `hsv` is where its marks stand; `typing` is what the field holds
    /// while it is being edited.
    Colors {
        what: ColorFor,
        hsv: Hsv,
        typing: Option<String>,
    },
}

/// What an icon is being chosen for.
#[derive(Clone, Debug, PartialEq)]
pub enum IconFor {
    Tab(TabId),
    /// A folder inside a panel folder.
    Path(PathBuf),
}

/// The edges of the panel's monitor that another monitor lies beyond. A panel there
/// would catch a pointer on its way across.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SharedEdges {
    pub top: bool,
    pub left: bool,
    pub right: bool,
}

impl SharedEdges {
    pub fn has(self, edge: Position) -> bool {
        match edge {
            Position::Top => self.top,
            Position::Left => self.left,
            Position::Right => self.right,
        }
    }

    /// Which edges of the monitor at `own` touch one of `others`: the rectangles meet
    /// along that edge and overlap along it. Rectangles are left, top, right, bottom.
    pub fn of(own: (i32, i32, i32, i32), others: &[(i32, i32, i32, i32)]) -> Self {
        let overlap = |a0: i32, a1: i32, b0: i32, b1: i32| a0.max(b0) < a1.min(b1);
        let beside = |o: &(i32, i32, i32, i32)| overlap(own.1, own.3, o.1, o.3);
        Self {
            top: others.iter().any(|o| o.3 == own.1 && overlap(own.0, own.2, o.0, o.2)),
            left: others.iter().any(|o| o.2 == own.0 && beside(o)),
            right: others.iter().any(|o| o.0 == own.2 && beside(o)),
        }
    }
}

/// Files held over a window of the program: from File Explorer, from the desktop, or
/// out of a folder window of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct DropOver {
    pub surface: Surface,
    /// The place under them that would take them in, if one would.
    pub on: Option<Target>,
}

/// What a tooltip says, and beside what.
#[derive(Clone, Debug, PartialEq)]
pub enum Tip {
    /// What letting go of the files held over the panel's own ground does, said beside it.
    Invite,
    /// The whole name of a folder, beside its tab on the panel.
    Name(TabId),
    /// What a button without words does, said below it. `by` is the button, on screen.
    Hint { text: &'static str, by: Rect },
    /// What there is to know about a thing in a folder window, said below it: its whole
    /// name or its whole path, which its place may be too narrow to show, and under
    /// that, if anything, what else is known of it.
    Note { first: String, second: String, by: Rect },
}

/// What a look at a folder's directory found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// It is there, with this many visible entries.
    Holds(usize),
    /// Its drive is there and it is not: deleted, or moved off the drive.
    Gone,
    /// Its drive is not connected, so nothing can be said about it.
    Unreachable,
}

/// A key that means something to the interface. Letters come in two ways: with Ctrl, as
/// the key that was pressed, whatever the keyboard layout; without, as the character
/// that was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Enter,
    Back,
    Delete,
    Tab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F2,
    F3,
    F5,
    /// The menu key, or Shift+F10.
    Menu,
    Char(char),
}

/// The keys held down with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Where a menu opens, in screen DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    At(Point),
    Under(Rect),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub text: String,
    pub undo: Option<Undo>,
    /// Something went wrong: it is said whether or not toasts are wanted.
    pub problem: bool,
    /// Which toast this is: each is a showing of its own.
    pub id: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Undo {
    /// Each is where a thing lies now, and the directory it goes back into.
    MoveBack {
        moves: Vec<(PathBuf, PathBuf)>,
    },
    Folders(Vec<Folder>),
    Settings(Box<(Look, Behavior)>),
    /// Everything an import replaced.
    Import(Box<Config>),
}

/// Something that is asked about before it is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Confirm {
    Reset,
    Quit,
    /// Delete a folder's directory from the disk, into the Recycle Bin.
    DeleteFolder(TabId),
    /// Delete one of the user's own pictures, by its place among them. Asked over the
    /// icon picker, which stays open under the question.
    DeletePicture(usize),
}

/// A folder on its way to a new place in the order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub id: TabId,
    /// Where it is being dragged: along the panel, or down the list in settings.
    pub place: Surface,
    /// Pointer position along the drag axis, in the surface's coordinates.
    pub at: f32,
    /// Distance from the start of the dragged thing to where it was grabbed.
    pub grab: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    /// Nobody has looked yet.
    #[default]
    Unknown,
    Checking,
    Current,
    Available(String),
    Downloading(String),
    Failed(String),
}

impl AppState {
    pub fn new(cfg: Config, screen: Size, system_lang: Lang) -> Self {
        let folders = folders_from_config(&cfg.folders);
        let mut icon_choices = cfg.icons;
        icon_choices.retain(|choice| choice.path.is_absolute());
        icon_choices.iter_mut().for_each(|choice| choice.picture = choice.picture.take().filter(|name| is_picture_name(name)));
        icon_choices.truncate(MAX_ICON_CHOICES);
        let mut state = Self {
            language: cfg.language,
            system_lang,
            look: cfg.look,
            behavior: cfg.behavior,
            sys: SystemLook::default(),
            toggles: SystemToggles::default(),
            screen,
            taskbar: 0.0,
            next_tab: folders.len() as u32,
            folders,
            icon_choices,
            open: None,
            moving: None,
            menu: None,
            tab_rename: None,
            toast: None,
            settings: None,
            settings_scroll: 0.0,
            strip_scroll: 0.0,
            confirm: None,
            drag: None,
            pictures: Vec::new(),
            pictures_dir: PathBuf::new(),
            picture_for: None,
            shared_edges: SharedEdges::default(),
            dropping: None,
            carried: Vec::new(),
            cut: Vec::new(),
            system_folders: Vec::new(),
            fonts: Vec::new(),
            fonts_fetched: Vec::new(),
            font_busy: false,
            font_asked: false,
            recheck_due: false,
            forgotten: 0,
            forget_when_recycled: None,
            drag_scrolling: false,
            refresh_due: false,
            preview: None,
            tip: None,
            tip_for: None,
            update: UpdateState::default(),
            presence: Presence::default(),
            generation: 0,
            last_settings_tab: SettingsTab::default(),
            last_tab: None,
            restart_when_idle: false,
            update_by_hand: false,
        };
        state.rename_starter_folders();
        state
    }

    /// The settings as they should be written to disk.
    pub fn config(&self) -> Config {
        Config {
            schema: SCHEMA,
            language: self.language,
            look: self.look.clone(),
            behavior: self.behavior.clone(),
            folders: folders_to_config(&self.folders),
            icons: self.icon_choices.clone(),
        }
    }

    pub fn lang(&self) -> Lang {
        self.language.resolve(self.system_lang)
    }

    /// The interface strings in the language in use.
    pub fn t(&self) -> &'static Strings {
        self.lang().strings()
    }

    pub fn palette(&self) -> Palette {
        palette(&self.look, &self.sys)
    }

    pub fn folder(&self, id: TabId) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub(crate) fn folder_mut(&mut self, id: TabId) -> Option<&mut Folder> {
        self.folders.iter_mut().find(|f| f.id == id)
    }

    /// Whether an icon or a picture was chosen for `what`, so that there is one to give
    /// back.
    pub fn has_own_icon(&self, what: &IconFor) -> bool {
        match what {
            IconFor::Tab(id) => self.folder(*id).is_some_and(|folder| folder.own_icon || folder.picture.is_some()),
            IconFor::Path(path) => self.icon_choices.iter().any(|choice| same_path(&choice.path, path)),
        }
    }

    /// Whether deleting `path` would take away a folder Windows keeps for the user: one
    /// of them, or a directory one of them lies in.
    pub fn holds_system_folder(&self, path: &Path) -> bool {
        self.system_folders.iter().any(|kept| is_within(kept, path))
    }

    /// Calls the starter folders by their names in the language in use, unless the user
    /// has named them otherwise. Says whether any name changed.
    pub fn rename_starter_folders(&mut self) -> bool {
        let t = self.t();
        let mut changed = false;
        for folder in &mut self.folders {
            if let Some(name) = crate::i18n::starter_name(&folder.title, t).filter(|name| *name != folder.title) {
                folder.title = name.to_owned();
                if !folder.own_icon {
                    folder.icon = Icon::for_folder_name(name);
                }
                changed = true;
            }
        }
        changed
    }

    /// Edges the panel may not take: those shared with another monitor, while the user
    /// wants that minded.
    pub fn closed_edges(&self) -> SharedEdges {
        if self.behavior.mind_monitors { self.shared_edges } else { SharedEdges::default() }
    }

    /// Folders the user keeps on the panel, in order, whether or not their directories
    /// are there.
    pub fn pinned(&self) -> impl Iterator<Item = &Folder> {
        self.folders.iter().filter(|f| f.pinned)
    }

    /// Folders the panel shows now: those kept on it whose directories are there.
    pub fn on_panel(&self) -> impl Iterator<Item = &Folder> {
        self.folders.iter().filter(|f| f.pinned && !f.missing)
    }

    /// The directory the open folder window is showing.
    pub fn open_dir(&self) -> Option<PathBuf> {
        let open = self.open.as_ref()?;
        self.dir_at(open.rel.len())
    }

    /// The directory `level` parts down from the panel folder the open window belongs
    /// to: the folder's own at 0, the one the window is in at the full depth.
    pub fn dir_at(&self, level: usize) -> Option<PathBuf> {
        let open = self.open.as_ref()?;
        let mut dir = self.folder(open.tab)?.path.clone();
        dir.extend(open.rel.get(..level)?);
        Some(dir)
    }

    /// The icon of an entry of `dir`: the user's choice for a folder, if there is one,
    /// otherwise the one its kind gives it.
    pub fn icon_of(&self, dir: &Path, entry: &Entry, folder_icon: Icon) -> Icon {
        let chosen = || {
            let path = dir.join(&entry.name);
            self.icon_choices.iter().find(|c| same_path(&c.path, &path)).map(|c| c.icon)
        };
        entry.is_dir().then(chosen).flatten().unwrap_or_else(|| entry.icon(folder_icon))
    }

    /// What is known of an entry beside its name, in a line: where a search found it,
    /// its kind, its size, when it was last changed. Whatever is not known is left out.
    pub fn known_of(&self, entry: &Entry) -> String {
        let lang = self.lang();
        let kind = if entry.type_name.is_empty() && !entry.is_dir() {
            crate::names::split_ext(entry.leaf()).1.trim_start_matches('.').to_uppercase()
        } else {
            entry.type_name.to_string()
        };
        let size = if entry.is_dir() { String::new() } else { lang.size(entry.size) };
        let changed = if entry.modified == 0 { String::new() } else { lang.date(entry.modified as i64 + i64::from(entry.zone)) };
        let known = [entry.below().to_owned(), kind, size, changed];
        known.iter().filter(|part| !part.is_empty()).map(String::as_str).collect::<Vec<_>>().join(" · ")
    }

    /// Where the picture kept under `name` lies.
    pub fn picture_path(&self, name: &str) -> PathBuf {
        self.pictures_dir.join(name)
    }

    /// The picture the user gave a folder inside a panel folder, if any.
    pub fn picture_of(&self, dir: &Path, entry: &Entry) -> Option<PathBuf> {
        let path = dir.join(&entry.name);
        let chosen = self.icon_choices.iter().find(|c| same_path(&c.path, &path))?;
        entry.is_dir().then(|| chosen.picture.as_deref().map(|name| self.picture_path(name))).flatten()
    }

    /// Something is open that the user is in the middle of.
    pub fn busy(&self) -> bool {
        self.open.is_some()
            || self.menu.is_some()
            || self.tab_rename.is_some()
            || self.settings.is_some()
            || self.confirm.is_some()
            || self.drag.is_some()
    }

    /// While the user is working with the panel it stays put: anything open, or a
    /// recent action on it.
    /// The place of `surface` that files are held over now, if it would take them in.
    pub fn dropping_on(&self, surface: Surface) -> Option<&Target> {
        self.dropping.as_ref().filter(|over| over.surface == surface)?.on.as_ref()
    }

    /// What a tooltip says now. Files held over the panel's own ground are invited onto
    /// it, whatever the pointer rested on before.
    pub fn said(&self) -> Option<Tip> {
        if self.dropping_on(Surface::Panel) == Some(&Target::Panel) { Some(Tip::Invite) } else { self.tip.clone() }
    }

    /// Whether the entry called `name` in `dir` was cut and waits to be pasted elsewhere.
    pub fn is_cut(&self, dir: &Path, name: &str) -> bool {
        !self.cut.is_empty() && self.cut.contains(&dir.join(name))
    }

    /// Whether files can be let go on the program's windows and carried out of them
    /// now. Not while a question waits for its answer: what it asks about must not
    /// change under it.
    pub fn takes_drops(&self) -> bool {
        self.confirm.is_none()
    }

    /// Whether `dir` could take in what the program is carrying out: not what is carried
    /// itself, nothing inside it, and not the place all of it already lies in. What comes
    /// from elsewhere is for Windows to judge.
    pub fn takes(&self, dir: &Path) -> bool {
        let home = |path: &PathBuf| path.parent().is_some_and(|parent| is_within(parent, dir) && is_within(dir, parent));
        !self.carried.iter().any(|path| is_within(dir, path)) && !(!self.carried.is_empty() && self.carried.iter().all(home))
    }

    pub fn panel_pinned(&self) -> bool {
        self.busy() || self.presence.hold
    }

    pub fn panel_shown(&self) -> bool {
        !self.behavior.auto_hide || self.panel_pinned() || self.presence.revealed
    }
}

/// `inner` is `outer` or lies below it. Windows paths compare without regard to case.
pub fn is_within(inner: &Path, outer: &Path) -> bool {
    let lower = |p: &Path| p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect::<Vec<_>>();
    lower(inner).starts_with(&lower(outer))
}

/// The two paths name the same place.
pub fn same_path(a: &Path, b: &Path) -> bool {
    is_within(a, b) && is_within(b, a)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    Click,
    Context,
    Enter,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pointer {
    pub kind: PointerKind,
    pub target: Target,
    /// Pointer position on screen.
    pub at: Point,
    /// The hit area on screen.
    pub rect: Rect,
    /// The keys held down with the button.
    pub mods: Mods,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    Panel,
    Flyout,
    Menu,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimerId {
    Hold,
    Reveal,
    Toast,
    Die,
    /// Time to look for a new version again.
    UpdateCheck,
    /// The pointer has rested on a folder long enough for its tooltip.
    Tip,
    /// Typing in the search field has paused: time to search.
    Search,
    /// The disk has been quiet for a moment since it last changed: time to look at it.
    Refresh,
    /// A folder is held near an end of what it is dragged along: time to scroll on.
    DragScroll,
    /// Folders found gone a moment ago are looked at once more before they are forgotten.
    Recheck,
    /// Files have been held over a folder of the panel long enough for it to open.
    Spring,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditMsg {
    Changed(String),
    Commit,
    Cancel,
    /// The field lost focus: keep a valid name, drop an invalid one.
    Blur,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Started,
    /// The user went looking for the application: started it again, or for the first time.
    Summon,
    Pointer(Pointer),
    Wheel {
        surface: Surface,
        delta: f32,
    },
    /// A draggable hit is held; `fraction` is the pointer's position along it, 0..1.
    /// The pointer is held on something that follows it. `fraction` is how far along
    /// its longer side the pointer is; `spot` is where in it, across and down, each
    /// from 0 to 1.
    Drag {
        target: Target,
        fraction: f32,
        spot: Point,
    },
    /// The pointer took hold of something that can be moved; `at` is in the surface's
    /// coordinates, `rect` is the thing's hit area there.
    Grab {
        surface: Surface,
        target: Target,
        at: Point,
        rect: Rect,
    },
    /// It is being carried; `at` as for `Grab`.
    Carry {
        at: Point,
    },
    /// It was let go.
    Release,
    Timer(TimerId),
    Edit(EditMsg),
    /// Escape: back out of the innermost thing.
    Dismiss,
    /// Another application took the foreground.
    Deactivated,
    /// The families of fonts there are: those installed in Windows, and those that
    /// were fetched and are kept beside the settings.
    Fonts {
        system: Vec<String>,
        fetched: Vec<String>,
    },
    /// Where the folders are that Windows itself keeps for the user.
    SystemFolders(Vec<PathBuf>),
    /// A font asked for from Google Fonts has arrived under this name, or has not.
    FontFetched(Result<String, Failure>),
    PanelHover(bool),
    /// The pointer left a window other than the panel.
    PointerLeft,
    Listed {
        dir: PathBuf,
        result: Result<Vec<Entry>, Failure>,
        total: usize,
    },
    /// The wheel was turned over a window with Ctrl held: what the window shows is to
    /// come `closer`, or to be set further off.
    Zoom {
        surface: Surface,
        closer: bool,
    },
    /// The width and height of pictures below `dir` were read: every one that was asked
    /// about is answered, by its name there.
    Sized {
        dir: PathBuf,
        sizes: Vec<(String, (u32, u32))>,
    },
    /// What a look at a folder's directory found, and what the directory is known by
    /// on its drive. `again` marks the second look at one found gone.
    Counted {
        tab: TabId,
        found: Found,
        id: Option<DirId>,
        again: bool,
    },
    /// The shell says something on disk changed. A hint to look, and nothing more.
    DiskChanged,
    /// The directory that was at `from` is at `to` now: the disk says so.
    DirMoved {
        from: PathBuf,
        to: PathBuf,
    },
    Fs(Result<FsOutcome, Failure>),
    /// What a search for `query` below `dir` found.
    Found {
        dir: PathBuf,
        query: String,
        entries: Vec<Entry>,
    },
    /// Said outright, in the user's language, by the shell.
    Notice(String),
    FolderPicked(Option<PathBuf>),
    /// Directories dropped onto the panel from elsewhere.
    FoldersDropped(Vec<PathBuf>),
    /// The pictures of the user's own that were found on disk.
    Pictures(Vec<String>),
    /// A picture file the user chose has been taken in, under this name; or refused.
    /// No name when the user chose nothing after all.
    PictureKept(Result<Option<String>, Failure>),
    /// A key was pressed while one of our windows had the keyboard.
    Key {
        surface: Surface,
        key: Key,
        mods: Mods,
    },
    /// Files that are being dragged came over a window, or over another place of it.
    /// `on` is the place under them that takes files in, if one does.
    DropOver {
        surface: Surface,
        on: Option<Target>,
    },
    /// The files left the window, or were let go on it.
    DropLeft {
        surface: Surface,
    },
    /// What the program itself was carrying out was let go somewhere, or brought back.
    DragEnded,
    /// The beginning of the text file at `path` was read for a look at it: its first
    /// lines, or nothing when it turned out not to be text.
    TextRead {
        path: PathBuf,
        lines: Option<Vec<String>>,
    },
    /// The keys that call the panel were pressed, in whatever program.
    Hotkey,
    /// Windows would not give the program the keys it asked for: another has them.
    HotkeyRefused,
    /// Another program put something on the clipboard, or emptied it.
    ClipboardChanged,
    /// What was to be pasted has been; `false` when the clipboard held no files.
    Pasted(bool),
    SystemLook(SystemLook),
    Toggles(SystemToggles),
    Screen {
        size: Size,
        taskbar: f32,
    },
    /// Which edges of the panel's monitor other monitors lie beyond.
    Neighbours(SharedEdges),
    /// A settings file was read for import; `None` if it could not be understood.
    Imported(Option<Config>),
    Exported(bool),
    /// The newest version on offer, if it is newer than this one.
    UpdateFound(Option<String>),
    UpdateFailed(String),
    /// The new version is in place of the old one on disk.
    UpdateInstalled,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FsRequest {
    Rename {
        dir: PathBuf,
        from: String,
        to: String,
    },
    /// Each of `moves` is a thing and the directory it goes into. `undo` marks a move
    /// that reverses an earlier one, so it is not announced again.
    Move {
        moves: Vec<(PathBuf, PathBuf)>,
        undo: bool,
    },
    /// Move to the Windows Recycle Bin, from where they can be put back.
    Recycle {
        paths: Vec<PathBuf>,
    },
    MakeDir {
        dir: PathBuf,
        name: String,
    },
    /// A new directory with this name in the Loftbar home folder, to be put on the panel.
    CreatePanelFolder {
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum FsOutcome {
    Renamed {
        name: String,
    },
    /// What was moved: from where, and where each ended up.
    Moved {
        moved: Vec<(PathBuf, PathBuf)>,
        undo: bool,
    },
    Recycled {
        names: Vec<String>,
    },
    MadeDir {
        name: String,
    },
    PanelFolderCreated {
        path: PathBuf,
    },
}

/// Work for the outside world. The reducer decides; the shell carries out.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    ListDir(PathBuf),
    /// A search is about to be typed in `dir`: get the names below it ready.
    PrepareSearch(PathBuf),
    /// Read the width and height of these pictures below `dir` from the heads of their
    /// files: each named as it lies there, with the attributes Windows keeps for it.
    ReadSizes {
        dir: PathBuf,
        wanted: Vec<(String, u32)>,
    },
    /// Carry these files and folders out under the pointer, the way File Explorer does:
    /// whatever they are let go over decides what becomes of them.
    DragOut(Vec<PathBuf>),
    /// Count what is in the directory. If it is not there and `id` is known, look for
    /// where on its drive the directory went.
    /// Fetch a family from Google Fonts: a link to it there, or its name.
    FetchFont(String),
    CountDir {
        tab: TabId,
        dir: PathBuf,
        id: Option<DirId>,
        /// A second look at a directory that was found gone a moment ago.
        again: bool,
    },
    /// Open a file the way a double-click in Explorer would.
    Open(PathBuf),
    /// Show a file or folder in File Explorer, selected in the folder it lies in.
    Reveal(PathBuf),
    /// Read the beginning of this file as text, for a look at it.
    ReadText(PathBuf),
    /// Put these words on the clipboard.
    CopyText(String),
    /// Put these files and folders on the clipboard, as File Explorer does: to be
    /// copied where they are pasted, or with `cut` to be moved there.
    CopyFiles {
        paths: Vec<PathBuf>,
        cut: bool,
    },
    /// Paste the files the clipboard holds into this directory.
    Paste(PathBuf),
    /// Ask for a picture file to add to the user's own.
    PickPicture,
    /// Delete the picture of the user's own that is kept under this name.
    DeletePicture(String),
    /// Open the window in which Windows tells all it knows about a file or folder.
    Properties(PathBuf),
    /// Look below `dir` for entries whose names contain `query`. A search still running
    /// is given up for this one.
    Search {
        dir: PathBuf,
        query: String,
    },
    /// Nobody waits for the running search any more.
    StopSearch,
    Fs(FsRequest),
    SaveConfig,
    Timer(TimerId, u32),
    CancelTimer(TimerId),
    PickFolder,
    SetTaskbarAutoHide(bool),
    SetAutostart(bool),
    /// Ask Windows for the keys that call the panel, in place of those held before;
    /// with none named, give up those held.
    SetHotkey(Hotkey),
    /// Ask where to save the settings, and save them there.
    ExportConfig,
    /// Ask for a settings file and read it.
    ImportConfig,
    /// Look for a new version. A check nobody asked for may be skipped if one ran recently.
    CheckUpdate {
        manual: bool,
    },
    /// Download the version found, verify it and put it in place.
    InstallUpdate,
    /// Start the new version and leave.
    Restart,
    OpenWebsite,
    Quit,
}
