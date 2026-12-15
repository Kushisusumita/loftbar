//! User settings as they are stored on disk. `Config::from_toml` is the only way text
//! from outside becomes a `Config`; everything past it may trust the values.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::color::{Rgba, parse_color};
use crate::i18n::Language;
use crate::icons::Icon;
use crate::model::{clean_title, title_from_path};

/// The shape of the settings file this version writes. A file from an older shape is
/// brought up to date when it is read.
pub const SCHEMA: u32 = 3;

/// Files from before the number was written down.
fn first_schema() -> u32 {
    1
}

/// An integer setting that cannot leave `LO..=HI`: out-of-range input is pulled to the
/// nearest bound when the value is made, so no reader ever has to check it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "i64", into = "i64")]
pub struct Ranged<const LO: u8, const HI: u8>(u8);

impl<const LO: u8, const HI: u8> Ranged<LO, HI> {
    pub const MIN: u8 = LO;
    pub const MAX: u8 = HI;

    pub fn new(value: i64) -> Self {
        let bounded = value.clamp(i64::from(LO), i64::from(HI));
        Self(u8::try_from(bounded).unwrap_or(LO))
    }

    pub const fn get(self) -> u8 {
        self.0
    }

    pub fn as_f32(self) -> f32 {
        f32::from(self.0)
    }

    /// Where the value sits in its range, 0..1. This is the slider thumb position.
    pub fn fraction(self) -> f32 {
        f32::from(self.0 - LO) / f32::from(HI - LO)
    }

    /// The value `fraction` of the way along the range, snapped to a multiple of `step`
    /// counted from the lower bound. This is a slider drag.
    pub fn at_fraction(fraction: f32, step: u8) -> Self {
        let step = f32::from(step.max(1));
        let offset = fraction.clamp(0.0, 1.0) * f32::from(HI - LO);
        Self::new(i64::from(LO) + ((offset / step).round() * step) as i64)
    }
}

impl<const LO: u8, const HI: u8> From<i64> for Ranged<LO, HI> {
    fn from(value: i64) -> Self {
        Self::new(value)
    }
}

impl<const LO: u8, const HI: u8> From<Ranged<LO, HI>> for i64 {
    fn from(value: Ranged<LO, HI>) -> Self {
        i64::from(value.0)
    }
}

pub type Gap = Ranged<4, 32>;
pub type BarOpacity = Ranged<0, 100>;
pub type WinOpacity = Ranged<30, 100>;
pub type Blur = Ranged<0, 60>;
pub type Radius = Ranged<0, 24>;
pub type BarHeight = Ranged<40, 72>;
/// Hundredths of a second: up to two seconds.
pub type RevealDelay = Ranged<0, 200>;
/// Characters of a folder's name shown on the panel before it is cut short.
pub type NameLimit = Ranged<6, 60>;
/// How many columns the wall of pictures has: the fewer, the larger its tiles.
pub type MosaicColumns = Ranged<2, 8>;
/// In the view in icons: the side of the room a tile keeps for the picture of what is
/// in a file. Everything else in the tile grows with it.
pub type IconSize = Ranged<40, 160>;
/// How far apart the sizes of icons are that the wheel and the slider go between.
pub const ICON_STEP: u8 = 12;
/// The size of what earlier versions offered as a view of its own, the large icons.
const LARGE_ICONS: i64 = 100;
/// How large the interface is written, in per cent of its usual size. The rows and
/// tiles keep their height, so the range is what they have room for.
pub type FontSize = Ranged<80, 130>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Follows Windows: its accent colour, its dark or light mode, its transparency
    /// switch. Whatever recolours the taskbar recolours the panel.
    // The light HUD theme of earlier versions is gone; settings that name it follow Windows.
    #[default]
    #[serde(alias = "light")]
    System,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    #[default]
    Top,
    Left,
    Right,
}

impl Position {
    pub const ALL: [Position; 3] = [Position::Top, Position::Left, Position::Right];

