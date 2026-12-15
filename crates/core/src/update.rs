//! The reducer: the one place where the state changes.

use std::path::{Path, PathBuf};

use crate::color::{Hsv, Rgba, parse_color};
use crate::config::{
    Accent, BarHeight, BarOpacity, Blur, FontSize, Gap, Hex, NameLimit, Radius, RevealDelay, Tint, WinOpacity, is_font_name,
};
use crate::config::{Align, Behavior, Config, IconChoice, IconColor, Look, MosaicColumns, Position, Shape, SortBy, Theme, ViewMode};
use crate::config::{Density, Hotkey, ICON_STEP, IconSize};
use crate::geom::{Point, Rect};
use crate::i18n::fill;
use crate::icons::Icon;
use crate::menu::{MenuAction, menu_items};
use crate::model::{
    DirId, Entry, Folder, MAX_FOLDERS, MAX_PICTURES, NO_SIZE, SHAPE_PLAIN, TabId, clean_title, folders_from_config, group_entries,
    is_picture_name, sort_entries, title_from_path,
};
use crate::names::{ItemName, same_name, unique_name};
use crate::scene::{ScrollInfo, TextMeasure};
use crate::state::*;
use crate::target::{ButtonKey, RangeKey, SegKey, SettingsTab, SwatchKey, SwitchKey, Target};
use crate::view::{self, Slot};

pub const HOLD_MS: u32 = 1400;
/// How many pictures are asked about in one go when their sizes are read.
pub const SIZES_AT_ONCE: usize = 512;
/// How long files are held over a folder of the panel before it opens under them.
pub const SPRING_MS: u32 = 700;
pub const TOAST_MS: u32 = 6000;
/// Length of the exit animation an item plays before it goes to the Recycle Bin.
pub const DIE_MS: u32 = 240;
/// How long the pointer rests on a folder before its tooltip appears.
pub const TIP_MS: u32 = 550;
/// How long typing in the search field must pause before the search starts.
pub const SEARCH_PAUSE_MS: u32 = 250;
/// How long the disk is left to finish what it is doing before it is looked at.
pub const REFRESH_MS: u32 = 400;
/// The most that is kept of what is typed as a link to a font.
pub const MAX_LINK_CHARS: usize = 300;
/// How long after a directory is found gone it is looked for once more. Something that
/// replaces a directory takes it away for a moment; one still gone then is gone.
pub const RECHECK_MS: u32 = 3000;
/// How far one press of an arrow key scrolls what has no cursor to move, in DIPs:
/// unhurried, a row at a time.
pub const KEY_STEP: f32 = 28.0;
/// While a folder is held near an end of what it is dragged along, the list moves this
/// far, this often.
pub const DRAG_SCROLL_STEP: f32 = 14.0;
pub const DRAG_SCROLL_MS: u32 = 30;
/// How near an end counts as near.
const DRAG_SCROLL_EDGE: f32 = 30.0;
/// The longest thing that can be searched for, in characters.
pub const MAX_QUERY_CHARS: usize = 64;
/// How often the application considers looking for a new version. The shell skips the
/// looks that come sooner than a day after the last one.
pub const UPDATE_TICK_MS: u32 = 6 * 60 * 60 * 1000;

/// Bar and window opacity and blur of the four materials: glass, frosted, light, solid.
pub const MATERIALS: [(u8, u8, u8); 4] = [(62, 62, 28), (82, 84, 48), (36, 50, 16), (100, 100, 0)];

/// Applies `msg` to the state and returns the work it asks of the outside world.
pub fn update(s: &mut AppState, msg: Msg, measure: &dyn TextMeasure) -> Vec<Effect> {
    let searched = |s: &AppState| s.open.as_ref().filter(|open| open.searched()).and_then(|_| s.open_dir());
    let before = searched(s);
    // The keys that call the panel are asked of Windows at the start, and again
    // whenever the settings come to name other keys, however they came to.
    let keys = if msg == Msg::Started { Hotkey::Off } else { s.behavior.hotkey };
    let mut cx = Cx { s, out: Vec::new(), measure };
    cx.handle(msg);
    cx.restart_if_due();
    cx.ask_for_sizes();
    if cx.s.behavior.hotkey != keys {
        cx.out.push(Effect::SetHotkey(cx.s.behavior.hotkey));
    }
    // A search whose folder window has closed, moved on or dropped it is not waited for.
    if before.is_some() && before != searched(cx.s) {
        cx.out.push(Effect::StopSearch);
    }
    cx.out
}

/// Why the picked-up item cannot be dropped into `dir`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveBlock {
    AlreadyHere,
    IntoItself,
}

pub fn move_block(moving: &MoveOp, dir: &Path) -> Option<MoveBlock> {
    if same_path(dir, &moving.dir) {
        Some(MoveBlock::AlreadyHere)
    } else if moving.names.iter().any(|name| is_within(dir, &moving.dir.join(name))) {
        Some(MoveBlock::IntoItself)
    } else {
        None
    }
}

/// The frosted material: what the System theme uses, to sit beside the taskbar.
const FROSTED: (u8, u8, u8) = MATERIALS[1];

/// `look` with the opacity and blur of a material.
fn themed(look: &Look, (bar, win, blur): (u8, u8, u8)) -> Look {
    Look {
        bar_opacity: BarOpacity::new(bar.into()),
        win_opacity: WinOpacity::new(win.into()),
        blur: Blur::new(blur.into()),
        ..look.clone()
    }
}

/// Hands the sizes read for the pictures of `old` on to those of `new` that are the
/// same files still: of the same name, length and time of change.
fn keep_sizes(old: &[Entry], new: &mut [Entry]) {
    let known: std::collections::HashMap<&str, &Entry> =
        old.iter().filter(|entry| entry.pixels != (0, 0)).map(|entry| (entry.name.as_str(), entry)).collect();
    if known.is_empty() {
        return;
    }
    for entry in new.iter_mut().filter(|entry| entry.pixels == (0, 0)) {
        if let Some(was) = known.get(entry.name.as_str()).filter(|was| (was.size, was.modified) == (entry.size, entry.modified)) {
            entry.pixels = was.pixels;
        }
    }
}

fn clamp_scroll(value: f32, info: ScrollInfo) -> f32 {
    value.clamp(0.0, info.max.max(0.0))
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

struct Cx<'a> {
    s: &'a mut AppState,
    out: Vec<Effect>,
    measure: &'a dyn TextMeasure,
}

