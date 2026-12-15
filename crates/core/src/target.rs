//! Everything a pointer can land on. A `Target` names a thing, not a place: the same
//! vocabulary identifies hit areas, the visuals that react to them, and the intent a
//! click carries into the reducer.

use crate::config::SortBy;
use crate::i18n::Strings;
use crate::model::TabId;
use crate::state::Surface;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// Decoration: painted, never interactive.
    Deco(u16),
    /// The mark under the folder that is open. It has one name whichever folder that
    /// is, so that it can travel from one to the next.
    OpenMark,
    /// The scroll bar of a surface: pressed or dragged, it scrolls what the surface shows.
    ScrollBar(Surface),

    // Panel
    Panel,
    Tab(TabId),
    StripPrev,
    StripNext,
    ListAll,
    Gear,
    AddFolder,

    // Folder window
    Flyout,
    Back,
    Crumb(usize),
    CrumbDots,
    /// Puts the path of the directory the window is in on the clipboard.
    CopyPath,
    NewFolder,
    /// Opens the field a search is typed into, or goes back to typing in it.
    SearchButton,
    SearchClear,
    /// Keeps the search on show on the panel, as a folder that opens already searched.
    SearchPin,
    SortButton,
    Item(String),
    ItemMore(String),
    /// A column of the view in columns that shows a directory above the one the window
    /// is in, counted from the top; and an entry in such a column.
    Pane(usize),
    PaneItem(usize, String),
    MoveCancel,
    MoveHere,
    AskCancel,
    AskConfirm,
    AskDontAsk,

    // Menu and the grids it can show
    Menu,
    MenuItem(usize),
    IconChoice(usize),
    /// One of the user's own pictures, in the icon picker.
    PictureChoice(usize),
    /// The cross on one of the user's own pictures: takes the picture away for good.
    PictureDelete(usize),
    /// Asks for a picture file to add to the user's own.
    PickPicture,
    /// Gives back the icon a folder had before one was chosen for it.
    IconReset,
    /// Opens the choice of how a folder window shows its entries.
    ViewButton,
    /// The title of a column of a folder window shown as a table: orders by it.
    Column(SortBy),
    /// The square of a colour picker: how strong the colour is across, how bright down.
    ColorSpot,
    /// The line of hues of a colour picker.
    ColorHue,
    /// The field a colour is typed into.
    ColorField,

    // A look at a file
    Preview,
    /// Puts the look at a file away.
    PreviewClose,

    // Toast
    Toast,
    /// Puts the toast away before its time.
    ToastClose,
    Undo,

    // Question
    Confirm,
    ConfirmYes,
    ConfirmNo,

    // Settings window
    Settings,
    SettingsClose,
    /// The button that opens what can be done with the settings as a whole.
    SettingsMore,
    SettingsTab(SettingsTab),
    Switch(SwitchKey),
    Seg(SegKey, u8),
    Swatch(SwatchKey, u8),
    Range(RangeKey),
    Button(ButtonKey),
    /// A row of the folder list: the handle it is dragged by.
    FolderRow(TabId),
    FolderIcon(TabId),
    FolderPin(TabId),
}

impl Target {
    /// The background of a window or a decoration: under the pointer, nothing happens.
    /// Everything else answers a click.
    pub fn is_backdrop(&self) -> bool {
        matches!(
            self,
            Target::Deco(_)
                | Target::OpenMark
                | Target::Panel
                | Target::Flyout
                | Target::Menu
                | Target::Toast
                | Target::Confirm
                | Target::Settings
                | Target::Preview
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    /// What is about the program as a whole: its language, starting with Windows.
    #[default]
    General,
    Look,
    Behavior,
    /// What a folder window shows of the files in it, and which buttons it has.
    Window,
    Folders,
    About,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 6] =
        [SettingsTab::General, SettingsTab::Look, SettingsTab::Behavior, SettingsTab::Window, SettingsTab::Folders, SettingsTab::About];

    pub fn title(self, t: &Strings) -> &'static str {
        match self {
            SettingsTab::Look => t.tab_look,
            SettingsTab::Behavior => t.tab_behavior,
            SettingsTab::Window => t.tab_window,
            SettingsTab::Folders => t.tab_folders,
            SettingsTab::General => t.section_general,
            SettingsTab::About => t.tab_about,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwitchKey {
    Names,
    Wheel,
    Arrows,
    List,
    AutoHide,
    DesktopOnly,
    TaskbarAutoHide,
    HoverOpen,
    Motion,
    Gear,
    MindMonitors,
    Counts,
    Toasts,
    GoogleFonts,
    ViewButton,
    SearchButton,
    SortButton,
    NewFolderButton,
    ConfirmDelete,
    DragReorder,
    Tooltips,
    Shorten,
    Thumbnails,
    Hidden,
    Extensions,
    Autostart,
    CheckUpdates,
    AutoUpdate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SegKey {
    Theme,
    Material,
    Position,
    Shape,
    IconColor,
    FolderSize,
    Align,
    /// How close the lines of a folder window stand.
    Density,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwatchKey {
    Tint,
    Accent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RangeKey {
    Gap,
    BarOpacity,
    WinOpacity,
    Blur,
    Radius,
    BarHeight,
    RevealDelay,
    NameLimit,
    FontSize,
    /// How large the tiles of the view in icons are.
    IconSize,
    /// How large the pictures of the wall are: the fewer its columns, the larger.
    PictureSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ButtonKey {
    Language,
    /// Opens the choice of the keys that call the panel.
    Hotkey,
    /// Opens the choice of the family the interface is written in.
    Font,
    /// Opens the field a Google Fonts link is put into.
    FetchFont,
    /// Gives back the standard font.
    FontReset,
    /// Opens the choice among the fonts fetched from Google Fonts.
    GoogleFont,
    NewPanelFolder,
    PickFolder,
    /// Check for updates, or install the one found.
    Update,
    Website,
}