    /// Side panels stack their folders in a column.
    pub fn is_vertical(self) -> bool {
        self != Position::Top
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    /// Flush against the screen edge.
    #[default]
    Bar,
    /// Floating, inset from the edges by `gap`.
    Island,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tint {
    #[default]
    Indigo,
    Graphite,
    Plum,
    Ocean,
    Pine,
}

impl Tint {
    pub const ALL: [Tint; 5] = [Tint::Indigo, Tint::Graphite, Tint::Plum, Tint::Ocean, Tint::Pine];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Blue,
    Pink,
    Mint,
    Amber,
    Lilac,
    White,
}

impl Accent {
    pub const ALL: [Accent; 6] = [Accent::Blue, Accent::Pink, Accent::Mint, Accent::Amber, Accent::Lilac, Accent::White];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// How a folder window shows its entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    /// Tiles: an icon, or a picture of what is in the file, with the name under it.
    /// How large they are is the user's to say. Settings written before that was so
    /// call the largest of the two sizes there were a view of its own, `large`.
    #[default]
    #[serde(alias = "large")]
    Icons,
    /// Names with small icons, running down a column and on into the next, as File
    /// Explorer's list does: the most names in the least room.
    List,
    /// One entry to a line, with when it was changed, its kind and its size.
    Details,
    /// Columns side by side, as in the Finder of a Mac: each folder on the way down
    /// has a column of its own, with what is in it in the column to its right.
    Columns,
    /// Pictures laid as a wall: columns of one width, every picture as tall as its own
    /// proportions make it, each put where the wall is lowest.
    Mosaic,
}

impl ViewMode {
    pub const ALL: [ViewMode; 5] = [ViewMode::Icons, ViewMode::List, ViewMode::Details, ViewMode::Columns, ViewMode::Mosaic];

    /// One entry to a line: a list, a table, the columns.
    pub fn in_lines(self) -> bool {
        matches!(self, ViewMode::List | ViewMode::Details | ViewMode::Columns)
    }
}

/// How close the lines of a list, of a table and of the columns stand to one another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Compact,
    #[default]
    Standard,
    Comfortable,
}

impl Density {
    pub const ALL: [Density; 3] = [Density::Compact, Density::Standard, Density::Comfortable];

    /// How tall a line stands.
    pub fn line(self) -> f32 {
        match self {
            Density::Compact => 20.0,
            Density::Standard => 28.0,
            Density::Comfortable => 36.0,
        }
    }

    /// The side of the icon a line begins with.
    pub fn icon(self) -> f32 {
        match self {
            Density::Compact => 16.0,
            Density::Standard => 20.0,
            Density::Comfortable => 24.0,
        }
    }
}

/// What the entries of a folder window are ordered by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortBy {
    #[default]
    Name,
    Modified,
    /// What Windows calls the kind of file: "Text Document", "JPG File".
    Type,
    Size,
    Created,
    /// The letters after the last dot. Settings written before there was `type` call it `kind`.
    #[serde(alias = "kind")]
    Extension,
    /// Read-only, hidden, archive and the rest, as letters.
    Attributes,
    /// The width and height of a picture.
    Dimensions,
}

impl SortBy {
    /// In the order File Explorer offers them.
    pub const ALL: [SortBy; 8] = [
        SortBy::Name,
        SortBy::Modified,
        SortBy::Type,
        SortBy::Size,
        SortBy::Created,
        SortBy::Extension,
        SortBy::Attributes,
        SortBy::Dimensions,
    ];

    /// Whether the order needs something only read when asked for: the head of every
    /// picture, for its width and height. A listing in hand cannot be put in such an
    /// order; the directory is read again.
    pub fn reads_files(self) -> bool {
        self == SortBy::Dimensions
    }
}

/// The keys that call the panel from any program: a few that other programs seldom
/// take, to choose among.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hotkey {
    #[default]
    Off,
    CtrlAltSpace,
    CtrlShiftSpace,
    AltBackquote,
    WinAltSpace,
}

impl Hotkey {
    pub const ALL: [Hotkey; 5] = [Hotkey::Off, Hotkey::CtrlAltSpace, Hotkey::CtrlShiftSpace, Hotkey::AltBackquote, Hotkey::WinAltSpace];

    /// The keys as they are written on a keyboard; nothing for none.
    pub fn keys(self) -> Option<&'static str> {
        match self {
            Hotkey::Off => None,
            Hotkey::CtrlAltSpace => Some("Ctrl + Alt + Space"),
            Hotkey::CtrlShiftSpace => Some("Ctrl + Shift + Space"),
            Hotkey::AltBackquote => Some("Alt + `"),
            Hotkey::WinAltSpace => Some("Win + Alt + Space"),
        }
    }
}

/// Where folders stand among the files of a folder window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderOrder {
    /// Before the files while the order runs up, and after them when it runs down: the
    /// whole order turns round, as it does in File Explorer.
    Before,
    /// Before the files whichever way the order runs.
    #[default]
    First,
    /// Among the files, each where the order puts it.
    Mixed,
}