impl Cx<'_> {
    fn handle(&mut self, msg: Msg) {
        match msg {
            // A panel that hides starts hidden: nothing flashes on screen at sign-in.
            Msg::Started => {
                self.count_all();
                self.look_for_update(false);
                self.out.push(Effect::Timer(TimerId::UpdateCheck, UPDATE_TICK_MS));
            }
            // Whoever looks for a panel that hides should find something on screen.
            Msg::Summon => {
                self.quiet();
                if self.s.settings.is_none() {
                    self.show_settings(self.s.last_settings_tab);
                }
            }
            Msg::Pointer(p) => match p.kind {
                PointerKind::Enter => {
                    self.rest_on(&p.target, p.rect);
                    self.enter(&p.target);
                }
                PointerKind::Context => {
                    self.rest();
                    self.context(p);
                }
                PointerKind::Click => {
                    self.rest();
                    self.click(p);
                }
            },
            Msg::Wheel { surface, delta } => self.wheel(surface, delta),
            Msg::Zoom { surface: Surface::Flyout, closer } => self.zoom(closer),
            Msg::Zoom { .. } => {}
            Msg::Drag { target: Target::Range(key), fraction, .. } => self.set_range(key, fraction),
            Msg::Drag { target: Target::ScrollBar(surface), fraction, .. } => self.scroll_to(surface, fraction),
            // Across the square the colour grows stronger, down it grows darker.
            Msg::Drag { target: Target::ColorSpot, spot, .. } => self.tune(|hsv| (hsv.s, hsv.v) = (spot.x, 1.0 - spot.y)),
            Msg::Drag { target: Target::ColorHue, fraction, .. } => self.tune(|hsv| hsv.h = fraction * 360.0),
            Msg::Drag { .. } => {}
            Msg::Grab { surface, target, at, rect } => {
                self.rest();
                self.grab(surface, target, at, rect);
            }
            Msg::Carry { at } => self.carry(at),
            Msg::Release => self.release(),
            Msg::Timer(id) => self.timer(id),
            Msg::Edit(edit) => self.edit(edit),
            Msg::Dismiss => self.dismiss(),
            Msg::Key { surface, key, mods } => self.key(surface, key, mods),
            Msg::Pictures(names) => self.s.pictures = names.into_iter().filter(|name| is_picture_name(name)).take(MAX_PICTURES).collect(),
            Msg::PictureKept(Ok(Some(name))) if is_picture_name(&name) => {
                if !self.s.pictures.contains(&name) && self.s.pictures.len() < MAX_PICTURES {
                    self.s.pictures.push(name.clone());
                }
                if let Some(what) = self.s.picture_for.take() {
                    self.wear_picture(what, name);
                }
            }
            Msg::PictureKept(Ok(_)) => self.s.picture_for = None,
            Msg::PictureKept(Err(failure)) => {
                self.s.picture_for = None;
                self.alert(failure.text(self.s.t()));
            }
            // The user went elsewhere: nothing of ours stays open over their work.
            Msg::Deactivated => {
                self.rest();
                self.edit(EditMsg::Blur);
                self.release();
                self.close_folder();
                self.s.settings = None;
            }
            Msg::SystemFolders(folders) => self.s.system_folders = folders,
            Msg::Fonts { system, fetched } => {
                (self.s.fonts, self.s.fonts_fetched) = (system, fetched);
                self.want_font();
            }
            Msg::FontFetched(Ok(family)) if is_font_name(&family) => {
                self.s.font_busy = false;
                (self.s.look.google_font, self.s.look.google_fonts) = (Some(family.clone()), true);
                self.toast(fill(self.s.t().toast_font, &[&family]), None);
                self.save();
            }
            Msg::FontFetched(Ok(_)) => self.s.font_busy = false,
            Msg::FontFetched(Err(failure)) => {
                self.s.font_busy = false;
                self.alert(failure.text(self.s.t()));
            }
            Msg::PanelHover(inside) => self.panel_hover(inside),
            Msg::PointerLeft => self.rest(),
            Msg::Listed { dir, result, total } => self.listed(&dir, result, total),
            Msg::Sized { dir, sizes } => self.sized(&dir, sizes),
            Msg::Counted { tab, found, id, again } => self.counted(tab, found, id, again),
            Msg::DiskChanged => self.disk_changed(),
            Msg::DirMoved { from, to } => self.follow(&from, &to),
            Msg::Fs(result) => self.fs_done(result),
            Msg::Found { dir, query, entries } => self.found(&dir, &query, entries),
            Msg::Notice(text) => self.alert(text),
            Msg::FolderPicked(Some(path)) => self.add_folder(path, false),
            Msg::FolderPicked(None) => {}
            Msg::FoldersDropped(dirs) => dirs.into_iter().for_each(|dir| self.add_folder(dir, false)),
            Msg::DropOver { surface, on } => self.drop_over(surface, on),
            Msg::DropLeft { surface } => {
                if self.s.dropping.as_ref().is_some_and(|over| over.surface == surface) {
                    self.s.dropping = None;
                    self.out.push(Effect::CancelTimer(TimerId::Spring));
                }
            }
            Msg::TextRead { path, lines } => {
                // What turned out not to be text is shown as any other file is.
                if let Some(preview) = self.s.preview.as_mut().filter(|preview| preview.path == path) {
                    preview.shows = lines.map_or(Shows::Card, |lines| Shows::Text(Some(lines)));
                }
            }
            Msg::Hotkey => self.call(),
            // The keys stay with whoever has them, and the settings say so.
            Msg::HotkeyRefused => {
                self.s.behavior.hotkey = Hotkey::Off;
                self.alert(self.s.t().err_hotkey.to_owned());
                self.save();
            }
            // Whatever is on the clipboard now, it is not what was cut here.
            Msg::ClipboardChanged => self.s.cut.clear(),
            Msg::Pasted(true) => {
                self.s.cut.clear();
                self.disk_changed();
            }
            Msg::Pasted(false) => self.toast(self.s.t().toast_nothing_to_paste.to_owned(), None),
            Msg::DragEnded => {
                self.s.carried.clear();
                // What was let go may have landed in a folder the program shows.
                self.disk_changed();
            }
            Msg::SystemLook(look) => self.s.sys = look,
            Msg::Toggles(toggles) => self.s.toggles = toggles,
            Msg::Screen { size, taskbar } => (self.s.screen, self.s.taskbar) = (size, taskbar),
            Msg::Neighbours(edges) => {
                self.s.shared_edges = edges;
                self.leave_closed_edge();
            }
            Msg::Imported(Some(cfg)) => {
                let before = Box::new(self.s.config());
                self.adopt(cfg);
                self.toast(self.s.t().toast_imported.to_owned(), Some(Undo::Import(before)));
            }
            Msg::Imported(None) => self.alert(self.s.t().toast_import_failed.to_owned()),
            Msg::Exported(true) => self.toast(self.s.t().toast_exported.to_owned(), None),
            Msg::Exported(false) => {}
            Msg::UpdateFound(Some(version)) if self.s.behavior.auto_update => self.install(version),
            Msg::UpdateFound(Some(version)) => self.s.update = UpdateState::Available(version),
            Msg::UpdateFound(None) => self.s.update = UpdateState::Current,
            Msg::UpdateFailed(reason) => {
                self.s.update = UpdateState::Failed(reason);
                self.s.update_by_hand = false;
            }
            Msg::UpdateInstalled => self.s.restart_when_idle = true,
        }
    }

    // ── Presence ────────────────────────────────────────────────────────────────

    /// The pointer came to rest on `target`. If that is a folder whose name the panel does
    /// not show in full, a tooltip will say it after a moment; anything else, and any
    /// click, takes a tooltip away.
    /// The pointer came to rest on `target`, whose place on screen is `by`: a tooltip
    /// may be due. The pause is before the first one; while one is said, the next is
    /// said at once.
    fn rest_on(&mut self, target: &Target, by: Rect) {
        let named = self.tip_of(target, by).filter(|_| self.s.behavior.tooltips);
        if named != self.s.tip_for {
            let at_once = named.is_some() && self.s.tip.is_some();
            self.out.push(match named {
                Some(_) if !at_once => Effect::Timer(TimerId::Tip, TIP_MS),
                _ => Effect::CancelTimer(TimerId::Tip),
            });
            (self.s.tip_for, self.s.tip) = (named.clone(), named.filter(|_| at_once));
        }
    }

    /// The pointer rests on nothing that has a tooltip.
    fn rest(&mut self) {
        self.rest_on(&Target::Panel, Rect::default());
    }

    /// What a tooltip would say about `target`: a folder's name when the panel does not
    /// show all of it, or what a button without words does.
    fn tip_of(&self, target: &Target, by: Rect) -> Option<Tip> {
        let s = &*self.s;
        // A menu takes the pointer for itself; of what is in a menu, only a button
        // without words says what it does.
        let in_menu = matches!(target, Target::IconReset | Target::PictureDelete(_));
        if (s.menu.is_some() && !in_menu) || s.confirm.is_some() || s.drag.is_some() {
            return None;
        }
        let t = s.t();
        let hint = |text| Some(Tip::Hint { text, by });
        let note = |first, second| Tip::Note { first, second, by };
        match target {
            Target::Tab(id) if !s.busy() => s.folder(*id).filter(|f| !self.name_shown(f)).map(|f| Tip::Name(f.id)),
            // While a search is on, the same target is the field the words are typed in.
            Target::SearchButton if s.open.as_ref().is_some_and(|open| open.search.is_none()) => hint(t.search),
            Target::SortButton => hint(t.sort_by),
            Target::ViewButton => hint(t.view),
            Target::NewFolder => hint(t.new_folder),
            Target::Back => hint(t.back),
            Target::CopyPath => hint(t.copy_path),
            // A place on the way down says the whole way to it; the dots, the way to
            // the last place they stand for.
            Target::Crumb(depth) => s.dir_at(*depth).map(|dir| note(dir.to_string_lossy().into_owned(), String::new())),
            Target::CrumbDots => {
                let hidden = s.open.as_ref().map_or(0, |open| open.rel.len().saturating_sub(2));
                s.dir_at(hidden).map(|dir| note(dir.to_string_lossy().into_owned(), String::new()))
            }
            // An entry says its whole name, and what a table would say beside it.
            Target::Item(name) if s.moving.is_none() => {
                let open = s.open.as_ref().filter(|open| open.rename.is_none() && open.ask.is_none())?;
                open.shown().iter().find(|entry| &entry.name == name).map(|entry| note(entry.leaf().to_owned(), s.known_of(entry)))
            }
            Target::PaneItem(level, name) if s.moving.is_none() => {
                let above = s.open.as_ref().and_then(|open| open.panes.get(*level))?;
                above
                    .listing
                    .entries()
                    .iter()
                    .find(|entry| &entry.name == name)
                    .map(|entry| note(entry.leaf().to_owned(), s.known_of(entry)))
            }
            Target::SearchClear => hint(t.close),
            Target::SearchPin => hint(t.pin_search),
            Target::IconReset => hint(t.icon_reset),
            Target::PictureDelete(_) => hint(t.picture_delete),
            Target::Button(ButtonKey::FontReset) => hint(t.font_reset),
            Target::Button(ButtonKey::FetchFont) => hint(t.font_fetch_add),
            _ => None,
        }
    }

    /// Whether the panel shows the folder's whole name.
    fn name_shown(&self, folder: &Folder) -> bool {
        view::panel::shows_whole_name(self.s, self.measure, folder)
    }

    fn panel_hover(&mut self, inside: bool) {
        if !inside {
            self.rest();
        }
        let presence = &mut self.s.presence;
        presence.hovered = inside;
        if !inside {
            presence.revealed = false;
            self.out.push(Effect::CancelTimer(TimerId::Reveal));
        } else if self.s.panel_shown() {
            // Already out: resting on it keeps it out after whatever pinned it goes away.
            self.s.presence.revealed = true;
        } else {
            self.out.push(Effect::Timer(TimerId::Reveal, self.s.behavior.reveal_ms()));
        }
    }

    /// The panel lingers for a moment after something on it changed.
    fn keep(&mut self) {
        self.s.presence.hold = true;
        self.out.push(Effect::Timer(TimerId::Hold, HOLD_MS));
    }

    fn timer(&mut self, id: TimerId) {
        match id {
            TimerId::Hold => self.s.presence.hold = false,
            TimerId::Reveal => {
                self.s.presence.revealed = self.s.presence.hovered;
                // About to be looked at: are the folders still where they were?
                if self.s.presence.revealed {
                    self.count_all();
                }
            }
            TimerId::Spring => {
                if let Some(Target::Tab(id)) = self.s.dropping_on(Surface::Panel).cloned() {
                    self.open_tab(id);
                }
            }
            TimerId::Recheck => {
                self.s.recheck_due = false;
                let missing = self.s.folders.iter().filter(|f| f.missing);
                let looks = missing.map(|f| Effect::CountDir { tab: f.id, dir: f.path.clone(), id: f.dir_id, again: true });
                self.out.extend(looks.collect::<Vec<_>>());
            }
            TimerId::DragScroll => {
                self.s.drag_scrolling = false;
                self.scroll_under_drag();
            }
            TimerId::Refresh => {
                self.s.refresh_due = false;
                self.refresh();
                self.count_all();
            }
            TimerId::Toast => (self.s.toast, self.s.forgotten) = (None, 0),
            TimerId::Die => {
                let dying = self.s.open.as_ref().map(|o| o.dying.clone()).unwrap_or_default();
                self.recycle_items(&dying);
            }
            TimerId::Tip => self.s.tip = self.s.tip_for.clone(),
            TimerId::Search => self.search_now(),
            TimerId::UpdateCheck => {
                self.look_for_update(false);
                self.out.push(Effect::Timer(TimerId::UpdateCheck, UPDATE_TICK_MS));
            }
        }
    }

    // ── Updates ─────────────────────────────────────────────────────────────────

    fn look_for_update(&mut self, manual: bool) {
        let underway = matches!(self.s.update, UpdateState::Checking | UpdateState::Downloading(_));
        // A version already found waits for the user; a quiet look would only forget it.
        let known = !manual && matches!(self.s.update, UpdateState::Available(_));
        if underway || known || !(manual || self.s.behavior.check_updates) {
            return;
        }
        if manual {
            self.s.update = UpdateState::Checking;
        }
        self.out.push(Effect::CheckUpdate { manual });
    }

    fn install(&mut self, version: String) {
        self.s.update = UpdateState::Downloading(version);
        self.out.push(Effect::InstallUpdate);
    }

    /// A new version waits on disk. It takes over as soon as that interrupts nothing,
    /// or at once when the user asked for it by hand.
    fn restart_if_due(&mut self) {
        if self.s.restart_when_idle && (self.s.update_by_hand || !self.s.busy()) {
            self.s.restart_when_idle = false;
            self.out.push(Effect::Restart);
        }
    }

    // ── Pointer ─────────────────────────────────────────────────────────────────

    fn enter(&mut self, target: &Target) {
        // The wheel turns the column the pointer is over.
        let over = match target {
            Target::Pane(level) | Target::PaneItem(level, _) => Some(*level),
            _ => None,
        };
        self.with_open(|open| open.over_pane = over.filter(|level| *level < open.panes.len()));
        let Target::Tab(id) = target else { return };
        let idle = self.s.menu.is_none() && self.s.tab_rename.is_none() && self.s.confirm.is_none() && self.s.drag.is_none();
        let closed = self.s.open.as_ref().is_none_or(|o| o.tab != *id);
        if self.s.behavior.hover_open && idle && closed {
            self.open_tab(*id);
        }
    }

    fn context(&mut self, p: Pointer) {
        let kind = match p.target {
            Target::Tab(id) => MenuKind::Tab(id),
            Target::FolderRow(id) | Target::FolderIcon(id) | Target::FolderPin(id) => MenuKind::Folder(id),
            Target::Panel | Target::Gear | Target::ListAll | Target::StripPrev | Target::StripNext | Target::AddFolder => MenuKind::Panel,
            Target::Item(name) if self.s.moving.is_none() => {
                self.menu_is_for(&name);
                MenuKind::Item(name)
            }
            // The ground of a folder window that has been read, with nothing else
            // going on in it: what can be done in the directory itself.
            Target::Flyout if self.s.moving.is_none() && self.takes_in() => MenuKind::Window,
            _ => return,
        };
        self.open_menu(kind, Anchor::At(p.at));
    }

    fn click(&mut self, p: Pointer) {
        // A question and an open menu are modal: a click anywhere else only closes them.
        // A question may lie over the menu it was asked from, and is answered first.
        let on_question = matches!(p.target, Target::Confirm | Target::ConfirmYes | Target::ConfirmNo);
        if self.s.confirm.is_some() && !on_question {
            self.s.confirm = None;
            return;
        }
        let in_menu = matches!(
            p.target,
            Target::MenuItem(_)
                | Target::Menu
                | Target::IconChoice(_)
                | Target::PictureChoice(_)
                | Target::PictureDelete(_)
                | Target::PickPicture
                | Target::IconReset
                | Target::ColorSpot
                | Target::ColorHue
                | Target::ColorField
                | Target::ScrollBar(_)
        ) || self.in_view_choice(&p.target);
        if self.s.menu.is_some() && !in_menu && !on_question {
            self.s.menu = None;
            return;
        }
        // A search with nothing in it, left alone, goes away with the next click that is
        // not on the search itself.
        let idle =
            self.s.open.as_ref().and_then(|o| o.search.as_ref()).is_some_and(|search| !search.typing && search.query.trim().is_empty());
        if idle && !matches!(p.target, Target::SearchButton | Target::SearchClear | Target::SearchPin) {
            self.end_search();
        }
        match p.target {
            Target::Tab(id) => self.toggle_tab(id),
            Target::StripPrev => self.page_strip(-1.0),
            Target::StripNext => self.page_strip(1.0),
            Target::ListAll => self.open_menu(MenuKind::AllFolders, Anchor::Under(p.rect)),
            Target::AddFolder => self.open_menu(MenuKind::AddFolder, Anchor::Under(p.rect)),
            Target::Gear => self.toggle_settings(None),
            Target::Back => self.go_to_depth(self.s.open.as_ref().map_or(0, |o| o.rel.len().saturating_sub(1))),
            Target::Crumb(depth) => self.go_to_depth(depth),
            Target::CrumbDots => self.open_menu(MenuKind::Crumbs, Anchor::Under(p.rect)),
            Target::CopyPath => self.copy_path(None),
            Target::NewFolder => self.new_folder(),
            Target::SearchButton => self.start_search(),
            Target::SearchClear => self.end_search(),
            Target::SearchPin => self.pin_search(),
            Target::SortButton => self.open_menu(MenuKind::Sort, Anchor::Under(p.rect)),
            Target::ViewButton => self.open_menu(MenuKind::View, Anchor::Under(p.rect)),
            // The title of a column orders by it; the one already ordered by turns round.
            Target::Column(by) => {
                let turned = self.s.behavior.sort == by && !self.s.behavior.sort_desc;
                self.sort_by(by, turned);
            }
            // A look at a file is put away by a click anywhere on it.
            Target::Preview | Target::PreviewClose => self.s.preview = None,
            Target::Item(name) => self.click_item(&name, p.mods),
            Target::PaneItem(level, name) => self.click_pane_item(level, &name),
            Target::Pane(_) => {}
            Target::ItemMore(name) if self.s.moving.is_none() => {
                self.menu_is_for(&name);
                self.open_menu(MenuKind::Item(name), Anchor::Under(p.rect));
            }
            Target::MoveCancel => self.s.moving = None,
            Target::MoveHere => self.move_here(),
            Target::AskCancel => self.with_open(|open| open.ask = None),
            Target::AskDontAsk => self.with_open(|open| {
                if let Some(ask) = &mut open.ask {
                    ask.dont_ask = !ask.dont_ask;
                }
            }),
            Target::AskConfirm => self.confirm_delete(),
            Target::MenuItem(index) => self.pick(index),
            Target::IconChoice(index) => self.choose_icon(index),
            Target::IconReset => self.reset_icon(),
            Target::PictureChoice(index) => {
                if let (Some(Menu { kind: MenuKind::Icons(what), .. }), Some(name)) =
                    (self.s.menu.take(), self.s.pictures.get(index).cloned())
                {
                    self.wear_picture(what, name);
                }
            }
            Target::PictureDelete(index) => self.ask_to_delete_picture(index),
            Target::PickPicture => {
                if let Some(Menu { kind: MenuKind::Icons(what), .. }) = self.s.menu.take() {
                    self.s.picture_for = Some(what);
                    self.out.push(Effect::PickPicture);
                }
            }
            // The square and the line of hues answer to being held, not to a click.
            Target::ColorSpot | Target::ColorHue => {}
            Target::ColorField => {
                if let Some(Menu { kind: MenuKind::Colors { hsv, typing, .. }, .. }) = &mut self.s.menu {
                    *typing = Some(hsv.color().to_hex());
                }
            }
            Target::ConfirmYes => self.confirmed(),
            Target::ConfirmNo => self.s.confirm = None,
            Target::Undo => self.undo(),
            Target::ToastClose => {
                self.s.toast = None;
                self.out.push(Effect::CancelTimer(TimerId::Toast));
            }
            Target::SettingsClose => self.s.settings = None,
            Target::SettingsMore => self.open_menu(MenuKind::SettingsActions, Anchor::Under(p.rect)),
            Target::SettingsTab(tab) => self.show_settings(tab),
            Target::Switch(key) => self.flip(key),
            Target::Seg(key, index) => self.choose(key, index, p.rect),
            Target::Swatch(key, index) => self.swatch(key, index, p.rect),
            Target::Range(key) => self.set_range(key, (p.at.x - p.rect.x) / p.rect.w.max(1.0)),
            Target::Button(key) => self.press(key, p.rect),
            Target::FolderIcon(id) => self.open_menu(MenuKind::Icons(IconFor::Tab(id)), Anchor::Under(p.rect)),
            Target::FolderPin(id) => self.toggle_pin(id),
            Target::ItemMore(_)
            | Target::FolderRow(_)
            | Target::Flyout
            | Target::Panel
            | Target::Menu
            | Target::Toast
            | Target::Confirm
            | Target::Settings
            | Target::ScrollBar(_)
            | Target::OpenMark
            | Target::Deco(_) => {}
        }
    }

    /// Whether `target` is one of the controls the choice of a view holds beside the
    /// views themselves, while that choice is open.
    fn in_view_choice(&self, target: &Target) -> bool {
        let held = matches!(
            target,
            Target::Seg(SegKey::Density, _)
                | Target::Range(RangeKey::IconSize | RangeKey::PictureSize)
                | Target::Switch(SwitchKey::Hidden | SwitchKey::Extensions)
        );
        held && matches!(self.s.menu, Some(Menu { kind: MenuKind::View, .. }))
    }

    /// The scroll bar of `surface` was pressed or dragged to `fraction` of its length.
    fn scroll_to(&mut self, surface: Surface, fraction: f32) {
        match surface {
            Surface::Panel => {}
            Surface::Flyout => {
                let info = view::flyout::scroll_info(self.s, self.measure);
                self.with_open(|open| open.scroll = view::scroll_at(fraction, info));
            }
            Surface::Settings => self.s.settings_scroll = view::scroll_at(fraction, view::settings::scroll_info(self.s, self.measure)),
            Surface::Menu => {
                let info = view::menu::scroll_info(self.s, self.measure);
                if let Some(menu) = &mut self.s.menu {
                    menu.scroll = view::scroll_at(fraction, info);
                }
            }
        }
    }

    fn wheel(&mut self, surface: Surface, delta: f32) {
        match surface {
            Surface::Panel if self.s.behavior.wheel => {
                let info = view::panel::layout(self.s, self.measure).scroll;
                self.s.strip_scroll = clamp_scroll(self.s.strip_scroll + delta, info);
            }
            Surface::Panel => {}
            Surface::Flyout => {
                // Over the column of a directory above, that column is turned.
                let above = self.s.open.as_ref().and_then(|open| open.over_pane);
                let l = above.and_then(|_| view::flyout::layout(self.s, self.measure));
                let pane =
                    above.zip(l).and_then(|(level, l)| l.panes.iter().find(|pane| pane.level == level).map(|pane| (level, pane.scroll)));
                if let Some((level, info)) = pane {
                    self.with_open(|open| open.panes[level].scroll = clamp_scroll(open.panes[level].scroll + delta, info));
                    return;
                }
                let Some(l) = view::flyout::layout(self.s, self.measure) else { return };
                // A list is turned a whole column at a time: a name cut in half at the
                // edge of the window is no use to anyone.
                let stride = l.list_rows.map(|_| l.column_w + view::flyout::TILE_GAP);
                self.with_open(|open| {
                    let to = match stride {
                        Some(stride) => {
                            let at = (open.scroll / stride).round();
                            let columns = (delta / stride).round();
                            (at + if columns == 0.0 { delta.signum() } else { columns }) * stride
                        }
                        None => open.scroll + delta,
                    };
                    open.scroll = clamp_scroll(to, l.scroll);
                });
            }
            Surface::Settings => {
                let info = view::settings::scroll_info(self.s, self.measure);
                self.s.settings_scroll = clamp_scroll(self.s.settings_scroll + delta, info);
            }
            Surface::Menu => {
                let info = view::menu::scroll_info(self.s, self.measure);
                if let Some(menu) = &mut self.s.menu {
                    menu.scroll = clamp_scroll(menu.scroll + delta, info);
                }
            }
        }
    }

    // ── The keyboard ────────────────────────────────────────────────────────────

    fn key(&mut self, surface: Surface, key: Key, mods: Mods) {
        self.rest();
        if key == Key::Escape {
            return self.dismiss();
        }
        if self.s.confirm.is_some() {
            if key == Key::Enter {
                self.confirmed();
            }
        } else if self.s.menu.is_some() {
            self.menu_key(key);
        } else if mods == (Mods { ctrl: true, ..Mods::default() }) && key == Key::Char(',') {
            self.toggle_settings(None);
        } else {
            match surface {
                Surface::Flyout => self.flyout_key(key, mods),
                Surface::Settings => self.settings_key(key, mods),
                Surface::Panel | Surface::Menu => {}
            }
        }
    }

    /// In a menu the arrows go from item to item, and Enter takes the one they are on.
    /// A menu that is not a list (icons, colours) only scrolls.
    fn menu_key(&mut self, key: Key) {
        let items = menu_items(self.s);
        let cursor = self.s.menu.as_ref().and_then(|m| m.cursor);
        let able: Vec<usize> = items.iter().enumerate().filter(|(_, item)| item.enabled).map(|(at, _)| at).collect();
        let step = |by: isize| {
            let here = cursor.and_then(|at| able.iter().position(|a| *a == at));
            let next = match here {
                Some(here) => (here as isize + by).rem_euclid(able.len().max(1) as isize) as usize,
                None if by > 0 => 0,
                None => able.len().saturating_sub(1),
            };
            able.get(next).copied()
        };
        let to = match key {
            Key::Enter => return cursor.map_or((), |at| self.pick(at)),
            Key::Up | Key::Down if able.is_empty() => return self.wheel(Surface::Menu, if key == Key::Up { -KEY_STEP } else { KEY_STEP }),
            Key::Up => step(-1),
            Key::Down => step(1),
            // The views stand side by side.
            Key::Left if matches!(self.s.menu, Some(Menu { kind: MenuKind::View, .. })) => step(-1),
            Key::Right if matches!(self.s.menu, Some(Menu { kind: MenuKind::View, .. })) => step(1),
            Key::Home => able.first().copied(),
            Key::End => able.last().copied(),
            _ => return,
        };
        let scroll = to.and_then(|at| view::menu::scroll_showing(self.s, at));
        if let Some(menu) = &mut self.s.menu {
            menu.cursor = to.or(menu.cursor);
            menu.scroll = scroll.unwrap_or(menu.scroll);
        }
    }

    fn settings_key(&mut self, key: Key, mods: Mods) {
        let page = view::settings::scroll_info(self.s, self.measure).page;
        match key {
            Key::Tab if mods.ctrl => {
                let tabs = SettingsTab::ALL;
                let at = tabs.iter().position(|tab| Some(*tab) == self.s.settings).unwrap_or(0);
                let next = if mods.shift { at + tabs.len() - 1 } else { at + 1 } % tabs.len();
                self.show_settings(tabs[next]);
            }
            Key::Up => self.wheel(Surface::Settings, -KEY_STEP),
            Key::Down => self.wheel(Surface::Settings, KEY_STEP),
            Key::PageUp => self.wheel(Surface::Settings, -page),
            Key::PageDown => self.wheel(Surface::Settings, page),
            Key::Home => self.wheel(Surface::Settings, f32::MIN),
            Key::End => self.wheel(Surface::Settings, f32::MAX),
            _ => {}
        }
    }

    /// The name of the entry the keyboard is on.
    fn under_cursor(&self) -> Option<String> {
        let open = self.s.open.as_ref()?;
        open.shown().get(open.cursor?).map(|entry| entry.name.clone())
    }

    fn flyout_key(&mut self, key: Key, mods: Mods) {
        let Some(open) = &self.s.open else { return };
        if open.ask.is_some() {
            if key == Key::Enter {
                self.confirm_delete();
            }
            return;
        }
        let plain = mods == Mods::default();
        let only = |ctrl, shift, alt| mods == Mods { ctrl, shift, alt };
        let found = open.searched();
        let depth = open.rel.len();
        let columns = self.s.behavior.view == ViewMode::Columns && !found;
        let here = self.under_cursor();
        match key {
            // The space bar looks at the entry the keyboard is on, without opening it;
            // pressed again it puts the look away.
            Key::Char(' ') if plain => self.look_at(here.filter(|_| self.s.preview.is_none())),
            Key::Char('f') if only(true, false, false) => self.start_search(),
            Key::F3 if plain => self.start_search(),
            Key::Char('n') if only(true, true, false) => self.new_folder(),
            // As in File Explorer: the path of the entry the keyboard is on, or with
            // none, of the directory itself.
            Key::Char('c') if only(true, true, false) => self.copy_path(here.as_deref()),
            // As in File Explorer: what is picked goes on the clipboard, to be copied or
            // moved where it is pasted; and what is there is pasted here. What a search
            // found is copied from where it lies, and neither cut nor pasted over.
            Key::Char('c') if only(true, false, false) => self.copy_items(self.picked_or_under_cursor(), false),
            Key::Char('x') if only(true, false, false) && !found => self.copy_items(self.picked_or_under_cursor(), true),
            Key::Char('v') if only(true, false, false) => self.paste(),
            Key::F5 if plain => {
                self.refresh();
                self.count_all();
            }
            Key::Tab if mods.ctrl && !mods.alt => self.next_tab(if mods.shift { -1 } else { 1 }),
            // Up a level: Backspace as in File Explorer, Alt+Left and Alt+Up as everywhere.
            Key::Back if plain && depth > 0 => self.go_up(),
            // In columns, left is the column of the folder above and right is into the
            // folder the keyboard is on: the way the Finder walks them.
            Key::Left if plain && columns && depth > 0 => self.go_up(),
            Key::Left if plain && columns => {}
            Key::Right if plain && columns => {
                if let Some(name) = here.filter(|name| self.entry(name).is_some_and(Entry::is_dir)) {
                    self.activate_item(&name);
                    self.with_open(|open| open.cursor = open.cursor.or(Some(0)));
                }
            }
            Key::Left | Key::Up if only(false, false, true) && depth > 0 => self.go_up(),
            Key::Enter if only(false, false, true) => {
                if let Some(name) = here {
                    self.properties_of(&name);
                }
            }
            Key::Enter if only(true, false, false) => {
                if let (Some(dir), Some(name)) = (self.s.open_dir(), here) {
                    self.out.push(Effect::Reveal(dir.join(name)));
                }
            }
            Key::Enter if plain => {
                if let Some(name) = here {
                    self.activate_item(&name);
                    // Arrows go on from the top of wherever Enter led.
                    self.with_open(|open| open.cursor = open.cursor.or(Some(0)));
                }
            }
            Key::F2 if plain && !found => {
                if let Some(name) = here {
                    self.with_open(|open| open.rename = Some(Rename { value: name.clone(), name, error: false }));
                }
            }
            Key::Delete if plain && !found => {
                // What is picked goes together; with nothing picked, the entry the
                // keyboard is on.
                let picked = self.s.open.as_ref().map(|open| open.selected.clone()).unwrap_or_default();
                match (picked.first(), here) {
                    (Some(first), _) => self.ask_delete(self.meant(first)),
                    (None, Some(name)) => self.ask_delete(vec![name]),
                    (None, None) => {}
                }
            }
            // As in File Explorer: hidden entries come into view, or go out of it.
            Key::Char('h') if only(true, false, false) => self.show_hidden(!self.s.behavior.show_hidden),
            Key::Char('a') if only(true, false, false) => self.with_open(|open| {
                open.selected = open.shown().iter().map(|entry| entry.name.clone()).collect();
            }),
            Key::Menu => self.menu_under_cursor(),
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End | Key::PageUp | Key::PageDown if !mods.alt => {
                let from = self.s.open.as_ref().and_then(|open| open.anchor.or(open.cursor));
                self.move_cursor(key);
                // With Shift the keyboard picks everything it passes over; with Ctrl it
                // walks past what is picked; alone it lets go of it, as in File Explorer.
                self.with_open(|open| match (mods.shift, mods.ctrl, open.cursor) {
                    (true, _, Some(to)) => {
                        let from = from.unwrap_or(to).min(open.shown().len().saturating_sub(1));
                        open.anchor = Some(from);
                        open.selected = open.shown()[from.min(to)..=from.max(to)].iter().map(|entry| entry.name.clone()).collect();
                    }
                    (false, false, _) => (open.selected, open.anchor) = (Vec::new(), None),
                    _ => {}
                });
            }
            Key::Char(typed) if plain || only(false, true, false) => self.jump_to(typed),
            _ => {}
        }
    }

    /// Asks Windows for its Properties window of an entry. The folder window goes away
    /// first: it lies over everything, and would lie over that too.
    fn properties_of(&mut self, name: &str) {
        let Some(dir) = self.s.open_dir() else { return };
        self.close_folder();
        self.out.push(Effect::Properties(dir.join(name)));
    }

    /// Whether the directory the window is in can be changed from the window now: it
    /// has been read, and it is the directory itself that shows, not what a search
    /// found below it.
    fn takes_in(&self) -> bool {
        self.s.open.as_ref().is_some_and(|open| matches!(open.listing, Listing::Ready(_)) && !open.searched() && open.ask.is_none())
    }

    /// Puts entries of the directory the window is in on the clipboard, as files: to
    /// be copied where they are pasted, or with `cut` to be moved there.
    fn copy_items(&mut self, names: Vec<String>, cut: bool) {
        let Some(dir) = self.s.open_dir().filter(|_| !names.is_empty()) else { return };
        let paths: Vec<PathBuf> = names.iter().map(|name| dir.join(name)).collect();
        let (t, counted) = (self.s.t(), self.s.lang().objects(paths.len()));
        self.s.cut = if cut { paths.clone() } else { Vec::new() };
        self.out.push(Effect::CopyFiles { paths, cut });
        self.toast(fill(if cut { t.toast_cut } else { t.toast_copied }, &[&counted]), None);
    }

    /// What a key means when nothing in particular was pointed at: everything picked,
    /// or with nothing picked the entry the keyboard is on.
    fn picked_or_under_cursor(&self) -> Vec<String> {
        let picked = self.s.open.as_ref().map(|open| open.selected.clone()).unwrap_or_default();
        if picked.is_empty() { self.under_cursor().into_iter().collect() } else { picked }
    }

    /// Pastes what the clipboard holds into the directory the window is in.
    fn paste(&mut self) {
        if let Some(dir) = self.s.open_dir().filter(|_| self.takes_in()) {
            self.out.push(Effect::Paste(dir));
        }
    }

    /// Puts a path on the clipboard: of the entry called `name` in the directory the
    /// window is in, or of that directory itself.
    fn copy_path(&mut self, name: Option<&str>) {
        let Some(dir) = self.s.open_dir() else { return };
        let path = name.map_or(dir.clone(), |name| dir.join(name));
        // The clipboard holds the path now, and no longer what was cut.
        self.s.cut.clear();
        self.out.push(Effect::CopyText(path.to_string_lossy().into_owned()));
        self.toast(self.s.t().toast_path_copied.to_owned(), None);
    }

    fn start_search(&mut self) {
        self.quiet();
        self.with_open(|open| {
            (open.selected, open.anchor) = (Vec::new(), None);
            let on_show = open.shown().len();
            let search = open.search.get_or_insert_with(|| Search { keep: on_show, ..Search::default() });
            search.typing = true;
        });
        // The names below the folder are read while the first letters are typed.
        if let Some(dir) = self.s.open_dir() {
            self.out.push(Effect::PrepareSearch(dir));
        }
    }

    /// Up one level; the keyboard lands on the folder that was left.
    fn go_up(&mut self) {
        let Some(open) = &self.s.open else { return };
        let left = open.rel.last().cloned();
        self.go_to_depth(open.rel.len().saturating_sub(1));
        self.with_open(|open| open.pending_cursor = left);
    }

    /// The folder on the panel after the open one, or before it; round at the ends.
    fn next_tab(&mut self, by: isize) {
        let tabs: Vec<TabId> = self.s.on_panel().map(|f| f.id).collect();
        let Some(at) = self.s.open.as_ref().and_then(|open| tabs.iter().position(|id| *id == open.tab)) else { return };
        let next = tabs[(at as isize + by).rem_euclid(tabs.len() as isize) as usize];
        if tabs.len() > 1 {
            self.open_tab(next);
        }
    }

    fn move_cursor(&mut self, key: Key) {
        let Some(l) = view::flyout::layout(self.s, self.measure) else { return };
        let Some(open) = &self.s.open else { return };
        let count = open.shown().len();
        if count == 0 {
            return;
        }
        let to = match (open.cursor, key) {
            // The first press lands on the first entry in view.
            (None, Key::End) => count - 1,
            (None, _) => l.first_in_view(open.scroll, count),
            (Some(at), key) => l.step(at, count, key),
        };
        let scroll = l.scroll_showing(to, open.scroll.clamp(0.0, l.scroll.max));
        self.with_open(|open| (open.cursor, open.scroll) = (Some(to), scroll));
        self.look_on();
    }

    /// While a file is being looked at, the look follows the keyboard to another entry.
    fn look_on(&mut self) {
        if self.s.preview.is_some() {
            self.look_at(self.under_cursor());
        }
    }

    /// Shows the entry called `name` without opening it: a picture as large as there
    /// is room for, the beginning of a text, or what is known of anything else. With
    /// no name, the look is put away.
    fn look_at(&mut self, name: Option<String>) {
        self.s.preview = None;
        let (Some(dir), Some(name)) = (self.s.open_dir(), name) else { return };
        let Some(entry) = self.entry(&name).cloned() else { return };
        let path = dir.join(&name);
        let shows = if entry.is_picture() {
            // The picture is fitted by its proportions: read, if they are not known yet.
            if entry.awaits_its_size() {
                self.out.push(Effect::ReadSizes { dir, wanted: vec![(name.clone(), entry.attributes)] });
            }
            Shows::Picture
        } else if entry.is_text() {
            self.out.push(Effect::ReadText(path.clone()));
            Shows::Text(None)
        } else {
            Shows::Card
        };
        self.s.menu = None;
        self.s.preview = Some(Preview { name, path, shows });
    }

    /// Typing a character goes to the next entry whose name begins with it.
    fn jump_to(&mut self, typed: char) {
        let Some(open) = &self.s.open else { return };
        let extensions = self.s.behavior.extensions;
        let begins =
            |entry: &Entry| entry.shown(extensions).chars().next().is_some_and(|first| first.to_lowercase().eq(typed.to_lowercase()));
        let count = open.shown().len();
        let from = open.cursor.map_or(0, |at| at + 1);
        let hit = (0..count).map(|step| (from + step) % count).find(|at| begins(&open.shown()[*at]));
        let (Some(to), Some(l)) = (hit, view::flyout::layout(self.s, self.measure)) else { return };
        let scroll = l.scroll_showing(to, open.scroll.clamp(0.0, l.scroll.max));
        self.with_open(|open| (open.cursor, open.scroll) = (Some(to), scroll));
        self.look_on();
    }

    fn menu_under_cursor(&mut self) {
        let (Some(name), Some(l), Some(open)) = (self.under_cursor(), view::flyout::layout(self.s, self.measure), &self.s.open) else {
            return;
        };
        let Some(at) = open.cursor else { return };
        if self.s.moving.is_none() {
            let tile = l.tile(at, open.scroll.clamp(0.0, l.scroll.max)).shifted(l.rect.x, l.rect.y);
            let spot = Rect::new(tile.x + tile.w / 2.0, tile.y + 8.0, 0.0, tile.h / 2.0);
            self.open_menu(MenuKind::Item(name), Anchor::Under(spot));
            if let Some(menu) = &mut self.s.menu {
                menu.cursor = Some(0);
            }
        }
    }

    fn dismiss(&mut self) {
        // `||` stops at the first thing that was there to put away: one layer per press.
        let s = &mut *self.s;
        let in_window = |s: &mut AppState| {
            // What is picked is let go before a search is put away.
            let let_go = |o: &mut OpenFolder| !std::mem::take(&mut o.selected).is_empty();
            s.open.as_mut().is_some_and(|o| o.rename.take().is_some() || o.ask.take().is_some() || let_go(o) || o.search.take().is_some())
        };
        let put_away = s.preview.take().is_some()
            || s.confirm.take().is_some()
            || s.drag.take().is_some()
            || s.menu.take().is_some()
            || s.tab_rename.take().is_some()
            || in_window(s)
            || s.moving.take().is_some();
        if put_away {
            return;
        }
        if s.open.is_some() {
            self.close_folder();
        } else {
            s.settings = None;
        }
    }

    // ── Small helpers ───────────────────────────────────────────────────────────

    fn with_open(&mut self, change: impl FnOnce(&mut OpenFolder)) {
        if let Some(open) = &mut self.s.open {
            change(open);
        }
    }

    /// Puts away the small transient things: menu, renames, questions.
    fn quiet(&mut self) {
        self.s.menu = None;
        self.s.confirm = None;
        self.s.tab_rename = None;
        self.with_open(|open| {
            open.rename = None;
            open.ask = None;
        });
    }

    fn open_menu(&mut self, kind: MenuKind, anchor: Anchor) {
        self.quiet();
        self.s.menu = Some(Menu { kind, anchor, scroll: 0.0, cursor: None });
    }

    /// Says what was done, with a way to take it back. Not said at all when the user
    /// would rather not be told.
    fn toast(&mut self, text: String, undo: Option<Undo>) {
        if self.s.behavior.toasts {
            self.say(text, undo, false);
        }
    }

    /// Says that something went wrong. This is always said.
    fn alert(&mut self, text: String) {
        self.say(text, None, true);
    }

    fn say(&mut self, text: String, undo: Option<Undo>, problem: bool) {
        self.s.forgotten = 0;
        self.s.generation += 1;
        self.s.toast = Some(Toast { text, undo, problem, id: self.s.generation });
        self.out.push(Effect::Timer(TimerId::Toast, TOAST_MS));
    }

    fn save(&mut self) {
        self.out.push(Effect::SaveConfig);
    }

    fn refresh(&mut self) {
        if let Some(dir) = self.s.open_dir() {
            self.out.push(Effect::ListDir(dir));
        }
        // The columns of the directories above are read along with it.
        let above = self.s.open.as_ref().map_or(0, |open| open.panes.len());
        let dirs: Vec<PathBuf> = (0..above).filter_map(|level| self.s.dir_at(level)).collect();
        self.out.extend(dirs.into_iter().map(Effect::ListDir));
    }

    /// A count came back: the folder's directory holds so many entries, or is gone.
    /// A look at a folder's directory came back.
    fn counted(&mut self, tab: TabId, found: Found, id: Option<DirId>, again: bool) {
        let Some(folder) = self.s.folder_mut(tab) else { return };
        let missing = !matches!(found, Found::Holds(_));
        folder.missing = missing;
        if let Found::Holds(count) = found {
            folder.count = Some(count);
        }
        // The identity is kept with the settings, so that a rename made while the
        // program is not running is followed too.
        if id.is_some() && folder.dir_id != id {
            folder.dir_id = id;
            self.save();
        }
        // A folder that is not there cannot stay open.
        if missing && self.s.open.as_ref().is_some_and(|open| open.tab == tab) {
            self.close_folder();
        }
        match (found, again) {
            // Still gone on the second look: there is nothing left to list. A folder on
            // a drive that is not connected is another matter, and is kept.
            (Found::Gone, true) => {
                self.s.folders.retain(|f| f.id != tab);
                let gone = self.s.forgotten + 1;
                self.toast(fill(self.s.t().toast_gone, &[&gone.to_string()]), None);
                self.s.forgotten = gone;
                self.save();
            }
            (Found::Gone, false) if !std::mem::replace(&mut self.s.recheck_due, true) => {
                self.out.push(Effect::Timer(TimerId::Recheck, RECHECK_MS));
            }
            _ => {}
        }
    }

    /// The shell says the disk changed. What exactly is found out by looking, a moment
    /// later, when whatever is going on has had time to finish.
    fn disk_changed(&mut self) {
        if !std::mem::replace(&mut self.s.refresh_due, true) {
            self.out.push(Effect::Timer(TimerId::Refresh, REFRESH_MS));
        }
    }

    /// A directory was renamed or moved: the folders in it, and the icons chosen for
    /// what lies in it, go with it. A folder still called by its directory's old name
    /// takes the new one.
    fn follow(&mut self, from: &Path, to: &Path) {
        let depth = from.components().count();
        let moved = |path: &Path| {
            let rest: PathBuf = path.components().skip(depth).collect();
            is_within(path, from).then(|| if rest.as_os_str().is_empty() { to.to_owned() } else { to.join(rest) })
        };
        let taken: Vec<PathBuf> = self.s.folders.iter().map(|f| f.path.clone()).collect();
        let mut changed = false;
        for folder in &mut self.s.folders {
            let Some(path) = moved(&folder.path).filter(|path| !taken.iter().any(|other| same_path(other, path))) else { continue };
            if same_path(&folder.path, from) && folder.title == file_name(from) {
                folder.title = clean_title(&file_name(to)).unwrap_or_else(|| folder.title.clone());
                if !folder.own_icon {
                    folder.icon = Icon::for_folder_name(&folder.title);
                }
            }
            (folder.path, folder.missing, changed) = (path, false, true);
        }
        for choice in &mut self.s.icon_choices {
            if let Some(path) = moved(&choice.path) {
                (choice.path, changed) = (path, true);
            }
        }
        if changed {
            self.save();
            self.refresh();
            self.count_all();
        }
    }

    fn count_all(&mut self) {
        let jobs = self.s.pinned().map(|f| Effect::CountDir { tab: f.id, dir: f.path.clone(), id: f.dir_id, again: false });
        self.out.extend(jobs.collect::<Vec<_>>());
    }

    // ── Panel folders ───────────────────────────────────────────────────────────

    fn toggle_tab(&mut self, id: TabId) {
        if self.s.open.as_ref().is_some_and(|o| o.tab == id) {
            self.close_folder();
        } else {
            self.open_tab(id);
        }
    }

    /// The keys that call the panel were pressed. The folder that was open last comes
    /// back, or the first of the panel, with the search ready to be typed into; pressed
    /// with a folder open, they put it away.
    fn call(&mut self) {
        if self.s.open.is_some() {
            return self.close_folder();
        }
        let on_panel: Vec<TabId> = self.s.on_panel().map(|folder| folder.id).collect();
        let wanted = self.s.last_tab.filter(|id| on_panel.contains(id)).or(on_panel.first().copied());
        if let Some(id) = wanted {
            self.s.settings = None;
            self.open_tab(id);
            self.start_search();
        }
    }

    fn close_folder(&mut self) {
        self.quiet();
        self.s.open = None;
        self.s.moving = None;
        self.s.preview = None;
    }

    fn open_tab(&mut self, id: TabId) {
        let Some(folder) = self.s.folder(id).filter(|f| f.pinned && !f.missing) else { return };
        let (dir, expected, kept) = (folder.path.clone(), folder.count.unwrap_or(0), folder.query.clone());
        self.quiet();
        self.s.generation += 1;
        self.s.open = Some(OpenFolder {
            tab: id,
            rel: Vec::new(),
            listing: Listing::Loading,
            expected,
            cursor: None,
            pending_cursor: None,
            total: 0,
            scroll: 0.0,
            rename: None,
            ask: None,
            dying: Vec::new(),
            flash: None,
            search: None,
            pending_rename: None,
            selected: Vec::new(),
            anchor: None,
            sizing: Sizing::default(),
            panes: Vec::new(),
            over_pane: None,
            groups: Vec::new(),
            generation: self.s.generation,
        });
        self.s.last_tab = Some(id);
        self.reveal_tab(id);
        self.out.push(Effect::ListDir(dir.clone()));
        // A search kept on the panel opens searched: the words stand in the field, and
        // what they find is on its way.
        if let Some(query) = kept {
            self.with_open(|open| open.search = Some(Search { query: query.clone(), pending: true, ..Search::default() }));
            self.out.push(Effect::PrepareSearch(dir.clone()));
            self.out.push(Effect::Search { dir, query });
        }
    }

    /// Scrolls the strip just far enough to bring the whole tab into view.
    fn reveal_tab(&mut self, id: TabId) {
        let layout = view::panel::layout(self.s, self.measure);
        let Some(tab) = layout.tabs.iter().find(|t| t.id == id) else { return };
        let (start, end) = (tab.start, tab.start + tab.len);
        let scroll = self.s.strip_scroll;
        let target = if start < scroll {
            start - 8.0
        } else if end > scroll + layout.scroll.page {
            end - layout.scroll.page + 8.0
        } else {
            scroll
        };
        self.s.strip_scroll = clamp_scroll(target, layout.scroll);
    }

    fn page_strip(&mut self, direction: f32) {
        let info = view::panel::layout(self.s, self.measure).scroll;
        self.s.strip_scroll = clamp_scroll(self.s.strip_scroll + direction * 0.7 * info.page, info);
    }

    fn shift_tab(&mut self, id: TabId, by: i8) {
        let count = self.s.on_panel().count();
        let Some(at) = self.s.on_panel().position(|f| f.id == id) else { return };
        let Some(to) = at.checked_add_signed(isize::from(by)).filter(|to| *to < count) else { return };
        self.place_pinned(id, to);
        self.quiet();
        self.save();
        self.keep();
    }

    /// Moves a folder so that it is the `index`-th of those the panel shows. Folders the
    /// panel does not show keep their places among the rest.
    fn place_pinned(&mut self, id: TabId, index: usize) {
        let folders = &mut self.s.folders;
        let shown = |f: &Folder| f.pinned && !f.missing;
        let Some(from) = folders.iter().position(|f| f.id == id) else { return };
        if folders[..from].iter().filter(|f| shown(f)).count() == index {
            return;
        }
        let folder = folders.remove(from);
        let to = folders.iter().enumerate().filter(|(_, f)| shown(f)).nth(index).map_or(folders.len(), |(at, _)| at);
        folders.insert(to, folder);
    }

    fn toggle_pin(&mut self, id: TabId) {
        match self.s.folder(id).map(|f| f.pinned) {
            Some(true) => self.unpin(id),
            Some(false) => self.pin(id),
            None => {}
        }
    }

    /// Takes a folder off the list altogether. Its directory is not touched.
    fn forget(&mut self, id: TabId) {
        let snapshot = self.s.folders.clone();
        let Some(title) = self.s.folder(id).map(|f| f.title.clone()) else { return };
        if self.s.open.as_ref().is_some_and(|o| o.tab == id) {
            self.close_folder();
        }
        self.s.folders.retain(|f| f.id != id);
        self.toast(fill(self.s.t().toast_forgotten, &[&title]), Some(Undo::Folders(snapshot)));
        self.save();
    }

    fn unpin(&mut self, id: TabId) {
        let snapshot = self.s.folders.clone();
        let Some(folder) = self.s.folder_mut(id) else { return };
        folder.pinned = false;
        let title = folder.title.clone();
        if self.s.open.as_ref().is_some_and(|o| o.tab == id) {
            self.close_folder();
        }
        self.quiet();
        self.toast(fill(self.s.t().toast_unpinned, &[&title]), Some(Undo::Folders(snapshot)));
        self.save();
        self.keep();
    }

    /// A folder returning to the panel goes to its end.
    fn pin(&mut self, id: TabId) {
        let Some(at) = self.s.folders.iter().position(|f| f.id == id) else { return };
        let mut folder = self.s.folders.remove(at);
        folder.pinned = true;
        self.out.push(Effect::CountDir { tab: id, dir: folder.path.clone(), id: folder.dir_id, again: false });
        self.s.folders.push(folder);
        self.quiet();
        self.save();
        self.keep();
    }

    /// Keeps the search on show on the panel: a folder of its own that opens searched
    /// for the same words below the same directory.
    fn pin_search(&mut self) {
        let (Some(dir), Some(open)) = (self.s.open_dir(), &self.s.open) else { return };
        let Some(query) = open.search.as_ref().and_then(|search| clean_title(&search.query)) else { return };
        let t = self.s.t();
        let same =
            |f: &Folder| same_path(&f.path, &dir) && f.query.as_deref().is_some_and(|kept| kept.to_lowercase() == query.to_lowercase());
        if let Some(id) = self.s.folders.iter().find(|f| same(f)).map(|f| f.id) {
            // Kept already: it is put back on the panel if it was taken off.
            self.pin(id);
        } else if self.s.folders.len() >= MAX_FOLDERS {
            return self.alert(t.toast_too_many.to_owned());
        } else {
            let id = TabId(self.s.next_tab);
            self.s.next_tab += 1;
            self.out.push(Effect::CountDir { tab: id, dir: dir.clone(), id: None, again: false });
            self.s.folders.push(Folder {
                id,
                icon: Icon::Search,
                own_icon: true,
                picture: None,
                query: Some(query.clone()),
                path: dir,
                title: query.clone(),
                pinned: true,
                count: None,
                missing: false,
                dir_id: None,
            });
            self.save();
            self.keep();
        }
        self.toast(fill(t.toast_search_pinned, &[&query]), None);
    }

    fn add_folder(&mut self, path: PathBuf, rename: bool) {
        // A search kept of the directory is not the directory.
        let known = self.s.folders.iter().find(|f| same_path(&f.path, &path) && f.query.is_none()).map(|f| f.id);
        let id = if let Some(id) = known {
            self.pin(id);
            id
        } else if !path.is_absolute() {
            return;
        } else if self.s.folders.len() >= MAX_FOLDERS {
            self.alert(self.s.t().toast_too_many.to_owned());
            return;
        } else {
            let id = TabId(self.s.next_tab);
            self.s.next_tab += 1;
            let title = title_from_path(&path);
            self.out.push(Effect::CountDir { tab: id, dir: path.clone(), id: None, again: false });
            self.s.folders.push(Folder {
                id,
                icon: Icon::for_folder_name(&title),
                own_icon: false,
                picture: None,
                query: None,
                path,
                title,
                pinned: true,
                count: None,
                missing: false,
                dir_id: None,
            });
            self.save();
            self.keep();
            id
        };
        self.reveal_tab(id);
        if rename {
            let value = self.s.folder(id).map(|f| f.title.clone()).unwrap_or_default();
            self.s.tab_rename = Some(TabRename { tab: id, value });
        }
    }

    fn new_panel_folder(&mut self) {
        let name = self.s.t().new_folder_name.to_owned();
        self.out.push(Effect::Fs(FsRequest::CreatePanelFolder { name }));
    }

    // ── Carrying a folder to a new place ────────────────────────────────────────

    /// The coordinate that matters to a drag on this surface: folders move along the
    /// panel, and down the list in the settings window.
    fn along(&self, surface: Surface, at: Point) -> f32 {
        if surface == Surface::Settings || self.s.look.position.is_vertical() { at.y } else { at.x }
    }

    fn grab(&mut self, surface: Surface, target: Target, at: Point, rect: Rect) {
        let id = match (surface, target) {
            (Surface::Panel, Target::Tab(id)) if self.s.behavior.drag_reorder => id,
            (Surface::Settings, Target::FolderRow(id)) => id,
            (Surface::Flyout, Target::Item(name)) => return self.carry_out(&name),
            _ => return,
        };
        self.close_folder();
        let (pos, start) = (self.along(surface, at), self.along(surface, Point::new(rect.x, rect.y)));
        self.s.drag = Some(Drag { id, place: surface, at: pos, grab: pos - start });
    }

    /// An entry of the open folder is picked up, to be carried to another folder of the
    /// program, to the desktop, to File Explorer, to whatever takes files in. With it go
    /// the others, when it is one of several that are picked; picked up from outside
    /// them, it goes alone and they are let go, as in File Explorer.
    fn carry_out(&mut self, name: &str) {
        let Some(dir) = self.s.open_dir() else { return };
        let names = self.meant(name);
        let asked = !self.s.takes_drops();
        let Some(open) = self.s.open.as_mut() else { return };
        if asked
            || open.rename.is_some()
            || open.ask.is_some()
            || self.s.moving.is_some()
            || names.iter().any(|name| open.dying.contains(name))
        {
            return;
        }
        if !open.selected.iter().any(|picked| picked == name) {
            (open.selected, open.anchor) = (Vec::new(), None);
        }
        let paths: Vec<PathBuf> = names.iter().map(|name| dir.join(name)).collect();
        self.s.carried = paths.clone();
        self.out.push(Effect::DragOut(paths));
    }

    /// Files came over a place of one of the windows, or over another place of it.
    fn drop_over(&mut self, surface: Surface, on: Option<Target>) {
        self.rest();
        // Held over a folder of the panel that is not open, they open it after a moment:
        // the way into what lies inside it, without letting go.
        let closed = |id: &TabId| self.s.open.as_ref().is_none_or(|open| open.tab != *id);
        let springs = matches!((surface, &on), (Surface::Panel, Some(Target::Tab(id))) if closed(id));
        self.out.push(if springs { Effect::Timer(TimerId::Spring, SPRING_MS) } else { Effect::CancelTimer(TimerId::Spring) });
        self.s.dropping = Some(DropOver { surface, on });
    }

    fn carry(&mut self, at: Point) {
        let Some(place) = self.s.drag.map(|d| d.place) else { return };
        let pos = self.along(place, at);
        let Some(drag) = self.s.drag.as_mut() else { return };
        drag.at = pos;
        self.place_dragged();
        self.scroll_under_drag();
    }

    /// Puts the folder in hand where its middle has got to.
    fn place_dragged(&mut self) {
        let Some(drag) = self.s.drag else { return };
        let slots: Vec<Slot> = match drag.place {
            Surface::Panel => view::panel::slots(self.s, self.measure),
            _ => view::settings::folder_slots(self.s, self.measure),
        };
        let Some(own) = slots.iter().find(|slot| slot.id == drag.id) else { return };
        // It takes the place of whatever its middle has passed.
        let middle = drag.at - drag.grab + own.len / 2.0;
        let index = slots.iter().filter(|slot| slot.id != drag.id && slot.start + slot.len / 2.0 < middle).count();
        self.place_pinned(drag.id, index);
    }

    /// A folder held near an end of what it is dragged along brings that end closer:
    /// the list scrolls a step, the folder takes its new place, and the next step is
    /// due a moment later for as long as it is held there and there is further to go.
    fn scroll_under_drag(&mut self) {
        let Some(drag) = self.s.drag else { return };
        let (start, end) = match drag.place {
            Surface::Settings => view::settings::list_span(self.s, self.measure),
            _ => view::panel::strip_span(self.s, self.measure),
        };
        let step = if drag.at < start + DRAG_SCROLL_EDGE {
            -DRAG_SCROLL_STEP
        } else if drag.at > end - DRAG_SCROLL_EDGE {
            DRAG_SCROLL_STEP
        } else {
            return;
        };
        if self.s.drag_scrolling {
            return;
        }
        let before = (self.s.settings_scroll, self.s.strip_scroll);
        match drag.place {
            Surface::Settings => self.wheel(Surface::Settings, step),
            _ => {
                let info = view::panel::layout(self.s, self.measure).scroll;
                self.s.strip_scroll = clamp_scroll(self.s.strip_scroll + step, info);
            }
        }
        if before != (self.s.settings_scroll, self.s.strip_scroll) {
            self.place_dragged();
            self.s.drag_scrolling = true;
            self.out.push(Effect::Timer(TimerId::DragScroll, DRAG_SCROLL_MS));
        }
    }

    fn release(&mut self) {
        self.s.drag_scrolling = false;
        if self.s.drag.take().is_some() {
            self.save();
            self.keep();
        }
    }

    // ── Inside a folder ─────────────────────────────────────────────────────────

    fn navigate(&mut self, rel: Vec<String>) {
        self.s.preview = None;
        self.s.generation += 1;
        let generation = self.s.generation;
        self.s.menu = None;
        let columns = self.s.behavior.view == ViewMode::Columns;
        self.with_open(|open| {
            // In the view in columns every directory on the way down has a column. One
            // that was on the way before is on it still down to where the two ways
            // part, and keeps what was read for it: nothing blinks that did not change.
            let same = open.rel.iter().zip(&rel).take_while(|(was, is)| was == is).count();
            let mut read: Vec<Pane> = std::mem::take(&mut open.panes);
            read.push(Pane { listing: std::mem::replace(&mut open.listing, Listing::Loading), scroll: open.scroll });
            let mut kept = |level: usize| match read.get_mut(level) {
                Some(pane) if columns && level <= same => std::mem::replace(pane, Pane { listing: Listing::Loading, scroll: 0.0 }),
                _ => Pane { listing: Listing::Loading, scroll: 0.0 },
            };
            let panes = if columns { (0..rel.len()).map(&mut kept).collect() } else { Vec::new() };
            let here = kept(rel.len());
            // Until the new directory is read the window keeps the room it has.
            let expected = read.last().map_or(0, |pane| pane.listing.entries().len()).max(here.listing.entries().len());
            *open = OpenFolder {
                tab: open.tab,
                rel,
                listing: here.listing,
                expected,
                cursor: None,
                pending_cursor: None,
                total: 0,
                scroll: here.scroll,
                rename: None,
                ask: None,
                dying: Vec::new(),
                flash: None,
                search: None,
                pending_rename: None,
                selected: Vec::new(),
                anchor: None,
                sizing: Sizing::default(),
                panes,
                over_pane: None,
                groups: Vec::new(),
                generation,
            };
            open.total = open.listing.entries().len();
        });
        self.refresh();
    }

    /// The view in columns was chosen, or left, for a folder on show: the directories
    /// above the one the window is in get their columns, to be read, or lose them.
    fn set_panes(&mut self) {
        let columns = self.s.behavior.view == ViewMode::Columns;
        self.with_open(|open| {
            let above = if columns { open.rel.len() } else { 0 };
            open.panes = (0..above).map(|_| Pane { listing: Listing::Loading, scroll: 0.0 }).collect();
            open.over_pane = None;
        });
        self.refresh();
    }

    /// The column of a directory above has just been read: it is turned so that the
    /// folder the way down goes through shows in it.
    fn show_the_way(&mut self, level: usize) {
        let Some(l) = view::flyout::layout(self.s, self.measure) else { return };
        let Some(pane) = l.panes.iter().find(|pane| pane.level == level) else { return };
        let (page, most, pitch) = (pane.rect.h, pane.scroll.max, l.pitch);
        self.with_open(|open| {
            let through =
                open.rel.get(level).and_then(|name| open.panes[level].listing.entries().iter().position(|entry| &entry.name == name));
            if let Some(index) = through {
                let top = index as f32 * pitch;
                open.panes[level].scroll = (top - (page - pitch) / 2.0).clamp(0.0, most);
            }
        });
    }

    /// A click on an entry in the column of a directory above: a folder becomes the
    /// directory the window is in, and what lay below its column is gone; a file is
    /// opened.
    fn click_pane_item(&mut self, level: usize, name: &str) {
        let Some(open) = &self.s.open else { return };
        let Some(entry) = open.panes.get(level).and_then(|pane| pane.listing.entries().iter().find(|entry| entry.name == name)) else {
            return;
        };
        if entry.is_dir() {
            let mut rel = open.rel[..level].to_vec();
            rel.push(name.to_owned());
            self.navigate(rel);
        } else if self.s.moving.is_none()
            && let Some(dir) = self.s.dir_at(level)
        {
            self.out.push(Effect::Open(dir.join(name)));
            self.close_folder();
        }
    }

    fn go_to_depth(&mut self, depth: usize) {
        let Some(open) = &self.s.open else { return };
        if depth < open.rel.len() {
            self.navigate(open.rel[..depth].to_vec());
        }
    }

    fn entry(&self, name: &str) -> Option<&Entry> {
        self.s.open.as_ref()?.shown().iter().find(|e| e.name == name)
    }

    fn activate_item(&mut self, name: &str) {
        let (Some(dir), Some(is_dir)) = (self.s.open_dir(), self.entry(name).map(Entry::is_dir)) else { return };
        let carried = self.s.moving.as_ref();
        if is_dir {
            // A folder cannot be entered while it is one of the things being moved.
            let itself = carried.is_some_and(|m| m.names.iter().any(|n| n == name) && move_block(m, &dir) == Some(MoveBlock::AlreadyHere));
            if !itself {
                let mut rel = self.s.open.as_ref().map(|o| o.rel.clone()).unwrap_or_default();
                // A folder a search found may lie several levels down.
                rel.extend(name.split('\\').map(str::to_owned));
                self.navigate(rel);
            }
        } else if carried.is_none() {
            self.out.push(Effect::Open(dir.join(name)));
            self.close_folder();
        }
    }

    fn new_folder(&mut self) {
        let Some(dir) = self.s.open_dir() else { return };
        let Some(Listing::Ready(entries)) = self.s.open.as_ref().map(|o| &o.listing) else { return };
        let name = unique_name(self.s.t().new_folder_name, |n| entries.iter().any(|e| same_name(&e.name, n)));
        self.quiet();
        // The new folder appears in the folder itself, not among what a search found.
        self.end_search();
        self.with_open(|open| open.scroll = 0.0);
        self.out.push(Effect::Fs(FsRequest::MakeDir { dir, name }));
    }

    fn move_here(&mut self) {
        let (Some(moving), Some(dir)) = (self.s.moving.as_ref(), self.s.open_dir()) else { return };
        if move_block(moving, &dir).is_none() {
            let moves = moving.names.iter().map(|name| (moving.dir.join(name), dir.clone())).collect();
            self.out.push(Effect::Fs(FsRequest::Move { moves, undo: false }));
        }
    }

    /// A click on an entry opens it. With Ctrl it picks the entry out, or lets it go;
    /// with Shift it picks every entry from the one picked last to this one.
    fn click_item(&mut self, name: &str, mods: Mods) {
        if !(mods.ctrl || mods.shift) || self.s.moving.is_some() {
            self.with_open(|open| (open.selected, open.anchor) = (Vec::new(), None));
            return self.activate_item(name);
        }
        let Some(open) = &mut self.s.open else { return };
        let Some(at) = open.shown().iter().position(|entry| entry.name == name) else { return };
        if mods.shift {
            let from = open.anchor.or(open.cursor).unwrap_or(at).min(open.shown().len() - 1);
            let run: Vec<String> = open.shown()[from.min(at)..=from.max(at)].iter().map(|entry| entry.name.clone()).collect();
            if !mods.ctrl {
                open.selected.clear();
            }
            for name in run {
                if !open.selected.contains(&name) {
                    open.selected.push(name);
                }
            }
            open.anchor = Some(from);
        } else {
            match open.selected.iter().position(|picked| picked == name) {
                Some(index) => drop(open.selected.remove(index)),
                None => open.selected.push(name.to_owned()),
            }
            open.anchor = Some(at);
        }
        open.cursor = Some(at);
    }

    /// The entries an action on `name` is meant for: everything picked, when `name` is
    /// one of several picked, in the order it stands in the window; otherwise `name` alone.
    fn meant(&self, name: &str) -> Vec<String> {
        match &self.s.open {
            Some(open) if open.selected.len() > 1 && open.selected.iter().any(|picked| picked == name) => {
                open.shown().iter().filter(|entry| open.selected.contains(&entry.name)).map(|entry| entry.name.clone()).collect()
            }
            _ => vec![name.to_owned()],
        }
    }

    /// A menu asked for on an entry that is not among the picked ones is about that
    /// entry alone: the others are let go, as in File Explorer.
    fn menu_is_for(&mut self, name: &str) {
        self.with_open(|open| {
            if !open.selected.iter().any(|picked| picked == name) {
                (open.selected, open.anchor) = (Vec::new(), None);
            }
        });
    }

    fn ask_delete(&mut self, names: Vec<String>) {
        if self.s.behavior.confirm_delete {
            self.with_open(|open| open.ask = Some(Ask { names, dont_ask: false }));
        } else {
            self.begin_delete(names);
        }
    }

    fn confirm_delete(&mut self) {
        let Some(ask) = self.s.open.as_mut().and_then(|o| o.ask.take()) else { return };
        if ask.dont_ask {
            self.s.behavior.confirm_delete = false;
            self.save();
        }
        self.begin_delete(ask.names);
    }

    fn begin_delete(&mut self, names: Vec<String>) {
        self.with_open(|open| (open.selected, open.anchor) = (Vec::new(), None));
        if self.s.behavior.motion {
            self.with_open(|open| open.dying = names);
            self.out.push(Effect::Timer(TimerId::Die, DIE_MS));
        } else {
            self.recycle_items(&names);
        }
    }

    fn recycle_items(&mut self, names: &[String]) {
        let Some(dir) = self.s.open_dir() else { return };
        let paths: Vec<PathBuf> = names.iter().filter(|name| self.entry(name).is_some()).map(|name| dir.join(name)).collect();
        if !paths.is_empty() {
            self.out.push(Effect::Fs(FsRequest::Recycle { paths }));
        }
    }

    // ── Results from the outside world ──────────────────────────────────────────

    fn listed(&mut self, dir: &Path, result: Result<Vec<Entry>, Failure>, total: usize) {
        if result.is_ok() {
            for folder in self.s.folders.iter_mut().filter(|f| same_path(&f.path, dir)) {
                folder.count = Some(total);
            }
        }
        let order = self.s.behavior.order();
        // An answer for the column of a directory above the one the window is in.
        let above = self.s.open.as_ref().map_or(0, |open| open.panes.len());
        if let Some(level) = (0..above).find(|level| self.s.dir_at(*level).as_deref() == Some(dir)) {
            let listing = match result {
                Ok(mut entries) => {
                    sort_entries(&mut entries, order);
                    Listing::Ready(entries)
                }
                Err(failure) => Listing::Failed(failure),
            };
            let first = self.s.open.as_ref().is_some_and(|open| matches!(open.panes[level].listing, Listing::Loading));
            self.with_open(|open| open.panes[level].listing = listing);
            if first {
                self.show_the_way(level);
            }
            return;
        }
        if self.s.open_dir().as_deref() != Some(dir) {
            return; // An answer for a directory the window has already left.
        }
        let mosaic = self.s.behavior.view == ViewMode::Mosaic;
        self.with_open(|open| {
            open.dying.clear();
            open.total = total;
            match result {
                Ok(mut entries) => {
                    sort_entries(&mut entries, order);
                    // The keyboard stays on an entry that is still there, or goes to the
                    // one it was sent to.
                    let sent_to = open.pending_cursor.take().and_then(|name| entries.iter().position(|e| e.name == name));
                    open.cursor = sent_to.or(open.cursor.filter(|_| !entries.is_empty()).map(|at| at.min(entries.len() - 1)));
                    let wanted = open.pending_rename.take();
                    if let Some(name) = wanted.filter(|n| entries.iter().any(|e| &e.name == n)) {
                        open.rename = Some(Rename { value: name.clone(), name, error: false });
                    }
                    // What is picked stays picked for as long as it is there.
                    open.selected.retain(|name| entries.iter().any(|e| &e.name == name));
                    open.anchor = open.anchor.filter(|at| *at < entries.len());
                    if mosaic {
                        // A picture that has not changed keeps the size read for it.
                        keep_sizes(open.listing.entries(), &mut entries);
                    }
                    open.sizing.upto = 0;
                    open.listing = Listing::Ready(entries);
                }
                Err(failure) => open.listing = Listing::Failed(failure),
            }
        });
        self.shape_entries();
        self.regroup();
        let info = view::flyout::scroll_info(self.s, self.measure);
        self.with_open(|open| open.scroll = clamp_scroll(open.scroll, info));
    }

    /// Works out afresh the groups that what the folder window shows stands in. Called
    /// whenever its entries or their order change.
    fn regroup(&mut self) {
        let order = self.s.behavior.order();
        self.with_open(|open| {
            open.groups = group_entries(open.listing.entries(), order);
            if let Some(search) = &mut open.search {
                search.groups = search.found.as_deref().map_or_else(Vec::new, |found| group_entries(found, order));
            }
        });
    }

    /// Puts what the folder window shows in the order of the settings as they are now.
    fn resort(&mut self) {
        let order = self.s.behavior.order();
        self.with_open(|open| {
            if let Listing::Ready(entries) = &mut open.listing {
                sort_entries(entries, order);
            }
            if let Some(found) = open.search.as_mut().and_then(|s| s.found.as_mut()) {
                sort_entries(found, order);
            }
        });
        self.regroup();
    }

    /// In the wall of pictures every entry on show carries the shape of its tile: its
    /// picture's own, or one plain shape for all where no pictures are shown.
    fn shape_entries(&mut self) {
        if self.s.behavior.view == ViewMode::Mosaic {
            let pictured = self.s.behavior.thumbnails;
            let shape = |entry: &Entry| if pictured { entry.shape() } else { SHAPE_PLAIN };
            self.with_open(|open| open.shown_mut().iter_mut().for_each(|entry| entry.wall = shape(entry)));
        }
    }

    /// Ctrl with the wheel over a folder window brings what it shows closer, or sets it
    /// further off: a column fewer or more in the wall of pictures, larger or smaller
    /// icons, lines further apart or closer together.
    fn zoom(&mut self, closer: bool) {
        if self.s.open.is_none() {
            return;
        }
        let (b, by) = (&self.s.behavior, if closer { 1 } else { -1 });
        match b.view {
            ViewMode::Mosaic => {
                let columns = MosaicColumns::new(i64::from(b.mosaic_columns.get()) - by);
                self.resize_entries(|b| b.mosaic_columns = columns);
            }
            ViewMode::Icons => {
                let size = IconSize::new(i64::from(b.icon_size.get()) + by * i64::from(ICON_STEP));
                self.resize_entries(|b| b.icon_size = size);
            }
            ViewMode::List | ViewMode::Details | ViewMode::Columns => {
                let at = Density::ALL.iter().position(|density| *density == b.density).unwrap_or(1) as i64;
                let density = Density::ALL[(at + by).clamp(0, 2) as usize];
                self.resize_entries(|b| b.density = density);
            }
        }
    }

    /// Changes how large the entries of the folder window are drawn. What was at the
    /// top of the window stays there.
    fn resize_entries(&mut self, change: impl FnOnce(&mut Behavior)) {
        let before = self.s.behavior.clone();
        let held = self.tile_at_the_top();
        change(&mut self.s.behavior);
        if self.s.behavior == before {
            return;
        }
        self.hold_at_the_top(held);
        self.save();
    }

    /// Puts the tile the window was held by back where it was, now that what is shown
    /// has changed its size, and keeps the scroll within what there is.
    fn hold_at_the_top(&mut self, held: Option<(usize, f32)>) {
        if let Some((index, below_top)) = held
            && let Some(l) = view::flyout::layout(self.s, self.measure)
        {
            let scroll = (l.start_of(index) - below_top).clamp(0.0, l.scroll.max);
            self.with_open(|open| open.scroll = scroll);
        }
        let info = view::flyout::scroll_info(self.s, self.measure);
        self.with_open(|open| open.scroll = clamp_scroll(open.scroll, info));
    }

    /// The wall of pictures needs the size of every picture in it. The sizes are read
    /// from the heads of the files, away from the interface, a batch at a time from the
    /// top down: the next batch is asked for when the last has been answered. Called
    /// after every change; it costs nothing once all sizes are in.
    fn ask_for_sizes(&mut self) {
        if self.s.behavior.view != ViewMode::Mosaic || !self.s.behavior.thumbnails {
            return;
        }
        let Some(dir) = self.s.open_dir() else { return };
        let Some(open) = self.s.open.as_mut() else { return };
        let on_show = (open.searched(), open.shown().len());
        if open.sizing.of != on_show {
            (open.sizing.of, open.sizing.upto) = (on_show, 0);
        }
        if open.sizing.asked {
            return;
        }
        let shown = open.shown();
        let upto = shown[open.sizing.upto.min(shown.len())..]
            .iter()
            .position(Entry::awaits_its_size)
            .map_or(shown.len(), |more| open.sizing.upto + more);
        let unread = shown[upto..].iter().filter(|entry| entry.awaits_its_size());
        let wanted: Vec<(String, u32)> = unread.take(SIZES_AT_ONCE).map(|entry| (entry.name.clone(), entry.attributes)).collect();
        open.sizing.upto = upto;
        if !wanted.is_empty() {
            open.sizing.asked = true;
            self.out.push(Effect::ReadSizes { dir, wanted });
        }
    }

    /// A batch of sizes has been read. The tiles of those pictures take their true
    /// shape, and what was at the top of the window stays there: tiles above it that
    /// grow or shrink push the wall down or pull it up, and the window follows.
    fn sized(&mut self, dir: &Path, sizes: Vec<(String, (u32, u32))>) {
        if self.s.open_dir().as_deref() != Some(dir) {
            return; // An answer for a directory the window has already left.
        }
        let held = self.tile_at_the_top();
        self.with_open(|open| {
            open.sizing.asked = false;
            // The answers come in the order they were asked in, which is the order of
            // the entries: one walk through both. What has been put in another order
            // since is found by its name.
            let mut answers = sizes.into_iter().peekable();
            for entry in open.shown_mut().iter_mut() {
                if answers.peek().is_some_and(|(name, _)| *name == entry.name) {
                    let size = answers.next().map_or(NO_SIZE, |(_, size)| size);
                    entry.pixels = if size.0 > 0 && size.1 > 0 { size } else { NO_SIZE };
                }
            }
            let rest: std::collections::HashMap<String, (u32, u32)> = answers.collect();
            if !rest.is_empty() {
                for entry in open.shown_mut().iter_mut().filter(|entry| entry.awaits_its_size()) {
                    if let Some(size) = rest.get(&entry.name) {
                        entry.pixels = if size.0 > 0 && size.1 > 0 { *size } else { NO_SIZE };
                    }
                }
            }
        });
        self.shape_entries();
        self.regroup();
        self.hold_at_the_top(held);
    }

    /// The tile a scrolled window is held by while what it shows changes: the first that
    /// begins in view, and how far below the top of what shows it begins. A tile that
    /// begins above and only reaches in would do worse: growing, it would push what is
    /// looked at down.
    fn tile_at_the_top(&self) -> Option<(usize, f32)> {
        let open = self.s.open.as_ref().filter(|open| open.scroll > 0.0)?;
        let l = view::flyout::layout(self.s, self.measure)?;
        let scroll = open.scroll.clamp(0.0, l.scroll.max);
        let Some(wall) = l.wall.as_ref() else {
            // In rows and in lines the first that begins in view is told by counting.
            let index = l.first_in_view(scroll, open.shown().len());
            return Some((index, l.start_of(index) - scroll));
        };
        let begins_in_view = wall.first_from(scroll).filter(|at| wall.placed[*at].top < scroll + l.grid.h);
        let index = begins_in_view.or_else(|| wall.near(scroll, scroll + 1.0).find(|at| wall.placed[*at].bottom() > scroll))?;
        Some((index, wall.placed[index].top - scroll))
    }

    fn fs_done(&mut self, result: Result<FsOutcome, Failure>) {
        let t = self.s.t();
        match result {
            Err(failure) => {
                self.s.forget_when_recycled = None;
                self.with_open(|open| open.dying.clear());
                self.alert(failure.text(t));
            }
            Ok(FsOutcome::Renamed { name }) => self.with_open(|open| open.flash = Some(name)),
            Ok(FsOutcome::MadeDir { name }) => self.with_open(|open| {
                open.pending_rename = Some(name.clone());
                open.flash = Some(name);
            }),
            Ok(FsOutcome::Moved { moved, undo }) => {
                self.s.moving = None;
                let first = moved.first().map(|(_, to)| file_name(to));
                self.with_open(|open| open.flash = first);
                if let (false, Some((from, to))) = (undo, moved.first())
                    && let Some(to_dir) = to.parent()
                {
                    let place = self.s.folders.iter().find(|f| same_path(&f.path, to_dir));
                    let place = place.map_or_else(|| file_name(to_dir), |f| f.title.clone());
                    let text = match moved.len() {
                        1 => fill(t.toast_moved, &[&file_name(from), &place]),
                        many => fill(t.toast_moved_many, &[&self.s.lang().objects(many), &place]),
                    };
                    let back = |(from, to): &(PathBuf, PathBuf)| Some((to.clone(), from.parent()?.to_path_buf()));
                    self.toast(text, Some(Undo::MoveBack { moves: moved.iter().filter_map(back).collect() }));
                }
                self.count_all();
            }
            // The Recycle Bin is where they can be brought back from.
            Ok(FsOutcome::Recycled { names }) => {
                // A folder deleted from the list of folders leaves the list with it.
                if let Some(id) = self.s.forget_when_recycled.take() {
                    self.s.folders.retain(|f| f.id != id);
                    self.save();
                }
                let text = match names.as_slice() {
                    [name] => fill(t.toast_trashed, &[name]),
                    many => fill(t.toast_trashed_many, &[&self.s.lang().objects(many.len())]),
                };
                self.toast(text, None);
                self.count_all();
            }
            Ok(FsOutcome::PanelFolderCreated { path }) => self.add_folder(path, true),
        }
        self.refresh();
    }

    fn undo(&mut self) {
        let Some(Toast { undo: Some(undo), .. }) = self.s.toast.take() else { return };
        self.out.push(Effect::CancelTimer(TimerId::Toast));
        match undo {
            Undo::MoveBack { moves } => self.out.push(Effect::Fs(FsRequest::Move { moves, undo: true })),
            Undo::Folders(folders) => {
                self.s.folders = folders;
                self.count_all();
                self.save();
            }
            Undo::Settings(before) => {
                (self.s.look, self.s.behavior) = *before;
                self.save();
            }
            Undo::Import(before) => self.adopt(*before),
        }
    }

    /// Replaces every setting and the folder list with those of `cfg`.
    fn adopt(&mut self, cfg: Config) {
        // Folders get new identities: nothing that names an old one may stay open.
        self.close_folder();
        self.s.drag = None;
        let folders = folders_from_config(&cfg.folders);
        self.s.next_tab = folders.len() as u32;
        self.s.folders = folders;
        self.s.icon_choices = cfg.icons.into_iter().filter(|c| c.path.is_absolute()).take(MAX_ICON_CHOICES).collect();
        self.s.icon_choices.iter_mut().for_each(|choice| choice.picture = choice.picture.take().filter(|name| is_picture_name(name)));
        (self.s.language, self.s.look, self.s.behavior) = (cfg.language, cfg.look, cfg.behavior);
        self.s.rename_starter_folders();
        // Settings from another machine may name a font that has to be fetched here.
        self.s.font_asked = false;
        self.want_font();
        self.s.strip_scroll = 0.0;
        self.count_all();
        self.save();
    }

    // ── Typing ──────────────────────────────────────────────────────────────────

    /// The settings name a family that was fetched from Google Fonts and is not here:
    /// settings brought from another machine. It is fetched again, once.
    fn want_font(&mut self) {
        let look = &self.s.look;
        let missing = look.google_font.as_ref().filter(|name| look.google_fonts && !self.s.fonts_fetched.contains(name)).cloned();
        if let Some(family) = missing.filter(|_| !self.s.font_busy && !self.s.font_asked) {
            (self.s.font_busy, self.s.font_asked) = (true, true);
            self.out.push(Effect::FetchFont(family));
        }
    }

    /// What is typed into the field for a Google Fonts link; Enter sends for the font.
    fn edit_font_link(&mut self, msg: EditMsg) {
        let Some(Menu { kind: MenuKind::FontLink { typing }, .. }) = &mut self.s.menu else { return };
        match msg {
            EditMsg::Changed(text) => *typing = text.chars().take(MAX_LINK_CHARS).collect(),
            EditMsg::Commit => {
                let wanted = typing.trim().to_owned();
                self.s.menu = None;
                if !wanted.is_empty() {
                    self.s.font_busy = true;
                    self.out.push(Effect::FetchFont(wanted));
                }
            }
            EditMsg::Cancel | EditMsg::Blur => self.s.menu = None,
        }
    }

    fn edit(&mut self, msg: EditMsg) {
        if matches!(&self.s.menu, Some(Menu { kind: MenuKind::FontLink { .. }, .. })) {
            return self.edit_font_link(msg);
        }
        if matches!(&self.s.menu, Some(Menu { kind: MenuKind::Colors { typing: Some(_), .. }, .. })) {
            self.edit_color(msg);
        } else if self.s.tab_rename.is_some() {
            self.edit_tab(msg);
        } else if self.s.open.as_ref().is_some_and(|o| o.rename.is_none() && o.search.as_ref().is_some_and(|s| s.typing)) {
            self.edit_search(msg);
        } else {
            self.edit_item(msg);
        }
    }

    /// The colour follows the typing as soon as what is typed is a colour.
    fn edit_color(&mut self, msg: EditMsg) {
        let Some(Menu { kind: MenuKind::Colors { typing, .. }, .. }) = &mut self.s.menu else { return };
        let color = match msg {
            EditMsg::Changed(text) => {
                let color = parse_color(&text);
                *typing = Some(text);
                color
            }
            // Enter leaves the field only once it holds a colour.
            EditMsg::Commit => typing.as_deref().and_then(parse_color).inspect(|_| *typing = None),
            EditMsg::Cancel | EditMsg::Blur => {
                *typing = None;
                None
            }
        };
        if let Some(color) = color {
            self.tune(|hsv| *hsv = Hsv::of(color));
        }
    }

    // ── Searching and sorting ───────────────────────────────────────────────────

    fn edit_search(&mut self, msg: EditMsg) {
        let Some(search) = self.s.open.as_mut().and_then(|o| o.search.as_mut()) else { return };
        match msg {
            EditMsg::Changed(text) => {
                let query: String = text.chars().filter(|c| !c.is_control()).take(MAX_QUERY_CHARS).collect();
                if query != search.query {
                    // What was found belonged to the old words. It stays on show until
                    // the new ones are answered; with no words left there is nothing to
                    // wait for, and nothing of it to show.
                    if let Some(found) = &search.found {
                        search.keep = found.len();
                    }
                    search.query = query;
                    search.pending = !search.query.trim().is_empty();
                    if !search.pending {
                        (search.found, search.groups) = (None, Vec::new());
                    }
                    self.with_open(|open| (open.scroll, open.cursor) = (0.0, None));
                    self.out.push(Effect::Timer(TimerId::Search, SEARCH_PAUSE_MS));
                }
            }
            EditMsg::Cancel => self.end_search(),
            EditMsg::Commit if search.query.trim().is_empty() => self.end_search(),
            // The field closes; what was found stays until the search is cleared. An
            // empty search stays too for the moment: the field loses the keyboard to the
            // very click that may be meant for the cross beside it, and that click must
            // still find the cross there.
            EditMsg::Commit | EditMsg::Blur => search.typing = false,
        }
    }

    /// Typing has paused: look for what the field holds now.
    fn search_now(&mut self) {
        let (Some(dir), Some(open)) = (self.s.open_dir(), &self.s.open) else { return };
        let query = open.search.as_ref().map(|s| s.query.trim().to_owned()).unwrap_or_default();
        if !query.is_empty() {
            self.out.push(Effect::Search { dir, query });
        }
    }

    fn end_search(&mut self) {
        if self.s.open.as_mut().and_then(|o| o.search.take()).is_some() {
            self.with_open(|open| (open.scroll, open.cursor, open.selected, open.anchor) = (0.0, None, Vec::new(), None));
            self.out.push(Effect::CancelTimer(TimerId::Search));
        }
    }

    fn found(&mut self, dir: &Path, query: &str, mut entries: Vec<Entry>) {
        if self.s.open_dir().as_deref() != Some(dir) {
            return;
        }
        let order = self.s.behavior.order();
        // An answer to words that have since been changed is not an answer.
        if let Some(search) = self.s.open.as_mut().and_then(|o| o.search.as_mut()).filter(|s| s.query.trim() == query) {
            sort_entries(&mut entries, order);
            (search.found, search.pending) = (Some(entries), false);
            // What was picked among other entries is not among these.
            self.with_open(|open| (open.selected, open.anchor, open.sizing.upto) = (Vec::new(), None, 0));
            self.shape_entries();
            self.regroup();
        }
    }

    fn sort_by(&mut self, by: SortBy, descending: bool) {
        (self.s.behavior.sort, self.s.behavior.sort_desc) = (by, descending);
        self.reorder();
    }

    /// The order of folder windows has been changed: what is on show is put in it, and
    /// the change is kept.
    fn reorder(&mut self) {
        let order = self.s.behavior.order();
        // A folder too long to be shown whole is read again: its first entries in the new
        // order are not those it was cut down to in the old one.
        // So is any folder when the order needs what a listing does not carry.
        let cut_short = self.s.open.as_ref().is_some_and(|open| match &open.listing {
            Listing::Ready(entries) => open.total > entries.len() || order.reads_files(),
            Listing::Loading => true,
            Listing::Failed(_) => false,
        });
        if let Some(dir) = self.s.open_dir().filter(|_| cut_short) {
            self.out.push(Effect::ListDir(dir));
        }
        self.resort();
        self.with_open(|open| (open.scroll, open.cursor) = (0.0, None));
        self.save();
    }

    fn edit_tab(&mut self, msg: EditMsg) {
        let Some(rename) = &mut self.s.tab_rename else { return };
        match msg {
            EditMsg::Changed(value) => rename.value = value,
            EditMsg::Cancel => self.s.tab_rename = None,
            EditMsg::Commit | EditMsg::Blur => {
                let (tab, title) = (rename.tab, clean_title(&rename.value));
                self.s.tab_rename = None;
                let Some((folder, title)) = self.s.folder_mut(tab).zip(title) else { return };
                if folder.title != title {
                    // An icon nobody chose follows the name.
                    if !folder.own_icon {
                        folder.icon = Icon::for_folder_name(&title);
                    }
                    folder.title = title;
                    self.save();
                    self.keep();
                }
            }
        }
    }

    fn edit_item(&mut self, msg: EditMsg) {
        let dir = self.s.open_dir();
        let Some(open) = &mut self.s.open else { return };
        let Some(rename) = &mut open.rename else { return };
        let on_blur = msg == EditMsg::Blur;
        match msg {
            EditMsg::Changed(value) => {
                rename.value = value;
                rename.error = false;
            }
            EditMsg::Cancel => open.rename = None,
            EditMsg::Commit | EditMsg::Blur => {
                let old = rename.name.clone();
                match ItemName::parse(&rename.value) {
                    // Nothing typed, or an invalid name abandoned by clicking away: no change.
                    Err(crate::names::NameError::Empty) => open.rename = None,
                    Err(_) if on_blur => open.rename = None,
                    Err(_) => rename.error = true,
                    Ok(name) if name.as_str() == old => open.rename = None,
                    Ok(name) => {
                        let others = open.listing.entries();
                        let to = unique_name(name.as_str(), |n| others.iter().any(|e| e.name != old && same_name(&e.name, n)));
                        open.rename = None;
                        if let Some(dir) = dir {
                            self.out.push(Effect::Fs(FsRequest::Rename { dir, from: old, to }));
                        }
                    }
                }
            }
        }
    }

    // ── Menus ───────────────────────────────────────────────────────────────────

    fn pick(&mut self, index: usize) {
        let Some(item) = menu_items(self.s).into_iter().nth(index).filter(|i| i.enabled) else { return };
        let anchor = self.s.menu.take().map(|m| m.anchor);
        // Some choices open another menu where this one was.
        let follow_with = |cx: &mut Self, kind: MenuKind| cx.s.menu = anchor.map(|anchor| Menu { kind, anchor, scroll: 0.0, cursor: None });
        match item.action {
            MenuAction::OpenTab(id) => self.open_tab(id),
            MenuAction::RenameTab(id) => {
                let value = self.s.folder(id).map(|f| f.title.clone()).unwrap_or_default();
                self.quiet();
                self.reveal_tab(id);
                self.s.tab_rename = Some(TabRename { tab: id, value });
            }
            MenuAction::ShiftTab(id, by) => self.shift_tab(id, by),
            MenuAction::UnpinTab(id) => self.unpin(id),
            MenuAction::ForgetTab(id) => self.forget(id),
            // The desktop, the libraries and what they lie in are Windows' to keep.
            MenuAction::DeleteTab(id) if self.s.folder(id).is_some_and(|f| self.s.holds_system_folder(&f.path)) => {
                self.alert(self.s.t().err_system_folder.to_owned());
            }
            // A search kept on the panel has no directory of its own to delete.
            MenuAction::DeleteTab(id) if self.s.folder(id).is_some_and(|f| f.query.is_some()) => {}
            MenuAction::DeleteTab(id) => self.ask(Confirm::DeleteFolder(id)),
            MenuAction::PinTab(id) => self.pin(id),
            MenuAction::ChooseIcon(what) => follow_with(self, MenuKind::Icons(what)),
            MenuAction::ShowAddMenu => follow_with(self, MenuKind::AddFolder),
            MenuAction::PickFolder => self.out.push(Effect::PickFolder),
            MenuAction::NewPanelFolder => self.new_panel_folder(),
            MenuAction::OpenSettings(tab) => {
                self.s.settings = None;
                self.toggle_settings(tab);
            }
            MenuAction::ToggleStretch => self.flip_behavior(|b| b.stretch = !b.stretch),
            MenuAction::ToggleNames => self.flip_behavior(|b| b.names = !b.names),
            MenuAction::ToggleAutoHide => self.flip_behavior(|b| b.auto_hide = !b.auto_hide),
            MenuAction::GoCrumb(depth) => self.go_to_depth(depth),
            MenuAction::OpenItem(name) => self.activate_item(&name),
            MenuAction::Preview(name) => {
                // The keyboard goes to the entry looked at: the arrows go on from it.
                let at = self.s.open.as_ref().and_then(|open| open.shown().iter().position(|entry| entry.name == name));
                self.with_open(|open| open.cursor = at.or(open.cursor));
                self.look_at(Some(name));
            }
            MenuAction::RenameItem(name) => {
                self.with_open(|open| open.rename = Some(Rename { value: name.clone(), name, error: false }));
            }
            MenuAction::MoveItem(name) => {
                if let Some(dir) = self.s.open_dir() {
                    self.s.moving = Some(MoveOp { dir, names: self.meant(&name) });
                    self.with_open(|open| (open.selected, open.anchor) = (Vec::new(), None));
                }
            }
            MenuAction::DeleteItem(name) => self.ask_delete(self.meant(&name)),
            MenuAction::RevealItem(name) => {
                if let Some(dir) = self.s.open_dir() {
                    self.out.push(Effect::Reveal(dir.join(name)));
                }
            }
            MenuAction::Properties(name) => self.properties_of(&name),
            MenuAction::CopyPath(name) => self.copy_path(Some(&name)),
            MenuAction::CopyItem(name) => self.copy_items(self.meant(&name), false),
            MenuAction::CutItem(name) => self.copy_items(self.meant(&name), true),
            MenuAction::Paste => self.paste(),
            MenuAction::NewFolder => self.new_folder(),
            MenuAction::CopyPathHere => self.copy_path(None),
            MenuAction::ExploreHere => {
                if let Some(dir) = self.s.open_dir() {
                    self.out.push(Effect::Open(dir));
                }
            }
            MenuAction::ExploreTab(id) => {
                if let Some(folder) = self.s.folder(id) {
                    self.out.push(Effect::Open(folder.path.clone()));
                }
            }
            // What orders a folder is chosen in one place, a thing after another: the
            // menu stays open until it is put away.
            MenuAction::SortBy(by) => {
                self.sort_by(by, self.s.behavior.sort_desc);
                follow_with(self, MenuKind::Sort);
            }
            MenuAction::SortDescending(descending) => {
                self.sort_by(self.s.behavior.sort, descending);
                follow_with(self, MenuKind::Sort);
            }
            MenuAction::SortFolders(folders) => {
                self.s.behavior.sort_folders = folders;
                self.reorder();
                follow_with(self, MenuKind::Sort);
            }
            MenuAction::GroupBy(group) => {
                self.s.behavior.group = group;
                self.reorder();
                follow_with(self, MenuKind::Sort);
            }
            MenuAction::GroupFolders => {
                self.s.behavior.group_folders = !self.s.behavior.group_folders;
                self.reorder();
                follow_with(self, MenuKind::Sort);
            }
            MenuAction::SetFont(choice) => {
                // One of Windows' own was asked for: the one from Google Fonts steps aside.
                self.s.look.font = choice.and_then(|index| self.s.fonts.get(index).cloned());
                self.s.look.google_fonts = false;
                self.save();
            }
            MenuAction::SetGoogleFont(index) => {
                if let Some(family) = self.s.fonts_fetched.get(index).cloned() {
                    (self.s.look.google_font, self.s.look.google_fonts) = (Some(family), true);
                    self.save();
                }
            }
            MenuAction::SetView(view) => {
                let columns_before = self.s.behavior.view == ViewMode::Columns;
                self.s.behavior.view = view;
                self.with_open(|open| (open.scroll, open.cursor, open.sizing.upto) = (0.0, None, 0));
                self.shape_entries();
                if columns_before != (view == ViewMode::Columns) {
                    // The columns have no groups: what is on show takes the order of
                    // the view it is now shown in.
                    self.resort();
                    self.set_panes();
                }
                self.save();
                // The choice stays open: what sizes the entries of this view is in it.
                follow_with(self, MenuKind::View);
                if let Some(menu) = &mut self.s.menu {
                    menu.cursor = Some(index);
                }
            }
            MenuAction::SetHotkey(keys) => {
                self.s.behavior.hotkey = keys;
                self.save();
            }
            MenuAction::SetLanguage(language) => {
                self.s.language = language;
                self.s.rename_starter_folders();
                self.save();
            }
            MenuAction::ExportSettings => self.out.push(Effect::ExportConfig),
            MenuAction::ImportSettings => self.out.push(Effect::ImportConfig),
            MenuAction::ResetSettings => self.ask(Confirm::Reset),
            MenuAction::Quit => self.ask(Confirm::Quit),
            MenuAction::Nothing => {}
        }
    }

    // ── Icons ───────────────────────────────────────────────────────────────────

    /// Gives a folder a picture of the user's own to wear instead of an icon.
    fn wear_picture(&mut self, what: IconFor, name: String) {
        match what {
            IconFor::Tab(id) => {
                if let Some(folder) = self.s.folder_mut(id) {
                    folder.picture = Some(name);
                }
            }
            IconFor::Path(path) => {
                let choices = &mut self.s.icon_choices;
                choices.retain(|c| !same_path(&c.path, &path));
                choices.push(IconChoice { path, icon: Icon::Dir, picture: Some(name) });
                let excess = choices.len().saturating_sub(MAX_ICON_CHOICES);
                choices.drain(..excess);
            }
        }
        self.save();
        self.keep();
    }

    /// Gives the folder back the icon it had before one was chosen: for a folder on
    /// the panel the one that goes with its name, for a folder inside the plain one.
    fn reset_icon(&mut self) {
        let Some(Menu { kind: MenuKind::Icons(what), .. }) = self.s.menu.take() else { return };
        match what {
            IconFor::Tab(id) => {
                if let Some(folder) = self.s.folder_mut(id) {
                    (folder.icon, folder.own_icon, folder.picture) = (Icon::for_folder_name(&folder.title), false, None);
                }
            }
            IconFor::Path(path) => self.s.icon_choices.retain(|choice| !same_path(&choice.path, &path)),
        }
        self.rest();
        self.save();
        self.keep();
    }

    /// Asks whether one of the user's own pictures is to go. The picker stays open under
    /// the question: it is where the answer will show.
    fn ask_to_delete_picture(&mut self, index: usize) {
        let picking = matches!(self.s.menu, Some(Menu { kind: MenuKind::Icons(_), .. }));
        if picking && index < self.s.pictures.len() {
            self.rest();
            self.s.confirm = Some(Confirm::DeletePicture(index));
        }
    }

    /// Takes one of the user's own pictures away for good. Every folder that wore it
    /// goes back to the icon it had before.
    fn delete_picture(&mut self, index: usize) {
        if index >= self.s.pictures.len() {
            return;
        }
        let name = self.s.pictures.remove(index);
        let worn = |picture: &Option<String>| picture.as_deref() == Some(name.as_str());
        for folder in self.s.folders.iter_mut().filter(|folder| worn(&folder.picture)) {
            folder.picture = None;
        }
        // A folder inside remembers nothing but the picture: without it, it is a plain one.
        self.s.icon_choices.retain(|choice| !worn(&choice.picture));
        self.out.push(Effect::DeletePicture(name));
        self.save();
        self.keep();
    }

    fn choose_icon(&mut self, index: usize) {
        let Some(Menu { kind: MenuKind::Icons(what), .. }) = self.s.menu.take() else { return };
        let Some(icon) = Icon::FOLDER.get(index).copied() else { return };
        match what {
            IconFor::Tab(id) => {
                if let Some(folder) = self.s.folder_mut(id) {
                    (folder.icon, folder.own_icon, folder.picture) = (icon, true, None);
                }
            }
            IconFor::Path(path) => {
                let choices = &mut self.s.icon_choices;
                choices.retain(|c| !same_path(&c.path, &path));
                // The plain folder is what a folder wears anyway: nothing to remember.
                if icon != Icon::Dir {
                    choices.push(IconChoice { path, icon, picture: None });
                }
                let excess = choices.len().saturating_sub(MAX_ICON_CHOICES);
                choices.drain(..excess);
            }
        }
        self.save();
        self.keep();
    }

    /// Moves the marks of the colour picker that is open, and gives what it is picking
    /// a colour for the colour they now stand on.
    fn tune(&mut self, change: impl FnOnce(&mut Hsv)) {
        let Some(Menu { kind: MenuKind::Colors { what, hsv, .. }, .. }) = &mut self.s.menu else { return };
        change(hsv);
        (hsv.h, hsv.s, hsv.v) = (hsv.h.clamp(0.0, 360.0), hsv.s.clamp(0.0, 1.0), hsv.v.clamp(0.0, 1.0));
        let (what, color) = (*what, hsv.color());
        let look = &mut self.s.look;
        match what {
            ColorFor::Icons => look.icon_color = IconColor::Custom(color),
            ColorFor::Tint => look.tint_own = Some(Hex(color)),
            ColorFor::Accent => look.accent_own = Some(Hex(color)),
        }
        self.save();
    }

    /// Opens the picker with its marks on `color`.
    fn pick_from(&mut self, what: ColorFor, color: Rgba, at: Rect) {
        self.open_menu(MenuKind::Colors { what, hsv: Hsv::of(color), typing: None }, Anchor::Under(at));
    }

    /// "Own colour" starts from the colour the icons have now and opens the picker.
    fn choose_icon_color(&mut self, own: bool, at: Rect) {
        if own {
            let now = self.s.palette().icon;
            if self.s.look.icon_color == IconColor::Auto {
                self.s.look.icon_color = IconColor::Custom(now);
                self.save();
            }
            self.pick_from(ColorFor::Icons, now, at);
        } else {
            self.s.look.icon_color = IconColor::Auto;
            self.save();
        }
    }

    // ── Questions ───────────────────────────────────────────────────────────────

    fn ask(&mut self, what: Confirm) {
        self.quiet();
        self.s.confirm = Some(what);
    }

    fn confirmed(&mut self) {
        match self.s.confirm.take() {
            Some(Confirm::Reset) => {
                let before = Box::new((self.s.look.clone(), self.s.behavior.clone()));
                (self.s.look, self.s.behavior) = (Look::default(), Behavior::default());
                self.s.strip_scroll = 0.0;
                self.toast(self.s.t().toast_reset.to_owned(), Some(Undo::Settings(before)));
                self.save();
            }
            Some(Confirm::Quit) => self.out.push(Effect::Quit),
            Some(Confirm::DeleteFolder(id)) => {
                if let Some(path) = self.s.folder(id).map(|f| f.path.clone()) {
                    if self.s.open.as_ref().is_some_and(|open| open.tab == id) {
                        self.close_folder();
                    }
                    self.s.forget_when_recycled = Some(id);
                    self.out.push(Effect::Fs(FsRequest::Recycle { paths: vec![path] }));
                }
            }
            Some(Confirm::DeletePicture(index)) => self.delete_picture(index),
            None => {}
        }
    }

    // ── Settings ────────────────────────────────────────────────────────────────

    fn toggle_settings(&mut self, tab: Option<SettingsTab>) {
        self.quiet();
        if self.s.settings.take().is_none() {
            self.show_settings(tab.unwrap_or(self.s.last_settings_tab));
        }
    }

    fn show_settings(&mut self, tab: SettingsTab) {
        self.s.settings = Some(tab);
        self.s.last_settings_tab = tab;
        self.s.settings_scroll = 0.0;
    }

    /// Hidden entries are shown, or put out of sight again. What is on show and what the
    /// folders of the panel are counted to hold were read by the other rule: both are
    /// read anew, and so is a search under way.
    fn show_hidden(&mut self, shown: bool) {
        self.flip_behavior(|b| b.show_hidden = shown);
        self.refresh();
        self.count_all();
        if self.s.open.as_ref().is_some_and(OpenFolder::searched) {
            self.search_now();
        }
    }

    fn flip_behavior(&mut self, change: impl FnOnce(&mut Behavior)) {
        change(&mut self.s.behavior);
        self.s.strip_scroll = 0.0;
        self.save();
        self.keep();
    }

    fn flip(&mut self, key: SwitchKey) {
        match key {
            SwitchKey::TaskbarAutoHide => {
                let on = !self.s.toggles.taskbar_auto_hide;
                self.s.toggles.taskbar_auto_hide = on;
                self.out.push(Effect::SetTaskbarAutoHide(on));
            }
            SwitchKey::Autostart => {
                let on = !self.s.toggles.autostart;
                self.s.toggles.autostart = on;
                self.out.push(Effect::SetAutostart(on));
            }
            SwitchKey::Names => self.flip_behavior(|b| b.names = !b.names),
            SwitchKey::Wheel => self.flip_behavior(|b| b.wheel = !b.wheel),
            SwitchKey::Arrows => self.flip_behavior(|b| b.arrows = !b.arrows),
            SwitchKey::List => self.flip_behavior(|b| b.list = !b.list),
            SwitchKey::AutoHide => self.flip_behavior(|b| b.auto_hide = !b.auto_hide),
            SwitchKey::DesktopOnly => self.flip_behavior(|b| b.desktop_only = !b.desktop_only),
            SwitchKey::HoverOpen => self.flip_behavior(|b| b.hover_open = !b.hover_open),
            SwitchKey::Motion => self.flip_behavior(|b| b.motion = !b.motion),
            SwitchKey::Gear => self.flip_behavior(|b| b.gear = !b.gear),
            SwitchKey::Counts => self.flip_behavior(|b| b.counts = !b.counts),
            SwitchKey::Toasts => self.flip_behavior(|b| b.toasts = !b.toasts),
            // Off, the interface is written again in what it was written in before.
            SwitchKey::GoogleFonts => {
                let look = &mut self.s.look;
                look.google_fonts = !look.google_fonts && look.google_font.is_some();
                self.save();
            }
            SwitchKey::ViewButton => self.flip_behavior(|b| b.view_button = !b.view_button),
            SwitchKey::SearchButton => self.flip_behavior(|b| b.search_button = !b.search_button),
            SwitchKey::SortButton => self.flip_behavior(|b| b.sort_button = !b.sort_button),
            SwitchKey::NewFolderButton => self.flip_behavior(|b| b.new_folder_button = !b.new_folder_button),
            SwitchKey::MindMonitors => {
                self.flip_behavior(|b| b.mind_monitors = !b.mind_monitors);
                self.leave_closed_edge();
            }
            SwitchKey::ConfirmDelete => self.flip_behavior(|b| b.confirm_delete = !b.confirm_delete),
            SwitchKey::DragReorder => self.flip_behavior(|b| b.drag_reorder = !b.drag_reorder),
            SwitchKey::Tooltips => self.flip_behavior(|b| b.tooltips = !b.tooltips),
            SwitchKey::Shorten => self.flip_behavior(|b| b.shorten = !b.shorten),
            SwitchKey::Hidden => self.show_hidden(!self.s.behavior.show_hidden),
            SwitchKey::Extensions => self.flip_behavior(|b| b.extensions = !b.extensions),
            SwitchKey::Thumbnails => {
                self.flip_behavior(|b| b.thumbnails = !b.thumbnails);
                // A wall of pictures is laid by them; without them it is laid plainly.
                self.with_open(|open| open.sizing.upto = 0);
                self.shape_entries();
            }
            SwitchKey::CheckUpdates => {
                self.flip_behavior(|b| b.check_updates = !b.check_updates);
                self.look_for_update(false);
            }
            SwitchKey::AutoUpdate => {
                self.flip_behavior(|b| b.auto_update = !b.auto_update);
                if let (true, UpdateState::Available(version)) = (self.s.behavior.auto_update, self.s.update.clone()) {
                    self.install(version);
                }
            }
        }
    }

    /// A panel on an edge that another monitor lies beyond moves to one that is free:
    /// the top if it is, else a side. With no free edge it stays where it is.
    fn leave_closed_edge(&mut self) {
        let closed = self.s.closed_edges();
        let free = Position::ALL.into_iter().find(|edge| !closed.has(*edge));
        if let Some(edge) = free.filter(|_| closed.has(self.s.look.position)) {
            self.s.look.position = edge;
            self.s.strip_scroll = 0.0;
            self.save();
        }
    }

    fn choose(&mut self, key: SegKey, index: u8, at: Rect) {
        let closed = self.s.closed_edges();
        let look = &mut self.s.look;
        match (key, index) {
            // Each theme arrives with the glass it was designed for.
            (SegKey::Theme, 0) => *look = Look { theme: Theme::System, ..themed(look, FROSTED) },
            (SegKey::Theme, 1) => *look = Look { theme: Theme::Dark, ..themed(look, MATERIALS[0]) },
            (SegKey::Material, i) => {
                let Some(material) = MATERIALS.get(usize::from(i)) else { return };
                *look = themed(look, *material);
            }
            (SegKey::Position, i) => match Position::ALL.get(usize::from(i)).filter(|edge| !closed.has(**edge)) {
                Some(edge) => look.position = *edge,
                None => return,
            },
            (SegKey::Shape, 0) => look.shape = Shape::Bar,
            (SegKey::Shape, 1) => look.shape = Shape::Island,
            (SegKey::IconColor, 0 | 1) => return self.choose_icon_color(index == 1, at),
            (SegKey::FolderSize, 0 | 1) => self.s.behavior.stretch = index == 1,
            (SegKey::Align, 0) => self.s.behavior.align = Align::Left,
            (SegKey::Align, 1) => self.s.behavior.align = Align::Center,
            (SegKey::Align, 2) => self.s.behavior.align = Align::Right,
            (SegKey::Density, i) => {
                let Some(density) = Density::ALL.get(usize::from(i)).copied() else { return };
                return self.resize_entries(|b| b.density = density);
            }
            _ => return,
        }
        self.s.strip_scroll = 0.0;
        self.save();
    }

    /// One of the colours on offer was chosen; or, past the last of them, a colour of
    /// one's own is wanted: the picker opens on the colour in use, and changes nothing
    /// until it is touched.
    fn swatch(&mut self, key: SwatchKey, index: u8, at: Rect) {
        let index = usize::from(index);
        let look = &mut self.s.look;
        let (tint, accent) =
            (look.tint_own.map_or(look.tint.colors().0, |own| own.0), look.accent_own.map_or(look.accent.color(), |own| own.0));
        match key {
            SwatchKey::Tint => match Tint::ALL.get(index) {
                Some(tint) => (look.tint, look.tint_own) = (*tint, None),
                None => return self.pick_from(ColorFor::Tint, tint, at),
            },
            SwatchKey::Accent => match Accent::ALL.get(index) {
                Some(accent) => (look.accent, look.accent_own) = (*accent, None),
                None => return self.pick_from(ColorFor::Accent, accent, at),
            },
        }
        self.save();
    }

    fn set_range(&mut self, key: RangeKey, fraction: f32) {
        let look = &mut self.s.look;
        match key {
            RangeKey::IconSize => return self.resize_entries(|b| b.icon_size = IconSize::at_fraction(fraction, ICON_STEP)),
            RangeKey::PictureSize => return self.resize_entries(|b| b.mosaic_columns = view::menu::mosaic_columns_at(fraction)),
            RangeKey::Gap => look.gap = Gap::at_fraction(fraction, 2),
            RangeKey::BarOpacity => look.bar_opacity = BarOpacity::at_fraction(fraction, 2),
            RangeKey::WinOpacity => look.win_opacity = WinOpacity::at_fraction(fraction, 2),
            RangeKey::Blur => look.blur = Blur::at_fraction(fraction, 2),
            RangeKey::Radius => look.radius = Radius::at_fraction(fraction, 2),
            RangeKey::BarHeight => look.bar_height = BarHeight::at_fraction(fraction, 4),
            RangeKey::FontSize => look.font_size = FontSize::at_fraction(fraction, 5),
            RangeKey::RevealDelay => self.s.behavior.reveal_delay = RevealDelay::at_fraction(fraction, 2),
            RangeKey::NameLimit => self.s.behavior.name_limit = NameLimit::at_fraction(fraction, 1),
        }
        self.save();
    }

    fn press(&mut self, key: ButtonKey, at: Rect) {
        match key {
            ButtonKey::Language => self.open_menu(MenuKind::Languages, Anchor::Under(at)),
            ButtonKey::Hotkey => self.open_menu(MenuKind::Hotkeys, Anchor::Under(at)),
            ButtonKey::Font => self.open_menu(MenuKind::Fonts, Anchor::Under(at)),
            ButtonKey::GoogleFont if !self.s.fonts_fetched.is_empty() => self.open_menu(MenuKind::GoogleFonts, Anchor::Under(at)),
            ButtonKey::GoogleFont => {}
            // Back to how it was before any font was chosen: the standard one at its
            // usual size, and the one from Google Fonts switched off. The fonts fetched
            // stay to choose from.
            ButtonKey::FontReset => {
                (self.s.look.font, self.s.look.google_fonts, self.s.look.font_size) = (None, false, FontSize::new(100));
                self.rest();
                self.save();
            }
            ButtonKey::FetchFont if !self.s.font_busy => self.open_menu(MenuKind::FontLink { typing: String::new() }, Anchor::Under(at)),
            ButtonKey::FetchFont => {}
            ButtonKey::NewPanelFolder => self.new_panel_folder(),
            ButtonKey::PickFolder => self.out.push(Effect::PickFolder),
            ButtonKey::Website => self.out.push(Effect::OpenWebsite),
            ButtonKey::Update => match self.s.update.clone() {
                UpdateState::Available(version) => {
                    self.s.update_by_hand = true;
                    self.install(version);
                }
                _ => self.look_for_update(true),
            },
        }
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
