//! What each menu offers. Items are derived from the state every time they are needed,
//! so a menu can never show a choice the state no longer supports.

use crate::config::{FolderOrder, GroupBy, Hotkey, SortBy, ViewMode};
use crate::i18n::{Language, Strings};
use crate::icons::Icon;
use crate::model::TabId;
use crate::state::{AppState, ColorFor, IconFor, MenuKind};
use crate::target::SettingsTab;

#[derive(Clone, Debug, PartialEq)]
pub enum MenuAction {
    OpenTab(TabId),
    RenameTab(TabId),
    ShiftTab(TabId, i8),
    UnpinTab(TabId),
    ForgetTab(TabId),
    DeleteTab(TabId),
    PinTab(TabId),
    ChooseIcon(IconFor),
    ShowAddMenu,
    PickFolder,
    NewPanelFolder,
    OpenSettings(Option<SettingsTab>),
    ToggleStretch,
    ToggleNames,
    ToggleAutoHide,
    GoCrumb(usize),
    OpenItem(String),
    /// Look at the item without opening it.
    Preview(String),
    RenameItem(String),
    MoveItem(String),
    DeleteItem(String),
    /// Show the item in File Explorer, in the folder it lies in.
    RevealItem(String),
    Properties(String),
    /// Put the whole path of the item on the clipboard.
    CopyPath(String),
    /// Put the item on the clipboard, or everything picked with it: to be copied where
    /// it is pasted, or moved there.
    CopyItem(String),
    CutItem(String),
    /// Paste what the clipboard holds into the directory the window is in.
    Paste,
    /// Make a folder in the directory the window is in.
    NewFolder,
    /// Put the path of the directory the window is in on the clipboard.
    CopyPathHere,
    /// Open the directory the window is in, in File Explorer.
    ExploreHere,
    /// Open the panel folder itself in File Explorer.
    ExploreTab(TabId),
    SetLanguage(Language),
    /// The keys that call the panel from any program; none switches them off.
    SetHotkey(Hotkey),
    SortBy(SortBy),
    SortDescending(bool),
    /// Where folders stand among files.
    SortFolders(FolderOrder),
    /// What the entries are gathered into groups by.
    GroupBy(GroupBy),
    /// Folders are a group of their own, or are not.
    GroupFolders,
    SetView(ViewMode),
    /// The family at this place in the list of fonts; none is the one Windows uses.
    SetFont(Option<usize>),
    /// The family at this place among those fetched from Google Fonts.
    SetGoogleFont(usize),
    ExportSettings,
    ImportSettings,
    ResetSettings,
    Quit,
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub icon: Icon,
    pub action: MenuAction,
    pub danger: bool,
    /// A rule is drawn above this item.
    pub separated: bool,
    pub checked: bool,
    pub enabled: bool,
    /// Words written above this item: it begins a part of the menu that has a name.
    pub heading: Option<&'static str>,
    /// In a menu of several columns, the one this item stands in, counted from the left.
    pub column: u8,
}

fn item(label: &str, icon: Icon, action: MenuAction) -> MenuItem {
    MenuItem {
        label: label.to_owned(),
        icon,
        action,
        danger: false,
        separated: false,
        checked: false,
        enabled: true,
        heading: None,
        column: 0,
    }
}

impl MenuItem {
    fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    fn separated(mut self) -> Self {
        self.separated = true;
        self
    }

    fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }

    fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    fn headed(mut self, heading: &'static str) -> Self {
        self.heading = Some(heading);
        self
    }

    fn in_column(mut self, column: u8) -> Self {
        self.column = column;
        self
    }
}

pub fn menu_title(kind: &MenuKind, t: &Strings) -> Option<&'static str> {
    match kind {
        MenuKind::AllFolders => Some(t.all_folders),
        MenuKind::AddFolder => Some(t.add_to_panel),
        MenuKind::Languages => Some(t.language),
        MenuKind::Hotkeys => Some(t.hotkey),
        MenuKind::View => Some(t.view),
        MenuKind::Fonts => Some(t.font),
        MenuKind::GoogleFonts => Some(t.fonts_fetched),
        MenuKind::FontLink { .. } => Some(t.font_fetch),
        MenuKind::Icons(_) => Some(t.choose_icon),
        MenuKind::Colors { what: ColorFor::Icons, .. } => Some(t.icon_color),
        MenuKind::Colors { what: ColorFor::Tint, .. } => Some(t.tint),
        MenuKind::Colors { what: ColorFor::Accent, .. } => Some(t.accent),
        // The parts of what orders a folder are named one by one, inside the menu.
        MenuKind::Sort => None,
        MenuKind::Tab(_)
        | MenuKind::Folder(_)
        | MenuKind::Panel
        | MenuKind::Crumbs
        | MenuKind::Item(_)
        | MenuKind::Window
        | MenuKind::SettingsActions => None,
    }
}