impl FolderOrder {
    pub const ALL: [FolderOrder; 3] = [FolderOrder::Before, FolderOrder::First, FolderOrder::Mixed];
}

/// What the entries of a folder window are gathered into groups by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupBy {
    #[default]
    None,
    /// By whatever they are ordered by.
    Sort,
    Name,
    Modified,
    Type,
    Size,
    Created,
    Extension,
    Attributes,
    Dimensions,
}

impl GroupBy {
    /// What the entries are gathered by when they are ordered by `sort`.
    pub fn key(self, sort: SortBy) -> Option<SortBy> {
        match self {
            GroupBy::None => None,
            GroupBy::Sort => Some(sort),
            GroupBy::Name => Some(SortBy::Name),
            GroupBy::Modified => Some(SortBy::Modified),
            GroupBy::Type => Some(SortBy::Type),
            GroupBy::Size => Some(SortBy::Size),
            GroupBy::Created => Some(SortBy::Created),
            GroupBy::Extension => Some(SortBy::Extension),
            GroupBy::Attributes => Some(SortBy::Attributes),
            GroupBy::Dimensions => Some(SortBy::Dimensions),
        }
    }

    /// The grouping that goes by `by` outright.
    pub fn by(by: SortBy) -> Self {
        match by {
            SortBy::Name => GroupBy::Name,
            SortBy::Modified => GroupBy::Modified,
            SortBy::Type => GroupBy::Type,
            SortBy::Size => GroupBy::Size,
            SortBy::Created => GroupBy::Created,
            SortBy::Extension => GroupBy::Extension,
            SortBy::Attributes => GroupBy::Attributes,
            SortBy::Dimensions => GroupBy::Dimensions,
        }
    }
}

/// The order a folder window shows its entries in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Order {
    pub by: SortBy,
    /// Largest, newest or last in the alphabet first.
    pub descending: bool,
    pub folders: FolderOrder,
    /// What the entries are gathered into groups by, if by anything.
    pub group: Option<SortBy>,
    /// Folders are a group of their own, ahead of every other.
    pub folders_apart: bool,
}

impl Order {
    /// By `by`, up or down, with folders first and no groups: the order of the settings
    /// as they start out.
    pub fn by(by: SortBy, descending: bool) -> Self {
        Self { by, descending, ..Self::default() }
    }

    /// Whether the entries stand in groups.
    pub fn grouped(self) -> bool {
        self.group.is_some() || self.folders_apart
    }

    /// Whether the order needs something only read when asked for: see
    /// [`SortBy::reads_files`].
    pub fn reads_files(self) -> bool {
        self.by.reads_files() || self.group.is_some_and(SortBy::reads_files)
    }
}

/// Whether `name` can be the name of a family of fonts: a line of ordinary length with
/// nothing in it but what can be read.
pub fn is_font_name(name: &str) -> bool {
    (1..=64).contains(&name.chars().count()) && name.trim() == name && !name.chars().any(char::is_control)
}

/// A colour of the user's own, written in the settings as `"#9DB8FF"`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Hex(pub Rgba);

impl TryFrom<String> for Hex {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        // What is behind the glass is the user's screen: a tint or an accent is opaque.
        parse_color(&text).map(|color| Hex(color.alpha(1.0))).ok_or_else(|| format!("not a colour: {text}"))
    }
}

impl From<Hex> for String {
    fn from(color: Hex) -> Self {
        color.0.to_hex()
    }
}

/// The colour of the icons: chosen to be readable on the panel, or the user's own.
/// On disk it is `"auto"` or a colour such as `"#9DB8FF"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum IconColor {
    #[default]
    Auto,
    Custom(Rgba),
}

impl TryFrom<String> for IconColor {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.trim().eq_ignore_ascii_case("auto") {
            return Ok(IconColor::Auto);
        }
        parse_color(&text).map(IconColor::Custom).ok_or_else(|| format!("not a colour: {text}"))
    }
}