/// Crumbs shown in the folder window header. Past three levels, everything but the last
/// two collapses into "…", whose menu lists what was hidden.
#[derive(Clone, Debug, PartialEq)]
pub enum Crumb {
    Dots,
    /// `depth` is how many path segments stay when this level is chosen.
    Level {
        title: String,
        depth: usize,
        current: bool,
    },
}

pub fn crumbs(folder_title: &str, rel: &[String]) -> (Vec<Crumb>, Vec<(String, usize)>) {
    let all: Vec<(String, usize)> =
        std::iter::once(folder_title.to_owned()).chain(rel.iter().cloned()).enumerate().map(|(depth, t)| (t, depth)).collect();
    let last = all.len() - 1;
    let level = |(title, depth): &(String, usize)| Crumb::Level { title: title.clone(), depth: *depth, current: *depth == last };
    if all.len() > 3 {
        let (hidden, shown) = all.split_at(all.len() - 2);
        let visible = std::iter::once(Crumb::Dots).chain(shown.iter().map(level)).collect();
        (visible, hidden.to_vec())
    } else {
        (all.iter().map(level).collect(), Vec::new())
    }
}

/// The rows of the open menu. The icon and colour pickers have a grid instead, and no rows.
pub fn menu_items(s: &AppState) -> Vec<MenuItem> {
    let Some(menu) = &s.menu else { return Vec::new() };
    match &menu.kind {
        MenuKind::Tab(id) => tab_menu(s, *id),
        MenuKind::Folder(id) => folder_menu(s, *id),
        MenuKind::Panel => panel_menu(s),
        MenuKind::AllFolders => all_folders_menu(s),
        MenuKind::AddFolder => add_menu(s),
        MenuKind::Crumbs => crumbs_menu(s),
        MenuKind::Item(name) => item_menu(s, name),
        MenuKind::Window => window_menu(s),
        MenuKind::Languages => languages_menu(s),
        MenuKind::Hotkeys => hotkeys_menu(s),
        MenuKind::Sort => sort_menu(s),
        MenuKind::View => view_menu(s),
        MenuKind::Fonts => fonts_menu(s),
        MenuKind::GoogleFonts => google_fonts_menu(s),
        MenuKind::FontLink { .. } => Vec::new(),
        MenuKind::SettingsActions => settings_menu(s),
        MenuKind::Icons(_) | MenuKind::Colors { .. } => Vec::new(),
    }
}

/// What can be done with a folder from the list in settings: the same things for one
/// that is on the panel and one that is not.
fn folder_menu(s: &AppState, id: TabId) -> Vec<MenuItem> {
    let t = s.t();
    let Some(folder) = s.folder(id) else { return Vec::new() };
    vec![
        item(t.open_in_explorer, Icon::FolderOpen, MenuAction::ExploreTab(id)).enabled(!folder.missing),
        item(t.icon_item, Icon::Star, MenuAction::ChooseIcon(IconFor::Tab(id))),
        item(t.forget_folder, Icon::Minus, MenuAction::ForgetTab(id)).separated(),
        // A search kept on the panel is taken off the list; it has no directory of its
        // own to delete, and the one it searches is not its to delete.
        item(t.delete_folder, Icon::Bin, MenuAction::DeleteTab(id))
            .enabled(!folder.missing && !s.holds_system_folder(&folder.path) && folder.query.is_none())
            .danger(),
    ]
}

fn tab_menu(s: &AppState, id: TabId) -> Vec<MenuItem> {
    let t = s.t();
    let pinned: Vec<TabId> = s.on_panel().map(|f| f.id).collect();
    let Some(at) = pinned.iter().position(|p| *p == id) else { return Vec::new() };
    let (back, forward) = if s.look.position.is_vertical() { (t.shift_up, t.shift_down) } else { (t.shift_left, t.shift_right) };
    vec![
        item(t.open, Icon::Dir, MenuAction::OpenTab(id)),
        item(t.rename, Icon::Pen, MenuAction::RenameTab(id)),
        item(t.icon_item, Icon::Star, MenuAction::ChooseIcon(IconFor::Tab(id))),
        item(t.open_in_explorer, Icon::FolderOpen, MenuAction::ExploreTab(id)),
        item(back, Icon::Left, MenuAction::ShiftTab(id, -1)).enabled(at > 0),
        item(forward, Icon::Right, MenuAction::ShiftTab(id, 1)).enabled(at + 1 < pinned.len()),
        item(t.unpin, Icon::Minus, MenuAction::UnpinTab(id)).danger(),
        item(t.add_folder, Icon::Plus, MenuAction::ShowAddMenu).separated(),
        item(t.panel_settings, Icon::Tune, MenuAction::OpenSettings(None)),
    ]
}

fn panel_menu(s: &AppState) -> Vec<MenuItem> {
    let t = s.t();
    vec![
        item(t.add_folder, Icon::Plus, MenuAction::ShowAddMenu),
        item(t.new_folder, Icon::NewDir, MenuAction::NewPanelFolder),
        item(t.stretch_item, Icon::Wide, MenuAction::ToggleStretch).separated().checked(s.behavior.stretch),
        item(t.show_names, Icon::Text, MenuAction::ToggleNames).checked(s.behavior.names),
        item(t.auto_hide_item, Icon::Hide, MenuAction::ToggleAutoHide).checked(s.behavior.auto_hide),
        item(t.manage_folders, Icon::Dir, MenuAction::OpenSettings(Some(SettingsTab::Folders))).separated(),
        item(t.panel_settings, Icon::Tune, MenuAction::OpenSettings(None)),
    ]
}

fn all_folders_menu(s: &AppState) -> Vec<MenuItem> {
    let open = s.open.as_ref().map(|o| o.tab);
    s.on_panel().map(|f| item(&f.title, f.icon, MenuAction::OpenTab(f.id)).checked(open == Some(f.id))).collect()
}

fn add_menu(s: &AppState) -> Vec<MenuItem> {
    let t = s.t();
    let mut items: Vec<MenuItem> =
        s.folders.iter().filter(|f| !f.pinned).map(|f| item(&f.title, f.icon, MenuAction::PinTab(f.id))).collect();
    if items.is_empty() {
        items.push(item(t.all_on_panel, Icon::Dir, MenuAction::Nothing).enabled(false));
    }
    items.push(item(t.choose_folder, Icon::Dir, MenuAction::PickFolder).separated());
    items.push(item(t.new_folder, Icon::NewDir, MenuAction::NewPanelFolder));
    items
}

fn crumbs_menu(s: &AppState) -> Vec<MenuItem> {
    let Some(open) = &s.open else { return Vec::new() };
    let Some(folder) = s.folder(open.tab) else { return Vec::new() };
    crumbs(&folder.title, &open.rel).1.into_iter().map(|(title, depth)| item(&title, Icon::Dir, MenuAction::GoCrumb(depth))).collect()
}

fn item_menu(s: &AppState, name: &str) -> Vec<MenuItem> {
    let t = s.t();
    let Some(open) = &s.open else { return Vec::new() };
    let Some(entry) = open.shown().iter().find(|e| e.name == name) else { return Vec::new() };
    let owned = || name.to_owned();
    if open.searched() {
        // What a search found can be opened and shown where it lies; to change it, go there.
        return vec![
            item(t.open, if entry.is_dir() { Icon::Dir } else { Icon::Play }, MenuAction::OpenItem(owned())),
            item(t.preview, Icon::Eye, MenuAction::Preview(owned())),
            item(t.copy, Icon::Files, MenuAction::CopyItem(owned())),
            item(t.show_in_explorer, Icon::FolderOpen, MenuAction::RevealItem(owned())),
            item(t.copy_path, Icon::Copy, MenuAction::CopyPath(owned())),
            item(t.properties, Icon::Info, MenuAction::Properties(owned())),
        ];
    }
    // Several entries picked together are copied, moved or deleted together; the rest
    // is for one.
    if open.selected.len() > 1 && open.selected.iter().any(|picked| picked == name) {
        return vec![
            item(t.copy, Icon::Files, MenuAction::CopyItem(owned())),
            item(t.cut, Icon::Scissors, MenuAction::CutItem(owned())),
            item(t.move_item, Icon::Move, MenuAction::MoveItem(owned())),
            item(t.delete, Icon::Bin, MenuAction::DeleteItem(owned())).separated().danger(),
        ];
    }
    let mut items = vec![
        item(t.open, if entry.is_dir() { Icon::Dir } else { Icon::Play }, MenuAction::OpenItem(owned())),
        item(t.preview, Icon::Eye, MenuAction::Preview(owned())),
        item(t.rename, Icon::Pen, MenuAction::RenameItem(owned())),
        item(t.copy, Icon::Files, MenuAction::CopyItem(owned())),
        item(t.cut, Icon::Scissors, MenuAction::CutItem(owned())),
        item(t.move_item, Icon::Move, MenuAction::MoveItem(owned())),
    ];
    // Files wear the icon of their kind; only a folder can be given one.
    if let (true, Some(dir)) = (entry.is_dir(), s.open_dir()) {
        items.push(item(t.icon_item, Icon::Star, MenuAction::ChooseIcon(IconFor::Path(dir.join(name)))));
    }
    items.push(item(t.show_in_explorer, Icon::FolderOpen, MenuAction::RevealItem(owned())));
    items.push(item(t.copy_path, Icon::Copy, MenuAction::CopyPath(owned())));
    items.push(item(t.properties, Icon::Info, MenuAction::Properties(owned())));
    items.push(item(t.delete, Icon::Bin, MenuAction::DeleteItem(owned())).danger().separated());
    items
}