impl From<IconColor> for String {
    fn from(color: IconColor) -> Self {
        match color {
            IconColor::Auto => "auto".to_owned(),
            IconColor::Custom(c) => c.to_hex(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub position: Position,
    pub shape: Shape,
    pub gap: Gap,
    pub tint: Tint,
    /// A tint of the user's own; it takes the place of `tint`.
    pub tint_own: Option<Hex>,
    pub accent: Accent,
    /// An accent of the user's own; it takes the place of `accent`.
    pub accent_own: Option<Hex>,
    pub icon_color: IconColor,
    /// The family of those installed in Windows that the interface is written in; none
    /// is the one Windows writes its own in.
    pub font: Option<String>,
    /// The family from Google Fonts chosen last. It can be fetched again where it is
    /// missing.
    pub google_font: Option<String>,
    /// The interface is written in `google_font`, not in `font`.
    pub google_fonts: bool,
    /// How large text is written, in per cent of the usual size.
    pub font_size: FontSize,
    /// Settings written by 0.1.0 and 0.1.1 kept a fetched family in `font` and said so
    /// here. Read, turned into the two fields above, and never written.
    #[serde(skip_serializing)]
    pub font_fetched: bool,
    pub bar_opacity: BarOpacity,
    pub win_opacity: WinOpacity,
    pub blur: Blur,
    pub radius: Radius,
    pub bar_height: BarHeight,
}

impl Look {
    /// The family the interface is written in: the one from Google Fonts while that is
    /// switched on, else the one chosen among Windows' own, else none, which is the
    /// standard one.
    /// What every size of text is multiplied by.
    pub fn text_scale(&self) -> f32 {
        self.font_size.as_f32() / 100.0
    }

    /// Whether the interface is written as it was before anything about the font was
    /// chosen: the standard family at the usual size.
    pub fn has_usual_font(&self) -> bool {
        self.family().is_none() && self.font_size.get() == 100
    }

    pub fn family(&self) -> Option<&str> {
        let google = self.google_font.as_deref().filter(|_| self.google_fonts);
        google.or(self.font.as_deref())
    }
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            position: Position::default(),
            shape: Shape::default(),
            gap: Gap::new(12),
            tint: Tint::default(),
            tint_own: None,
            accent: Accent::default(),
            accent_own: None,
            icon_color: IconColor::default(),
            font: None,
            google_font: None,
            google_fonts: false,
            font_size: FontSize::new(100),
            font_fetched: false,
            // The System theme starts as frosted as the taskbar it follows.
            bar_opacity: BarOpacity::new(82),
            win_opacity: WinOpacity::new(84),
            blur: Blur::new(48),
            radius: Radius::new(12),
            bar_height: BarHeight::new(48),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Behavior {
    /// Folders share the whole panel instead of taking their natural width.
    pub stretch: bool,
    pub names: bool,
    pub wheel: bool,
    pub arrows: bool,
    pub list: bool,
    pub align: Align,
    pub auto_hide: bool,
    pub hover_open: bool,
    pub motion: bool,
    pub gear: bool,
    /// The panel says beside a folder how many items it holds, where there is room.
    pub counts: bool,
    /// How folder windows show their entries.
    pub view: ViewMode,
    /// How large the tiles of the view in icons are.
    pub icon_size: IconSize,
    /// How close the lines of the views in lines stand.
    pub density: Density,
    /// The folder window has a button that changes how it shows its entries.
    pub view_button: bool,
    /// The folder window has a button that starts a search.
    pub search_button: bool,
    /// The folder window has a button that chooses the order of what it shows.
    pub sort_button: bool,
    /// The folder window has a button that makes a new folder.
    pub new_folder_button: bool,
    /// Say what was done in a toast, with a way to undo it. Problems are said anyway.
    pub toasts: bool,
    /// The keys that call the panel and open the search, from any program.
    pub hotkey: Hotkey,
    /// The panel keeps off an edge of its monitor that another monitor lies beyond.
    pub mind_monitors: bool,
    /// The screen edge summons the panel only while the desktop is in front, not while
    /// a program is being worked in.
    pub desktop_only: bool,
    pub confirm_delete: bool,
    /// Folders on the panel can be reordered by dragging them.
    pub drag_reorder: bool,
    /// Look for a new version once a day.
    pub check_updates: bool,
    /// Install a new version without asking.
    pub auto_update: bool,
    /// How long the pointer must rest at the screen edge before the panel comes out.
    /// Long enough that throwing the pointer at a window's close button, or reaching
    /// for a browser tab, does not summon it.
    pub reveal_delay: RevealDelay,
    /// Say a folder's name in a tooltip when the panel does not show it in full.
    pub tooltips: bool,
    /// Cut names longer than `name_limit` short on the panel.
    pub shorten: bool,
    pub name_limit: NameLimit,
    /// Pictures and videos show a small picture of themselves instead of an icon.
    pub thumbnails: bool,
    /// How many columns the wall of pictures is laid in. Ctrl with the wheel changes it.
    pub mosaic_columns: MosaicColumns,
    /// Entries that Windows marks as hidden are shown too, paler than the others.
    pub show_hidden: bool,
    /// The names of files are shown with what comes after their last dot.
    pub extensions: bool,
    pub sort: SortBy,
    /// Largest, newest or last in the alphabet first.
    pub sort_desc: bool,
    /// Where folders stand among files.
    pub sort_folders: FolderOrder,
    /// What the entries are gathered into groups by.
    pub group: GroupBy,
    /// Folders are a group of their own.
    pub group_folders: bool,
}

impl Behavior {
    /// The order folder windows show their entries in. The view in columns has no
    /// groups: a column is a plain run of names.
    pub fn order(&self) -> Order {
        let grouped = self.view != ViewMode::Columns;
        Order {
            by: self.sort,
            descending: self.sort_desc,
            folders: self.sort_folders,
            group: self.group.key(self.sort).filter(|_| grouped),
            folders_apart: self.group_folders && grouped,
        }
    }

    /// The wait at the screen edge, in milliseconds.
    pub fn reveal_ms(&self) -> u32 {
        u32::from(self.reveal_delay.get()) * 10
    }
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            stretch: false,
            names: true,
            wheel: true,
            arrows: true,
            list: true,
            align: Align::default(),
            auto_hide: true,
            hover_open: false,
            motion: true,
            gear: true,
            counts: true,
            view: ViewMode::default(),
            icon_size: IconSize::new(i64::from(IconSize::MIN)),
            density: Density::default(),
            view_button: true,
            search_button: true,
            sort_button: true,
            new_folder_button: true,
            toasts: true,
            hotkey: Hotkey::default(),
            mind_monitors: true,
            desktop_only: false,
            confirm_delete: true,
            drag_reorder: true,
            check_updates: true,
            auto_update: false,
            reveal_delay: RevealDelay::new(56),
            tooltips: true,
            shorten: true,
            name_limit: NameLimit::new(24),
            thumbnails: true,
            mosaic_columns: MosaicColumns::new(5),
            show_hidden: false,
            extensions: true,
            sort: SortBy::default(),
            sort_desc: false,
            sort_folders: FolderOrder::default(),
            group: GroupBy::default(),
            group_folders: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FolderConfig {
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Icon>,
    #[serde(default = "pinned_by_default")]
    pub pinned: bool,
    /// The identity of the directory on its drive, by which it is found again after a
    /// rename or a move. Written by the program; anything it cannot read is ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// A picture of the user's own to wear instead of an icon: the name it is kept
    /// under in the `icons` folder beside this file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// Words the folder is searched for whenever it is opened: a search kept on the
    /// panel. The same directory can be on the panel once plainly and once for every
    /// search kept of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
}

fn pinned_by_default() -> bool {
    true
}

/// An icon the user chose for a folder inside a panel folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IconChoice {
    pub path: PathBuf,
    pub icon: Icon,
    /// A picture of the user's own, worn instead of the icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    #[serde(default = "first_schema")]
    pub schema: u32,
    pub language: Language,
    pub look: Look,
    pub behavior: Behavior,
    pub folders: Vec<FolderConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<IconChoice>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            language: Language::default(),
            look: Look::default(),
            behavior: Behavior::default(),
            folders: Vec::new(),
            icons: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// Larger than any real settings file; refused before parsing.
    TooLarge,
    Syntax(String),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::TooLarge => write!(f, "the settings file is larger than {} KiB", Config::MAX_BYTES / 1024),
            ConfigError::Syntax(detail) => write!(f, "the settings file is not valid: {detail}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub const MAX_BYTES: usize = 256 * 1024;

    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        if text.len() > Self::MAX_BYTES {
            return Err(ConfigError::TooLarge);
        }
        let mut config: Config = toml::from_str(text).map_err(|e| ConfigError::Syntax(e.message().to_owned()))?;
        // A family is a short name, whatever the file says.
        let look = &mut config.look;
        look.font = look.font.take().filter(|name| is_font_name(name));
        look.google_font = look.google_font.take().filter(|name| is_font_name(name));
        if std::mem::take(&mut look.font_fetched) && look.google_font.is_none() {
            look.google_font = look.font.take();
            look.google_fonts = true;
        }
        look.google_fonts &= look.google_font.is_some();
        if config.schema < 2 {
            config.forget_icons_nobody_chose();
        }
        // Large icons were a view of their own; they are the icons at a larger size now.
        if config.schema < 3 && chose_large_icons(text) {
            config.behavior.icon_size = IconSize::new(LARGE_ICONS);
        }
        config.schema = config.schema.max(SCHEMA);
        Ok(config)
    }

    /// The first shape of the file wrote down an icon for every folder, whether anyone
    /// had chosen it or not. An icon is now written only when it was chosen, and a folder
    /// without one wears what its name suggests; so the plain folder, and an icon the
    /// name would suggest anyway, are taken as never chosen.
    fn forget_icons_nobody_chose(&mut self) {
        for folder in &mut self.folders {
            let title = clean_title(&folder.title).unwrap_or_else(|| title_from_path(&folder.path));
            let suggested = Icon::for_folder_name(&title);
            folder.icon = folder.icon.filter(|icon| *icon != Icon::Dir && *icon != suggested);
        }
    }

    pub fn to_toml(&self) -> String {
        // Every field is a plain value, table or array of tables: serialising cannot fail.
        toml::to_string_pretty(self).unwrap_or_default()
    }
}

/// Whether settings written by an earlier version name the large icons as the view.
fn chose_large_icons(text: &str) -> bool {
    let view = |file: toml::Table| file.get("behavior")?.get("view")?.as_str().map(|view| view == "large");
    toml::from_str(text).ok().and_then(view).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_icons_of_an_earlier_version_are_icons_of_that_size() {
        let old = Config::from_toml("schema = 2\n[behavior]\nview = \"large\"").expect("settings of 0.1.7");
        assert_eq!((old.behavior.view, old.behavior.icon_size.get(), old.schema), (ViewMode::Icons, 100, SCHEMA));
        let small = Config::from_toml("schema = 2\n[behavior]\nview = \"icons\"").expect("settings of 0.1.7");
        assert_eq!((small.behavior.view, small.behavior.icon_size.get()), (ViewMode::Icons, 40));
        // What is written now says the size outright, and is read back as it was written.
        let mut cfg = Config::default();
        (cfg.behavior.icon_size, cfg.behavior.density) = (IconSize::new(76), Density::Compact);
        let back = Config::from_toml(&cfg.to_toml()).expect("read back");
        assert_eq!((back.behavior.icon_size.get(), back.behavior.density), (76, Density::Compact));
        assert!(!cfg.to_toml().contains("large"));
    }

    #[test]
    fn fonts_are_kept_by_name_and_a_name_that_cannot_be_one_is_dropped() {
        let mut cfg = Config::default();
        (cfg.look.font, cfg.look.google_font, cfg.look.google_fonts) = (Some("Tahoma".into()), Some("Open Sans".into()), true);
        let text = cfg.to_toml();
        assert!(!text.contains("font_fetched"), "the old flag is never written: {text}");
        let back = Config::from_toml(&text).expect("read back");
        assert_eq!(back.look.family(), Some("Open Sans"), "the one from Google Fonts while that is switched on");
        assert_eq!((back.look.font.as_deref(), back.look.google_fonts), (Some("Tahoma"), true));

        let long = format!("[look]\ngoogle_font = \"{}\"\ngoogle_fonts = true", "x".repeat(65));
        let read = Config::from_toml(&long).expect("still settings");
        assert_eq!((read.look.google_font.clone(), read.look.google_fonts, read.look.family()), (None, false, None));
        assert!(!is_font_name("") && !is_font_name(" Inter") && !is_font_name("In\nter") && is_font_name("Noto Sans JP"));
    }

    #[test]
    fn settings_of_an_earlier_version_keep_their_fetched_font() {
        let old = Config::from_toml("[look]\nfont = \"Inter\"\nfont_fetched = true").expect("settings of 0.1.1");
        assert_eq!((old.look.font.clone(), old.look.google_font.as_deref(), old.look.google_fonts), (None, Some("Inter"), true));
        assert!(!old.look.font_fetched);
        let plain = Config::from_toml("[look]\nfont = \"Tahoma\"").expect("settings of 0.1.1");
        assert_eq!((plain.look.family(), plain.look.google_fonts), (Some("Tahoma"), false));
    }

    #[test]
    fn the_order_by_extension_is_still_read_under_its_old_name() {
        let old = Config::from_toml("[behavior]\nsort = \"kind\"").expect("settings of an earlier version");
        assert_eq!(old.behavior.sort, SortBy::Extension);
        let mut cfg = Config::default();
        cfg.behavior.sort = SortBy::Dimensions;
        assert_eq!(Config::from_toml(&cfg.to_toml()).expect("read back").behavior.sort, SortBy::Dimensions);
    }

    #[test]
    fn colours_of_ones_own_are_kept_as_hex_and_a_wrong_one_is_refused() {
        let mut cfg = Config::default();
        cfg.look.tint_own = Some(Hex(Rgba::rgb(0x20, 0x10, 0x30)));
        let text = cfg.to_toml();
        assert!(text.contains("tint_own = \"#201030\"") && !text.contains("accent_own"), "{text}");
        assert_eq!(Config::from_toml(&text).expect("read back").look.tint_own, Some(Hex(Rgba::rgb(0x20, 0x10, 0x30))));
        assert!(Config::from_toml("[look]\naccent_own = \"sky\"").is_err());
        let glassy = Config::from_toml("[look]\naccent_own = \"#FF000080\"").expect("a colour");
        assert_eq!(glassy.look.accent_own, Some(Hex(Rgba::rgb(255, 0, 0))), "an accent is opaque");
    }

    #[test]
    fn an_empty_file_is_the_default_configuration() {
        assert_eq!(Config::from_toml(""), Ok(Config::default()));
    }

    #[test]
    fn a_new_panel_follows_windows_and_is_as_frosted_as_the_taskbar() {
        let cfg = Config::default();
        assert_eq!(cfg.look.theme, Theme::System);
        assert_eq!(cfg.language, Language::System);
        assert_eq!(cfg.look.icon_color, IconColor::Auto);
        assert_eq!(cfg.look.bar_height.get(), 48);
        assert_eq!((cfg.look.bar_opacity.get(), cfg.look.win_opacity.get(), cfg.look.blur.get()), (82, 84, 48));
        assert_eq!(cfg.look.radius.get(), 12);
        assert_eq!(cfg.look.gap.get(), 12);
        assert!(cfg.behavior.auto_hide && cfg.behavior.motion && cfg.behavior.confirm_delete);
        assert!(cfg.behavior.drag_reorder && cfg.behavior.check_updates);
        assert!(!cfg.behavior.stretch && !cfg.behavior.hover_open && !cfg.behavior.auto_update);
    }

    #[test]
    fn out_of_range_numbers_are_pulled_to_the_nearest_bound() {
        let cfg = Config::from_toml("[look]\nbar_height = 500\ngap = -3\nwin_opacity = 5\nblur = 61").expect("parses");
        assert_eq!(cfg.look.bar_height.get(), 72);
        assert_eq!(cfg.look.gap.get(), 4);
        assert_eq!(cfg.look.win_opacity.get(), 30);
        assert_eq!(cfg.look.blur.get(), 60);
    }

    #[test]
    fn unknown_enum_values_are_an_error_not_a_guess() {
        assert!(matches!(Config::from_toml("[look]\ntheme = \"neon\""), Err(ConfigError::Syntax(_))));
        assert!(matches!(Config::from_toml("language = \"tlh\""), Err(ConfigError::Syntax(_))));
        assert!(matches!(Config::from_toml("[look]\nicon_color = \"mauve-ish\""), Err(ConfigError::Syntax(_))));
    }

    #[test]
    fn settings_from_the_light_theme_days_follow_windows_now() {
        let cfg = Config::from_toml("[look]\ntheme = \"light\"").expect("still readable");
        assert_eq!(cfg.look.theme, Theme::System);
    }

    #[test]
    fn a_file_that_names_no_language_follows_windows() {
        let old = Config::from_toml("[look]\nbar_height = 56\n\n[[folders]]\npath = 'C:\\Games'").expect("readable");
        assert_eq!(old.language, Language::System, "also a file written before there were languages to choose from");
        assert_eq!(Config::from_toml("language = \"de\"").map(|c| c.language), Ok(Language::De));
    }

    #[test]
    fn the_wait_at_the_edge_is_kept_in_hundredths_of_a_second() {
        assert_eq!(Config::default().behavior.reveal_ms(), 560);
        let read = |text: &str| Config::from_toml(&format!("[behavior]\nreveal_delay = {text}")).map(|c| c.behavior.reveal_ms());
        assert_eq!(read("50"), Ok(500));
        assert_eq!(read("0"), Ok(0));
        assert_eq!(read("9000"), Ok(2000), "never longer than two seconds");
    }

    #[test]
    fn an_older_file_loses_the_icons_nobody_chose_and_keeps_the_ones_somebody_did() {
        let old = "[[folders]]\npath = 'C:\\Desk'\ntitle = \"Рабочий стол\"\nicon = \"dir\"\n\n\
                   [[folders]]\npath = 'C:\\Games'\ntitle = \"Игры\"\nicon = \"pad\"\n\n\
                   [[folders]]\npath = 'C:\\Work'\ntitle = \"Работа\"\nicon = \"star\"\n";
        let config = Config::from_toml(old).expect("readable");
        let icons: Vec<_> = config.folders.iter().map(|f| f.icon).collect();
        assert_eq!(icons, [None, None, Some(Icon::Star)], "the plain folder, the suggested icon, the chosen one");
        assert_eq!(config.schema, SCHEMA);

        // Once the file is of today's shape, an icon in it is a choice, whatever it is.
        let current = format!("schema = {SCHEMA}\n\n[[folders]]\npath = 'C:\\Desk'\ntitle = \"Рабочий стол\"\nicon = \"dir\"\n");
        assert_eq!(Config::from_toml(&current).expect("readable").folders[0].icon, Some(Icon::Dir));
    }

    #[test]
    fn an_oversized_file_is_refused_before_parsing() {
        let huge = "#".repeat(Config::MAX_BYTES + 1);
        assert_eq!(Config::from_toml(&huge), Err(ConfigError::TooLarge));
    }

    #[test]
    fn a_configuration_survives_a_round_trip_through_text() {
        let mut cfg = Config { language: Language::Ja, ..Config::default() };
        cfg.look.theme = Theme::Dark;
        cfg.look.position = Position::Right;
        cfg.look.accent = Accent::Mint;
        cfg.look.icon_color = IconColor::Custom(Rgba::rgb(0x9D, 0xB8, 0xFF));
        cfg.behavior.stretch = true;
        cfg.behavior.auto_update = true;
        cfg.folders = vec![
            FolderConfig {
                path: "C:\\Games".into(),
                title: "Игры".into(),
                icon: Some(Icon::Pad),
                pinned: true,
                id: None,
                picture: None,
                query: None,
            },
            FolderConfig { path: "D:\\Work".into(), title: String::new(), icon: None, pinned: false, id: None, picture: None, query: None },
        ];
        cfg.icons = vec![IconChoice { path: "C:\\Games\\Arcade".into(), icon: Icon::Star, picture: None }];
        assert_eq!(Config::from_toml(&cfg.to_toml()), Ok(cfg));
    }

    #[test]
    fn the_icon_colour_is_auto_or_a_colour() {
        let read = |text: &str| Config::from_toml(&format!("[look]\nicon_color = \"{text}\"")).map(|c| c.look.icon_color);
        assert_eq!(read("auto"), Ok(IconColor::Auto));
        assert_eq!(read("AUTO"), Ok(IconColor::Auto));
        assert_eq!(read("#ff8000"), Ok(IconColor::Custom(Rgba::rgb(255, 128, 0))));
        assert_eq!(read("rgb(1, 2, 3)"), Ok(IconColor::Custom(Rgba::rgb(1, 2, 3))));
        assert_eq!(String::from(IconColor::Custom(Rgba::rgb(255, 128, 0))), "#FF8000");
    }

    #[test]
    fn a_folder_is_pinned_unless_it_says_otherwise() {
        let cfg = Config::from_toml("[[folders]]\npath = 'C:\\Games'").expect("parses");
        assert!(cfg.folders[0].pinned);
    }

    #[test]
    fn a_slider_drag_snaps_to_its_step() {
        assert_eq!(BarHeight::at_fraction(0.0, 4).get(), 40);
        assert_eq!(BarHeight::at_fraction(1.0, 4).get(), 72);
        assert_eq!(BarHeight::at_fraction(0.26, 4).get(), 48);
        assert_eq!(BarHeight::at_fraction(7.0, 4).get(), 72);
        assert_eq!(WinOpacity::at_fraction(0.5, 2).get(), 66);
    }

    #[test]
    fn the_thumb_position_mirrors_the_value() {
        assert_eq!(BarHeight::new(40).fraction(), 0.0);
        assert_eq!(BarHeight::new(72).fraction(), 1.0);
        assert_eq!(BarHeight::new(56).fraction(), 0.5);
    }
}