/// What can be done in the directory a folder window is in, with no entry of it meant.
fn window_menu(s: &AppState) -> Vec<MenuItem> {
    let t = s.t();
    vec![
        item(t.paste, Icon::Clipboard, MenuAction::Paste),
        item(t.new_folder, Icon::NewDir, MenuAction::NewFolder),
        item(t.copy_path, Icon::Copy, MenuAction::CopyPathHere).separated(),
        item(t.open_in_explorer, Icon::FolderOpen, MenuAction::ExploreHere),
    ]
}

/// What is done to the settings as a whole, and to the program: kept out of the tabs,
/// which hold only settings.
fn settings_menu(s: &AppState) -> Vec<MenuItem> {
    let t = s.t();
    vec![
        item(t.export, Icon::Upload, MenuAction::ExportSettings),
        item(t.import, Icon::Down, MenuAction::ImportSettings),
        item(t.reset, Icon::Refresh, MenuAction::ResetSettings).separated(),
        item(t.quit, Icon::Exit, MenuAction::Quit).danger().separated(),
    ]
}

fn sort_menu(s: &AppState) -> Vec<MenuItem> {
    let t = s.t();
    let label = |by: SortBy| match by {
        SortBy::Name => t.sort_name,
        SortBy::Modified => t.sort_modified,
        SortBy::Created => t.sort_created,
        SortBy::Size => t.sort_size,
        SortBy::Type => t.sort_kind,
        SortBy::Extension => t.sort_ext,
        SortBy::Attributes => t.sort_attributes,
        SortBy::Dimensions => t.sort_dimensions,
    };
    let icon = |by: SortBy| match by {
        SortBy::Name => Icon::Text,
        SortBy::Modified => Icon::Clock,
        SortBy::Created => Icon::Calendar,
        SortBy::Size => Icon::Database,
        SortBy::Type => Icon::Tag,
        SortBy::Extension => Icon::File,
        SortBy::Attributes => Icon::Lock,
        SortBy::Dimensions => Icon::Ruler,
    };
    let mut items: Vec<MenuItem> =
        SortBy::ALL.iter().map(|by| item(label(*by), icon(*by), MenuAction::SortBy(*by)).checked(s.behavior.sort == *by)).collect();
    items[0].heading = Some(t.sort_by);
    items.push(item(t.sort_asc, Icon::Up, MenuAction::SortDescending(false)).checked(!s.behavior.sort_desc).separated());
    items.push(item(t.sort_desc, Icon::DownArrow, MenuAction::SortDescending(true)).checked(s.behavior.sort_desc));
    // Where folders stand among the files.
    let placed = |folders: FolderOrder| {
        let (label, icon) = match folders {
            FolderOrder::Before => (t.folders_before, Icon::Sort),
            FolderOrder::First => (t.folders_first, Icon::Dir),
            FolderOrder::Mixed => (t.folders_mixed, Icon::Files),
        };
        item(label, icon, MenuAction::SortFolders(folders)).checked(s.behavior.sort_folders == folders)
    };
    let at = items.len();
    items.extend(FolderOrder::ALL.into_iter().map(placed));
    items[at] = items[at].clone().headed(t.tab_folders).separated();

    // Beside the order, in a column of its own: what the entries are gathered by.
    let chosen = s.behavior.group;
    let gathered =
        |group: GroupBy, label: &str, icon: Icon| item(label, icon, MenuAction::GroupBy(group)).checked(chosen == group).in_column(1);
    items.push(gathered(GroupBy::None, t.group_none, Icon::Minus).headed(t.group_by));
    items.push(gathered(GroupBy::Sort, t.group_same, Icon::Sort));
    let at = items.len();
    items.extend(SortBy::ALL.iter().map(|by| gathered(GroupBy::by(*by), label(*by), icon(*by))));
    items[at].separated = true;
    items.push(item(t.group_folders, Icon::Dir, MenuAction::GroupFolders).checked(s.behavior.group_folders).separated().in_column(1));
    items
}

fn google_fonts_menu(s: &AppState) -> Vec<MenuItem> {
    let chosen = s.look.google_font.as_deref().filter(|_| s.look.google_fonts);
    let named =
        |(index, name): (usize, &String)| item(name, Icon::Globe, MenuAction::SetGoogleFont(index)).checked(chosen == Some(name.as_str()));
    s.fonts_fetched.iter().enumerate().map(named).collect()
}

fn fonts_menu(s: &AppState) -> Vec<MenuItem> {
    let chosen = s.look.font.as_deref();
    // While a font from Google Fonts is in use, none of these is the one on screen.
    let chosen = chosen.filter(|_| !s.look.google_fonts);
    let standard = item(s.t().font_default, Icon::Text, MenuAction::SetFont(None)).checked(s.look.family().is_none());
    let named =
        |(index, name): (usize, &String)| item(name, Icon::Text, MenuAction::SetFont(Some(index))).checked(chosen == Some(name.as_str()));
    let mut items = vec![standard];
    items.extend(s.fonts.iter().enumerate().map(named));
    if let Some(first) = items.get_mut(1) {
        first.separated = true;
    }
    items
}

fn view_menu(s: &AppState) -> Vec<MenuItem> {
    let t = s.t();
    let named = |view: ViewMode| match view {
        ViewMode::Icons => (t.view_icons, Icon::Grid),

        ViewMode::Details => (t.view_details, Icon::Rows),
        ViewMode::List => (t.view_list, Icon::Names),
        ViewMode::Mosaic => (t.view_mosaic, Icon::Mosaic),
        ViewMode::Columns => (t.view_columns, Icon::Columns),
    };
    let entry = |view: &ViewMode| item(named(*view).0, named(*view).1, MenuAction::SetView(*view)).checked(s.behavior.view == *view);
    ViewMode::ALL.iter().map(entry).collect()
}

fn hotkeys_menu(s: &AppState) -> Vec<MenuItem> {
    let named = |keys: &Hotkey| {
        let (label, icon) = keys.keys().map_or((s.t().hotkey_off, Icon::Minus), |written| (written, Icon::Keyboard));
        item(label, icon, MenuAction::SetHotkey(*keys)).checked(s.behavior.hotkey == *keys)
    };
    Hotkey::ALL.iter().map(named).collect()
}

fn languages_menu(s: &AppState) -> Vec<MenuItem> {
    let t = s.t();
    Language::ALL.iter().map(|l| item(l.label(t), Icon::Lang, MenuAction::SetLanguage(*l)).checked(s.language == *l)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(crumbs: &[Crumb]) -> Vec<String> {
        crumbs
            .iter()
            .map(|c| match c {
                Crumb::Dots => "…".to_owned(),
                Crumb::Level { title, .. } => title.clone(),
            })
            .collect()
    }

    fn rel(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn up_to_three_levels_are_shown_in_full() {
        let (shown, hidden) = crumbs("Работа", &rel(&["Архив", "2025"]));
        assert_eq!(titles(&shown), ["Работа", "Архив", "2025"]);
        assert!(hidden.is_empty());
        assert_eq!(shown[2], Crumb::Level { title: "2025".into(), depth: 2, current: true });
        assert_eq!(shown[0], Crumb::Level { title: "Работа".into(), depth: 0, current: false });
    }

    #[test]
    fn deeper_paths_collapse_all_but_the_last_two_levels() {
        let (shown, hidden) = crumbs("Много папок", &rel(&["Уровень 2", "Уровень 3", "Уровень 4"]));
        assert_eq!(titles(&shown), ["…", "Уровень 3", "Уровень 4"]);
        assert_eq!(hidden, vec![("Много папок".to_owned(), 0), ("Уровень 2".to_owned(), 1)]);
        assert_eq!(shown[1], Crumb::Level { title: "Уровень 3".into(), depth: 2, current: false });
    }

    #[test]
    fn a_folder_at_its_top_level_has_one_current_crumb() {
        let (shown, _) = crumbs("Игры", &[]);
        assert_eq!(shown, vec![Crumb::Level { title: "Игры".into(), depth: 0, current: true }]);
    }
}
