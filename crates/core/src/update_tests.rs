//! Behaviour of the reducer, exercised the way the shell drives it: messages in, state
//! and effects out.

use super::*;
use crate::config::{Config, Density, FolderConfig, FolderOrder, GroupBy, Hotkey, ViewMode};
use crate::geom::{Point, Rect, Size};
use crate::i18n::{Lang, Language};
use crate::model::{DirId, EntryKind, GroupKey};
use crate::scene::testing::MonoMeasure;
use crate::scene::{DropInto, HoverKind, Paint};
use crate::state::Shows;
use crate::theme::SystemLook;

/// Drives the reducer and remembers every effect it asked for.
struct App {
    s: AppState,
    effects: Vec<Effect>,
    /// The keys held down with the next click.
    held: Mods,
}

fn dir(name: &str) -> Entry {
    Entry { name: name.into(), kind: EntryKind::Dir, ..Entry::default() }
}

fn file(name: &str) -> Entry {
    Entry { name: name.into(), kind: EntryKind::File, ..Entry::default() }
}

const GAMES: TabId = TabId(0);
const WORK: TabId = TabId(1);

impl App {
    fn with_folders(count: usize) -> Self {
        let names = ["Игры", "Работа", "Медиа"];
        let folders = (0..count)
            .map(|n| {
                let title = names.get(n).map_or_else(|| format!("Папка {n}"), |t| (*t).to_owned());
                FolderConfig { path: format!("C:\\{title}").into(), title, icon: None, pinned: true, id: None, picture: None, query: None }
            })
            .collect();
        let s = AppState::new(Config { folders, ..Config::default() }, Size::new(1440.0, 810.0), Lang::Ru);
        Self { s, effects: Vec::new(), held: Mods::default() }
    }

    fn new() -> Self {
        Self::with_folders(3)
    }

    fn send(&mut self, msg: Msg) -> Vec<Effect> {
        let effects = update(&mut self.s, msg, &MonoMeasure);
        self.effects.extend(effects.iter().cloned());
        effects
    }

    fn pointer(&mut self, kind: PointerKind, target: Target) -> Vec<Effect> {
        let at = Point::new(100.0, 20.0);
        self.send(Msg::Pointer(Pointer { kind, target, at, rect: Rect::new(90.0, 2.0, 44.0, 44.0), mods: self.held }))
    }

    fn click(&mut self, target: Target) -> Vec<Effect> {
        self.pointer(PointerKind::Click, target)
    }

    /// A click with keys held down.
    fn click_with(&mut self, target: Target, ctrl: bool, shift: bool) -> Vec<Effect> {
        self.held = Mods { ctrl, shift, alt: false };
        let effects = self.click(target);
        self.held = Mods::default();
        effects
    }

    fn context(&mut self, target: Target) -> Vec<Effect> {
        self.pointer(PointerKind::Context, target)
    }

    /// Opens a folder and delivers its listing, as the worker would.
    fn open_with(&mut self, tab: TabId, entries: Vec<Entry>) {
        self.click(Target::Tab(tab));
        self.list(entries);
    }

    fn list(&mut self, entries: Vec<Entry>) {
        let dir = self.s.open_dir().expect("a folder is open");
        let total = entries.len();
        self.send(Msg::Listed { dir, result: Ok(entries), total });
    }

    fn open(&self) -> &OpenFolder {
        self.s.open.as_ref().expect("a folder is open")
    }

    /// Picks the menu item that does this.
    fn pick_action(&mut self, action: MenuAction) -> Vec<Effect> {
        let index = menu_items(&self.s).iter().position(|i| i.action == action).unwrap_or_else(|| panic!("no menu item for {action:?}"));
        self.click(Target::MenuItem(index))
    }

    /// Picks the menu item with this label.
    fn pick(&mut self, label: &str) -> Vec<Effect> {
        let index = menu_items(&self.s).iter().position(|i| i.label == label).unwrap_or_else(|| panic!("no menu item {label:?}"));
        self.click(Target::MenuItem(index))
    }

    fn item_menu(&mut self, name: &str, label: &str) -> Vec<Effect> {
        self.context(Target::Item(name.into()));
        self.pick(label)
    }

    /// Chooses from the menu behind the "more" button of the settings window.
    fn settings_action(&mut self, label: &str) -> Vec<Effect> {
        self.click(Target::SettingsMore);
        self.pick(label)
    }

    /// Answers the question on screen with its action button.
    fn agree(&mut self) -> Vec<Effect> {
        self.click(Target::ConfirmYes)
    }

    fn toast_text(&self) -> &str {
        self.s.toast.as_ref().map_or("", |t| t.text.as_str())
    }

    fn saved(&self) -> bool {
        self.effects.contains(&Effect::SaveConfig)
    }

    fn labels(&self) -> Vec<String> {
        menu_items(&self.s).into_iter().map(|i| i.label).collect()
    }
}

fn work_files() -> Vec<Entry> {
    vec![dir("Архив"), file("Бюджет.xlsx"), file("Отчёт.docx")]
}

// ── Opening and browsing ────────────────────────────────────────────────────────

#[test]
fn clicking_a_folder_opens_it_and_asks_for_its_contents() {
    let mut app = App::new();
    let effects = app.click(Target::Tab(WORK));
    assert_eq!(effects, vec![Effect::ListDir("C:\\Работа".into())]);
    assert_eq!(app.open().listing, Listing::Loading);
    app.list(work_files());
    assert_eq!(app.open().listing.entries().len(), 3);
    assert_eq!(app.s.folder(WORK).and_then(|f| f.count), Some(3), "the panel learns the count too");
}

#[test]
fn clicking_the_open_folder_closes_it() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::Tab(WORK));
    assert_eq!(app.s.open, None);
}

#[test]
fn clicking_another_folder_switches_to_it() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::Tab(GAMES));
    assert_eq!(app.open().tab, GAMES);
    assert_eq!(app.open().listing, Listing::Loading);
}

#[test]
fn a_listing_for_a_directory_already_left_is_ignored() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::Tab(GAMES));
    app.send(Msg::Listed { dir: "C:\\Работа".into(), result: Ok(vec![file("stale.txt")]), total: 1 });
    assert_eq!(app.open().listing, Listing::Loading);
}

#[test]
fn a_folder_that_cannot_be_read_reports_why() {
    let mut app = App::new();
    app.click(Target::Tab(WORK));
    app.send(Msg::Listed { dir: "C:\\Работа".into(), result: Err(Failure::Denied), total: 0 });
    assert_eq!(app.open().listing, Listing::Failed(Failure::Denied));
}

#[test]
fn clicking_a_subfolder_goes_inside_in_the_same_window() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let effects = app.click(Target::Item("Архив".into()));
    assert_eq!(effects, vec![Effect::ListDir("C:\\Работа\\Архив".into())]);
    assert_eq!(app.open().rel, ["Архив"]);
    assert_eq!(app.open().tab, WORK);
}

#[test]
fn back_and_crumbs_climb_out_again() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::Item("Архив".into()));
    app.list(vec![dir("2025")]);
    app.click(Target::Item("2025".into()));
    assert_eq!(app.open().rel, ["Архив", "2025"]);

    app.click(Target::Back);
    assert_eq!(app.open().rel, ["Архив"]);
    app.list(vec![dir("2025")]);
    app.click(Target::Item("2025".into()));
    let effects = app.click(Target::Crumb(0));
    assert!(app.open().rel.is_empty());
    assert_eq!(effects, vec![Effect::ListDir("C:\\Работа".into())]);
}

#[test]
fn each_navigation_replays_the_tile_entrance() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let before = app.open().generation;
    app.click(Target::Item("Архив".into()));
    assert_ne!(app.open().generation, before);
}

#[test]
fn clicking_a_file_opens_it_and_closes_the_window() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let effects = app.click(Target::Item("Отчёт.docx".into()));
    assert_eq!(effects, vec![Effect::Open("C:\\Работа\\Отчёт.docx".into())]);
    assert_eq!(app.s.open, None);
}

#[test]
fn a_name_that_is_not_in_the_listing_does_nothing() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let effects = app.click(Target::Item("..\\..\\Windows\\System32\\cmd.exe".into()));
    assert!(effects.is_empty());
    assert!(app.s.open.is_some());
}

#[test]
fn hovering_opens_a_folder_only_when_asked_to() {
    let mut app = App::new();
    app.pointer(PointerKind::Enter, Target::Tab(WORK));
    assert_eq!(app.s.open, None);
    app.s.behavior.hover_open = true;
    app.pointer(PointerKind::Enter, Target::Tab(WORK));
    assert_eq!(app.open().tab, WORK);
}

// ── Renaming ────────────────────────────────────────────────────────────────────

fn renaming(name: &str) -> App {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.item_menu(name, "Переименовать");
    app
}

fn rename_to(to: &str) -> Effect {
    Effect::Fs(FsRequest::Rename { dir: "C:\\Работа".into(), from: "Отчёт.docx".into(), to: to.into() })
}

#[test]
fn rename_starts_with_the_current_name() {
    let app = renaming("Отчёт.docx");
    assert_eq!(app.open().rename, Some(Rename { name: "Отчёт.docx".into(), value: "Отчёт.docx".into(), error: false }));
    assert_eq!(app.s.menu, None);
}

#[test]
fn a_valid_new_name_is_sent_to_the_file_system() {
    let mut app = renaming("Отчёт.docx");
    app.send(Msg::Edit(EditMsg::Changed("  Итог.docx ".into())));
    assert_eq!(app.send(Msg::Edit(EditMsg::Commit)), vec![rename_to("Итог.docx")]);
    assert_eq!(app.open().rename, None);
}

#[test]
fn a_name_already_taken_gets_a_number() {
    let mut app = renaming("Отчёт.docx");
    app.send(Msg::Edit(EditMsg::Changed("бюджет.XLSX".into())));
    assert_eq!(app.send(Msg::Edit(EditMsg::Commit)), vec![rename_to("бюджет (2).XLSX")]);
}

#[test]
fn changing_only_the_case_of_a_name_is_allowed() {
    let mut app = renaming("Отчёт.docx");
    app.send(Msg::Edit(EditMsg::Changed("ОТЧЁТ.docx".into())));
    assert_eq!(app.send(Msg::Edit(EditMsg::Commit)), vec![rename_to("ОТЧЁТ.docx")]);
}

#[test]
fn a_forbidden_name_is_refused_and_the_field_stays_open() {
    let mut app = renaming("Отчёт.docx");
    app.send(Msg::Edit(EditMsg::Changed("a/b".into())));
    assert!(app.send(Msg::Edit(EditMsg::Commit)).is_empty());
    assert!(app.open().rename.as_ref().is_some_and(|r| r.error));
    app.send(Msg::Edit(EditMsg::Changed("ab".into())));
    assert!(app.open().rename.as_ref().is_some_and(|r| !r.error), "typing clears the complaint");
}

#[test]
fn clicking_away_keeps_a_valid_name_and_drops_an_invalid_one() {
    let mut app = renaming("Отчёт.docx");
    app.send(Msg::Edit(EditMsg::Changed("a:b".into())));
    assert!(app.send(Msg::Edit(EditMsg::Blur)).is_empty());
    assert_eq!(app.open().rename, None);

    let mut app = renaming("Отчёт.docx");
    app.send(Msg::Edit(EditMsg::Changed("Итог.docx".into())));
    assert_eq!(app.send(Msg::Edit(EditMsg::Blur)), vec![rename_to("Итог.docx")]);
}

#[test]
fn an_unchanged_or_empty_name_changes_nothing() {
    for typed in ["Отчёт.docx", "   "] {
        let mut app = renaming("Отчёт.docx");
        app.send(Msg::Edit(EditMsg::Changed(typed.into())));
        assert!(app.send(Msg::Edit(EditMsg::Commit)).is_empty(), "{typed:?}");
        assert_eq!(app.open().rename, None);
    }
}

#[test]
fn escape_abandons_a_rename() {
    let mut app = renaming("Отчёт.docx");
    app.send(Msg::Edit(EditMsg::Changed("Итог.docx".into())));
    assert!(app.send(Msg::Edit(EditMsg::Cancel)).is_empty());
    assert_eq!(app.open().rename, None);
}

#[test]
fn a_finished_rename_highlights_the_item_and_reloads_the_folder() {
    let mut app = renaming("Отчёт.docx");
    let effects = app.send(Msg::Fs(Ok(FsOutcome::Renamed { name: "Итог.docx".into() })));
    assert_eq!(app.open().flash.as_deref(), Some("Итог.docx"));
    assert_eq!(effects, vec![Effect::ListDir("C:\\Работа".into())]);
}

// ── New folder ──────────────────────────────────────────────────────────────────

#[test]
fn a_new_folder_gets_a_free_name_and_is_renamed_as_soon_as_it_appears() {
    let mut app = App::new();
    app.open_with(WORK, vec![dir("Новая папка"), file("a.txt")]);
    let effects = app.click(Target::NewFolder);
    assert_eq!(effects, vec![Effect::Fs(FsRequest::MakeDir { dir: "C:\\Работа".into(), name: "Новая папка (2)".into() })]);

    app.send(Msg::Fs(Ok(FsOutcome::MadeDir { name: "Новая папка (2)".into() })));
    assert_eq!(app.open().rename, None, "not until it is listed");
    app.list(vec![dir("Новая папка"), dir("Новая папка (2)"), file("a.txt")]);
    assert_eq!(app.open().rename.as_ref().map(|r| r.name.as_str()), Some("Новая папка (2)"));
    assert_eq!(app.open().flash.as_deref(), Some("Новая папка (2)"));
}

#[test]
fn a_folder_still_loading_cannot_take_a_new_folder_yet() {
    let mut app = App::new();
    app.click(Target::Tab(WORK));
    assert!(app.click(Target::NewFolder).is_empty());
}

// ── Deleting ────────────────────────────────────────────────────────────────────

fn recycled() -> FsOutcome {
    FsOutcome::Recycled { names: vec!["Отчёт.docx".into()] }
}

fn trash_report() -> Effect {
    Effect::Fs(FsRequest::Recycle { paths: vec!["C:\\Работа\\Отчёт.docx".into()] })
}

#[test]
fn deleting_asks_first() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    assert!(app.item_menu("Отчёт.docx", "Удалить").is_empty());
    assert_eq!(app.open().ask, Some(Ask { names: vec!["Отчёт.docx".into()], dont_ask: false }));
    app.click(Target::AskCancel);
    assert_eq!(app.open().ask, None);
    assert!(app.effects.iter().all(|e| !matches!(e, Effect::Fs(_))));
}

#[test]
fn a_confirmed_delete_plays_out_and_then_moves_the_item_to_the_recycle_bin() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.item_menu("Отчёт.docx", "Удалить");
    assert_eq!(app.click(Target::AskConfirm), vec![Effect::Timer(TimerId::Die, DIE_MS)]);
    assert_eq!(app.open().dying, ["Отчёт.docx"]);
    assert_eq!(app.send(Msg::Timer(TimerId::Die)), vec![trash_report()]);
}

#[test]
fn a_deleted_item_is_said_to_be_in_the_recycle_bin_where_it_can_be_brought_back_from() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let effects = app.send(Msg::Fs(Ok(recycled())));
    assert_eq!(app.toast_text(), "«Отчёт.docx» в корзине");
    assert!(app.s.toast.as_ref().is_some_and(|toast| toast.undo.is_none()), "Windows keeps it; there is nothing of ours to undo");
    assert!(effects.contains(&Effect::ListDir("C:\\Работа".into())), "the folder is read again without it");
}

#[test]
fn dont_ask_again_is_remembered() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.item_menu("Отчёт.docx", "Удалить");
    app.click(Target::AskDontAsk);
    app.click(Target::AskConfirm);
    assert!(!app.s.behavior.confirm_delete);
    assert!(app.saved());

    app.send(Msg::Timer(TimerId::Die));
    app.list(work_files());
    assert_eq!(app.item_menu("Бюджет.xlsx", "Удалить"), vec![Effect::Timer(TimerId::Die, DIE_MS)]);
    assert_eq!(app.open().ask, None);
}

#[test]
fn without_animations_a_delete_does_not_wait() {
    let mut app = App::new();
    app.s.behavior.motion = false;
    app.s.behavior.confirm_delete = false;
    app.open_with(WORK, work_files());
    assert_eq!(app.item_menu("Отчёт.docx", "Удалить"), vec![trash_report()]);
}

#[test]
fn a_failed_file_operation_is_reported_and_the_item_stays() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.item_menu("Отчёт.docx", "Удалить");
    app.click(Target::AskConfirm);
    app.send(Msg::Fs(Err(Failure::Denied)));
    assert_eq!(app.toast_text(), "Нет доступа: объект защищён или занят другой программой");
    assert!(app.open().dying.is_empty());
    assert!(app.s.toast.as_ref().is_some_and(|t| t.undo.is_none()));
}

#[test]
fn the_toast_leaves_by_itself() {
    let mut app = App::new();
    let effects = app.send(Msg::Fs(Ok(recycled())));
    assert!(effects.contains(&Effect::Timer(TimerId::Toast, TOAST_MS)));
    app.send(Msg::Timer(TimerId::Toast));
    assert_eq!(app.s.toast, None);
}

// ── Moving ──────────────────────────────────────────────────────────────────────

fn carrying(name: &str) -> App {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.item_menu(name, "Переместить…");
    app
}

fn move_report(to_dir: &str) -> Effect {
    Effect::Fs(FsRequest::Move { moves: vec![("C:\\Работа\\Отчёт.docx".into(), to_dir.into())], undo: false })
}

#[test]
fn move_picks_the_item_up() {
    let app = carrying("Отчёт.docx");
    assert_eq!(app.s.moving, Some(MoveOp { dir: "C:\\Работа".into(), names: vec!["Отчёт.docx".into()] }));
}

#[test]
fn an_item_cannot_be_dropped_where_it_already_is() {
    let mut app = carrying("Отчёт.docx");
    assert!(app.click(Target::MoveHere).is_empty());
    assert!(app.s.moving.is_some());
}

#[test]
fn an_item_is_dropped_into_the_folder_being_shown() {
    let mut app = carrying("Отчёт.docx");
    app.click(Target::Item("Архив".into()));
    app.list(vec![]);
    assert_eq!(app.click(Target::MoveHere), vec![move_report("C:\\Работа\\Архив")]);
}

#[test]
fn an_item_can_be_carried_to_another_panel_folder() {
    let mut app = carrying("Отчёт.docx");
    app.click(Target::Tab(GAMES));
    assert!(app.s.moving.is_some(), "switching folders keeps the item in hand");
    app.list(vec![]);
    assert_eq!(app.click(Target::MoveHere), vec![move_report("C:\\Игры")]);
}

#[test]
fn a_folder_cannot_be_entered_or_dropped_into_itself() {
    let mut app = carrying("Архив");
    assert!(app.click(Target::Item("Архив".into())).is_empty(), "the carried folder does not open");
    assert!(app.open().rel.is_empty());
    let stuck = MoveOp { dir: "C:\\Работа".into(), names: vec!["Архив".into()] };
    assert_eq!(move_block(&stuck, Path::new("C:\\Работа\\Архив\\2025")), Some(MoveBlock::IntoItself));
    assert_eq!(move_block(&stuck, Path::new("c:\\работа")), Some(MoveBlock::AlreadyHere));
    assert_eq!(move_block(&stuck, Path::new("C:\\Работа\\Архив 2")), None);
}

#[test]
fn files_are_not_opened_while_something_is_being_moved() {
    let mut app = carrying("Отчёт.docx");
    assert!(app.click(Target::Item("Бюджет.xlsx".into())).is_empty());
    assert!(app.s.open.is_some());
}

// ── Several entries at once ─────────────────────────────────────────────────────

fn item(name: &str) -> Target {
    Target::Item(name.into())
}

fn picked(app: &App) -> Vec<&str> {
    app.open().selected.iter().map(String::as_str).collect()
}

#[test]
fn ctrl_picks_entries_out_one_by_one_and_a_plain_click_lets_them_go() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let effects = app.click_with(item("Отчёт.docx"), true, false);
    assert_eq!(picked(&app), ["Отчёт.docx"]);
    assert!(effects.iter().all(|effect| !matches!(effect, Effect::Open(_))), "picked, not opened");
    app.click_with(item("Архив"), true, false);
    assert_eq!(picked(&app), ["Отчёт.docx", "Архив"]);
    let window = view::flyout::build(&app.s, &MonoMeasure).expect("open").scene;
    assert!(window.has_text("Выбрано: 2"), "the window says how many");
    app.click_with(item("Отчёт.docx"), true, false);
    assert_eq!(picked(&app), ["Архив"], "a second Ctrl-click lets one go");

    // A plain click is what it always was: it opens, and nothing stays picked.
    app.click(item("Архив"));
    assert_eq!(app.open().rel, ["Архив"]);
    assert!(app.open().selected.is_empty());
}

#[test]
fn shift_picks_a_run_from_the_entry_picked_last() {
    let mut app = App::new();
    app.open_with(WORK, vec![file("a"), file("b"), file("c"), file("d"), file("e")]);
    app.click_with(item("b"), true, false);
    app.click_with(item("d"), false, true);
    assert_eq!(picked(&app), ["b", "c", "d"]);
    app.click_with(item("a"), false, true);
    assert_eq!(picked(&app), ["a", "b"], "the run turns round the entry it began at");
    app.click_with(item("e"), true, false);
    app.click_with(item("d"), true, true);
    assert_eq!(picked(&app), ["a", "b", "e", "d"], "with Ctrl as well, a run is added to what is picked");
}

#[test]
fn the_keyboard_picks_too_and_escape_lets_go_before_it_closes_anything() {
    let mut app = App::new();
    app.open_with(WORK, vec![file("a"), file("b"), file("c"), file("d")]);
    let ctrl = Mods { ctrl: true, ..Mods::default() };
    let shift = Mods { shift: true, ..Mods::default() };
    app.key_with(Key::Char('a'), ctrl);
    assert_eq!(picked(&app), ["a", "b", "c", "d"]);
    app.key(Key::Escape);
    assert!(app.open().selected.is_empty() && app.s.open.is_some(), "one layer for each press");

    app.key(Key::Right);
    app.key_with(Key::Right, shift);
    app.key_with(Key::Right, shift);
    assert_eq!(picked(&app), ["a", "b", "c"], "Shift picks what the keyboard passes over");
    app.key_with(Key::Left, shift);
    assert_eq!(picked(&app), ["a", "b"]);
    app.key_with(Key::Right, ctrl);
    assert_eq!(picked(&app), ["a", "b"], "with Ctrl the keyboard walks past what is picked");
    app.key(Key::Left);
    assert!(app.open().selected.is_empty(), "alone it lets go, as in File Explorer");
}

#[test]
fn delete_takes_everything_that_is_picked() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click_with(item("Бюджет.xlsx"), true, false);
    app.click_with(item("Отчёт.docx"), true, false);
    app.key(Key::Delete);
    assert_eq!(app.open().ask.as_ref().map(|ask| ask.names.len()), Some(2));
    let asked = view::flyout::build(&app.s, &MonoMeasure).expect("open").scene;
    assert!(asked.has_text("Удалить 2 объекта?") && asked.has_text("Они переместятся в корзину Windows."));

    app.click(Target::AskConfirm);
    assert_eq!(app.open().dying, ["Бюджет.xlsx", "Отчёт.docx"]);
    assert!(app.open().selected.is_empty());
    let effects = app.send(Msg::Timer(TimerId::Die));
    let paths = vec!["C:\\Работа\\Бюджет.xlsx".into(), "C:\\Работа\\Отчёт.docx".into()];
    assert_eq!(effects, vec![Effect::Fs(FsRequest::Recycle { paths })]);
    app.send(Msg::Fs(Ok(FsOutcome::Recycled { names: vec!["Бюджет.xlsx".into(), "Отчёт.docx".into()] })));
    assert_eq!(app.toast_text(), "В корзине: 2 объекта");
}

#[test]
fn the_menu_of_picked_entries_moves_or_deletes_them_together() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click_with(item("Бюджет.xlsx"), true, false);
    app.click_with(item("Отчёт.docx"), true, false);
    app.context(item("Отчёт.docx"));
    assert_eq!(app.labels(), ["Копировать", "Вырезать", "Переместить…", "Удалить"], "what can be done with several at once");
    app.pick("Переместить…");
    let moving = app.s.moving.clone().expect("picked up");
    assert_eq!(moving.names, ["Бюджет.xlsx", "Отчёт.docx"], "in the order they stand in the window");
    let bar = view::flyout::build(&app.s, &MonoMeasure).expect("open").scene;
    assert!(bar.has_text("Куда переместить 2 объекта?"));

    app.click(Target::Tab(GAMES));
    app.list(vec![]);
    let effects = app.click(Target::MoveHere);
    let moves = vec![("C:\\Работа\\Бюджет.xlsx".into(), "C:\\Игры".into()), ("C:\\Работа\\Отчёт.docx".into(), "C:\\Игры".into())];
    assert!(effects.contains(&Effect::Fs(FsRequest::Move { moves, undo: false })));
    let moved = vec![
        ("C:\\Работа\\Бюджет.xlsx".into(), "C:\\Игры\\Бюджет.xlsx".into()),
        ("C:\\Работа\\Отчёт.docx".into(), "C:\\Игры\\Отчёт.docx".into()),
    ];
    app.send(Msg::Fs(Ok(FsOutcome::Moved { moved, undo: false })));
    assert_eq!(app.toast_text(), "2 объекта → «Игры»");
    let effects = app.click(Target::Undo);
    let back = vec![("C:\\Игры\\Бюджет.xlsx".into(), "C:\\Работа".into()), ("C:\\Игры\\Отчёт.docx".into(), "C:\\Работа".into())];
    assert!(effects.contains(&Effect::Fs(FsRequest::Move { moves: back, undo: true })), "all of them go back");
}

#[test]
fn a_menu_asked_for_on_an_entry_that_is_not_picked_is_about_that_entry_alone() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click_with(item("Бюджет.xlsx"), true, false);
    app.click_with(item("Отчёт.docx"), true, false);
    app.context(item("Архив"));
    assert!(app.open().selected.is_empty(), "the others are let go");
    assert!(app.labels().contains(&"Переименовать".to_owned()), "the menu of one entry");

    // What is picked is forgotten when the folder shows other things.
    app.click_with(item("Отчёт.docx"), true, false);
    app.list(vec![file("Бюджет.xlsx")]);
    assert!(app.open().selected.is_empty(), "the picked entry is gone from the folder");
}

#[test]
fn a_finished_move_is_announced_and_can_be_undone() {
    let mut app = carrying("Отчёт.docx");
    let moved = vec![("C:\\Работа\\Отчёт.docx".into(), "C:\\Игры\\Отчёт.docx".into())];
    app.send(Msg::Fs(Ok(FsOutcome::Moved { moved, undo: false })));
    assert_eq!(app.s.moving, None);
    assert_eq!(app.toast_text(), "«Отчёт.docx» → «Игры»");

    let effects = app.click(Target::Undo);
    let back = vec![("C:\\Игры\\Отчёт.docx".into(), "C:\\Работа".into())];
    assert!(effects.contains(&Effect::Fs(FsRequest::Move { moves: back, undo: true })));
    let moved = vec![("C:\\Игры\\Отчёт.docx".into(), "C:\\Работа\\Отчёт.docx".into())];
    app.send(Msg::Fs(Ok(FsOutcome::Moved { moved, undo: true })));
    assert_eq!(app.s.toast, None, "the way back is silent");
}

#[test]
fn cancelling_a_move_puts_the_item_down() {
    let mut app = carrying("Отчёт.docx");
    app.click(Target::MoveCancel);
    assert_eq!(app.s.moving, None);
}

// ── Menus ───────────────────────────────────────────────────────────────────────

#[test]
fn right_click_opens_the_matching_menu() {
    let mut app = App::new();
    app.context(Target::Panel);
    assert!(matches!(app.s.menu, Some(Menu { kind: MenuKind::Panel, anchor: Anchor::At(_), .. })));
    app.context(Target::Tab(WORK));
    assert!(matches!(app.s.menu, Some(Menu { kind: MenuKind::Tab(WORK), .. })));
}

#[test]
fn a_click_outside_an_open_menu_only_closes_it() {
    let mut app = App::new();
    app.context(Target::Panel);
    assert!(app.click(Target::Tab(WORK)).is_empty());
    assert_eq!(app.s.menu, None);
    assert_eq!(app.s.open, None, "the click was spent on closing the menu");
}

#[test]
fn the_list_button_opens_a_menu_under_itself_that_jumps_to_a_folder() {
    let mut app = App::new();
    app.click(Target::ListAll);
    assert!(matches!(app.s.menu, Some(Menu { kind: MenuKind::AllFolders, anchor: Anchor::Under(_), .. })));
    app.pick("Медиа");
    assert_eq!(app.open().tab, TabId(2));
}

#[test]
fn the_dots_crumb_lists_hidden_levels() {
    let mut app = App::new();
    app.open_with(WORK, vec![dir("A")]);
    for name in ["A", "B", "C"] {
        app.click(Target::Item(name.into()));
        app.list(vec![dir("B"), dir("C"), dir("D")]);
    }
    app.click(Target::CrumbDots);
    assert_eq!(app.labels(), ["Работа", "A"]);
    app.pick("A");
    assert_eq!(app.open().rel, ["A"]);
}

#[test]
fn quitting_is_offered_from_settings_only_and_asks_first() {
    let mut app = App::new();
    app.context(Target::Panel);
    assert!(!app.labels().contains(&"Закрыть Loftbar".to_owned()), "a slip of the hand on the panel must not end the program");
    app.send(Msg::Dismiss);
    app.click(Target::Gear);
    assert!(app.settings_action("Закрыть Loftbar").is_empty(), "not without asking");
    assert_eq!(app.s.confirm, Some(Confirm::Quit));
    assert_eq!(app.agree(), vec![Effect::Quit]);
}

// ── Managing panel folders ──────────────────────────────────────────────────────

fn order(app: &App) -> Vec<&str> {
    app.s.pinned().map(|f| f.title.as_str()).collect()
}

#[test]
fn a_folder_can_be_shifted_along_the_panel() {
    let mut app = App::new();
    app.context(Target::Tab(GAMES));
    app.pick("Сдвинуть вправо");
    assert_eq!(order(&app), ["Работа", "Игры", "Медиа"]);
    assert!(app.saved());
    app.context(Target::Tab(GAMES));
    app.pick("Сдвинуть влево");
    assert_eq!(order(&app), ["Игры", "Работа", "Медиа"]);
    app.context(Target::Tab(GAMES));
    assert!(app.pick("Сдвинуть влево").is_empty(), "the first folder stays first");
    assert_eq!(order(&app), ["Игры", "Работа", "Медиа"]);
}

#[test]
fn removing_a_folder_hides_it_and_can_be_undone() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.context(Target::Tab(WORK));
    app.pick("Убрать с панели");
    assert_eq!(order(&app), ["Игры", "Медиа"]);
    assert_eq!(app.s.open, None, "its window closes with it");
    assert_eq!(app.s.folders.len(), 3, "the folder is remembered, not forgotten");
    assert_eq!(app.toast_text(), "«Работа» убрана с панели");

    app.click(Target::Undo);
    assert_eq!(order(&app), ["Игры", "Работа", "Медиа"]);
}

#[test]
fn a_hidden_folder_returns_to_the_end_of_the_panel() {
    let mut app = App::new();
    app.click(Target::FolderPin(GAMES));
    app.click(Target::AddFolder);
    assert_eq!(app.labels(), ["Игры", "Выбрать папку…", "Новая папка"]);
    app.pick("Игры");
    assert_eq!(order(&app), ["Работа", "Медиа", "Игры"]);
}

#[test]
fn the_add_menu_says_when_nothing_is_hidden() {
    let mut app = App::new();
    app.click(Target::AddFolder);
    let first = menu_items(&app.s).remove(0);
    assert_eq!((first.label.as_str(), first.enabled), ("Все папки уже на панели", false));
    assert!(app.click(Target::MenuItem(0)).is_empty());
    assert!(app.s.menu.is_some(), "a disabled item does not close the menu");
}

#[test]
fn a_picked_directory_becomes_a_folder_with_a_guessed_icon() {
    let mut app = App::new();
    app.click(Target::AddFolder);
    assert_eq!(app.pick("Выбрать папку…"), vec![Effect::PickFolder]);
    let effects = app.send(Msg::FolderPicked(Some("D:\\Загрузки".into())));
    let added = app.s.folders.last().expect("added");
    assert_eq!((added.title.as_str(), added.icon, added.pinned), ("Загрузки", Icon::Down, true));
    assert!(effects.contains(&Effect::CountDir { tab: added.id, dir: "D:\\Загрузки".into(), id: None, again: false }));
    assert!(effects.contains(&Effect::SaveConfig));
}

#[test]
fn picking_a_directory_already_known_does_not_duplicate_it() {
    let mut app = App::new();
    app.click(Target::FolderPin(GAMES));
    app.send(Msg::FolderPicked(Some("c:\\игры".into())));
    assert_eq!(app.s.folders.len(), 3);
    assert!(app.s.folder(GAMES).is_some_and(|f| f.pinned));
    app.send(Msg::FolderPicked(None));
    app.send(Msg::FolderPicked(Some("relative\\path".into())));
    assert_eq!(app.s.folders.len(), 3, "a cancelled dialog or a relative path adds nothing");
}

#[test]
fn the_folder_limit_is_enforced() {
    let mut app = App::with_folders(MAX_FOLDERS);
    app.send(Msg::FolderPicked(Some("D:\\One more".into())));
    assert_eq!(app.s.folders.len(), MAX_FOLDERS);
    assert_eq!(app.toast_text(), "Больше папок добавить нельзя");
}

#[test]
fn a_new_panel_folder_is_created_on_disk_and_named_on_the_panel() {
    let mut app = App::new();
    app.context(Target::Panel);
    assert_eq!(app.pick("Новая папка"), vec![Effect::Fs(FsRequest::CreatePanelFolder { name: "Новая папка".into() })]);
    app.send(Msg::Fs(Ok(FsOutcome::PanelFolderCreated { path: "C:\\Users\\me\\Loftbar\\Новая папка".into() })));
    let added = app.s.folders.last().expect("added").id;
    assert_eq!(app.s.tab_rename, Some(TabRename { tab: added, value: "Новая папка".into() }));
}

#[test]
fn renaming_a_panel_folder_changes_its_title_not_its_directory() {
    let mut app = App::new();
    app.context(Target::Tab(WORK));
    app.pick("Переименовать");
    app.send(Msg::Edit(EditMsg::Changed("  Дела ".into())));
    let effects = app.send(Msg::Edit(EditMsg::Commit));
    let folder = app.s.folder(WORK).expect("folder");
    assert_eq!((folder.title.as_str(), folder.path.to_str()), ("Дела", Some("C:\\Работа")));
    assert!(effects.contains(&Effect::SaveConfig));
    assert_eq!(app.s.tab_rename, None);
}

#[test]
fn an_empty_panel_title_is_not_accepted() {
    let mut app = App::new();
    app.context(Target::Tab(WORK));
    app.pick("Переименовать");
    app.send(Msg::Edit(EditMsg::Changed("   ".into())));
    app.send(Msg::Edit(EditMsg::Commit));
    assert_eq!(app.s.folder(WORK).map(|f| f.title.as_str()), Some("Работа"));
}

// ── Presence: when the panel is on screen ───────────────────────────────────────

/// Started the way the shell starts it.
fn settled() -> App {
    let mut app = App::new();
    app.send(Msg::Started);
    app
}

#[test]
fn the_panel_starts_out_of_sight() {
    let mut app = App::new();
    let effects = app.send(Msg::Started);
    assert!(!app.s.panel_shown(), "nothing flashes on screen at sign-in");
    assert!(effects.iter().all(|e| !matches!(e, Effect::Timer(TimerId::Hold | TimerId::Reveal, _))), "and nothing is scheduled to show it");
    assert!(effects.contains(&Effect::CountDir { tab: GAMES, dir: "C:\\Игры".into(), id: None, again: false }));
}

#[test]
fn a_panel_that_never_hides_is_there_from_the_start() {
    let mut app = App::new();
    app.s.behavior.auto_hide = false;
    app.send(Msg::Started);
    assert!(app.s.panel_shown());
}

#[test]
fn resting_on_the_edge_brings_the_panel_out_and_leaving_sends_it_back() {
    let mut app = settled();
    assert_eq!(app.send(Msg::PanelHover(true)), vec![Effect::Timer(TimerId::Reveal, 560)]);
    assert!(!app.s.panel_shown(), "not before the pointer has rested");
    app.send(Msg::Timer(TimerId::Reveal));
    assert!(app.s.panel_shown());
    app.send(Msg::PanelHover(false));
    assert!(!app.s.panel_shown());
}

#[test]
fn brushing_past_the_edge_does_not_summon_the_panel() {
    let mut app = settled();
    app.send(Msg::PanelHover(true));
    assert!(app.send(Msg::PanelHover(false)).contains(&Effect::CancelTimer(TimerId::Reveal)));
    app.send(Msg::Timer(TimerId::Reveal));
    assert!(!app.s.panel_shown());
}

#[test]
fn the_panel_stays_while_it_is_in_use() {
    let mut app = settled();
    app.click(Target::Tab(WORK));
    app.send(Msg::PanelHover(false));
    assert!(app.s.panel_shown(), "a folder window is open");
    app.click(Target::Tab(WORK));
    assert!(!app.s.panel_shown());

    app.click(Target::Gear);
    assert!(app.s.panel_shown(), "settings are open");
    app.click(Target::SettingsClose);
    assert!(!app.s.panel_shown());
    app.context(Target::Panel);
    assert!(app.s.panel_shown(), "a menu is open");
}

#[test]
fn the_panel_lingers_after_an_action_on_it() {
    let mut app = settled();
    app.context(Target::Tab(GAMES));
    assert!(app.pick("Сдвинуть вправо").contains(&Effect::Timer(TimerId::Hold, HOLD_MS)));
    assert!(app.s.panel_shown());
    app.send(Msg::Timer(TimerId::Hold));
    assert!(!app.s.panel_shown());
}

#[test]
fn a_pointer_resting_on_the_panel_keeps_it_out_after_the_window_closes() {
    let mut app = settled();
    app.click(Target::Tab(WORK));
    app.send(Msg::PanelHover(true));
    app.click(Target::Tab(WORK));
    assert!(app.s.panel_shown());
}

#[test]
fn without_auto_hide_the_panel_is_always_there() {
    let mut app = settled();
    app.context(Target::Panel);
    app.pick("Автоскрытие панели");
    app.send(Msg::Timer(TimerId::Hold));
    assert!(!app.s.behavior.auto_hide && app.s.panel_shown());
}

// ── Backing out ─────────────────────────────────────────────────────────────────

#[test]
fn escape_backs_out_one_layer_at_a_time() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.item_menu("Отчёт.docx", "Переместить…");
    app.context(Target::Item("Архив".into()));
    assert!(app.s.menu.is_none(), "no item menu while moving");
    app.click(Target::Gear);

    app.send(Msg::Dismiss);
    assert_eq!(app.s.moving, None);
    assert!(app.s.open.is_some());
    app.send(Msg::Dismiss);
    assert_eq!(app.s.open, None);
    assert!(app.s.settings.is_some());
    app.send(Msg::Dismiss);
    assert_eq!(app.s.settings, None);
}

#[test]
fn escape_closes_a_menu_before_anything_else() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.context(Target::Item("Архив".into()));
    app.send(Msg::Dismiss);
    assert_eq!(app.s.menu, None);
    assert!(app.s.open.is_some());
}

#[test]
fn escape_withdraws_the_delete_question() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.item_menu("Отчёт.docx", "Удалить");
    app.send(Msg::Dismiss);
    assert_eq!(app.open().ask, None);
}

#[test]
fn switching_to_another_application_puts_everything_away_but_keeps_a_valid_rename() {
    let mut app = renaming("Отчёт.docx");
    app.send(Msg::Edit(EditMsg::Changed("Итог.docx".into())));
    let effects = app.send(Msg::Deactivated);
    assert!(effects.contains(&rename_to("Итог.docx")));
    assert_eq!((app.s.open.clone(), app.s.menu.clone()), (None, None));
}

#[test]
fn switching_to_another_application_closes_settings_and_lets_the_panel_hide() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.settings_action("Закрыть Loftbar");
    assert!(app.s.settings.is_some() && app.s.confirm.is_some() && app.s.panel_shown());
    app.send(Msg::Deactivated);
    assert_eq!((app.s.settings, app.s.confirm), (None, None));
    assert!(!app.s.panel_shown(), "nothing holds the panel on screen any more");
}

// ── Scrolling ───────────────────────────────────────────────────────────────────

#[test]
fn the_strip_scrolls_within_its_range() {
    let mut app = App::with_folders(30);
    let max = view::panel::layout(&app.s, &MonoMeasure).scroll.max;
    assert!(max > 0.0);
    app.send(Msg::Wheel { surface: Surface::Panel, delta: 120.0 });
    assert_eq!(app.s.strip_scroll, 120.0);
    app.send(Msg::Wheel { surface: Surface::Panel, delta: 1e6 });
    assert_eq!(app.s.strip_scroll, max);
    app.send(Msg::Wheel { surface: Surface::Panel, delta: -1e6 });
    assert_eq!(app.s.strip_scroll, 0.0);
}

#[test]
fn the_wheel_can_be_switched_off_and_arrows_page_instead() {
    let mut app = App::with_folders(30);
    app.s.behavior.wheel = false;
    app.send(Msg::Wheel { surface: Surface::Panel, delta: 120.0 });
    assert_eq!(app.s.strip_scroll, 0.0);
    app.click(Target::StripNext);
    let page = view::panel::layout(&app.s, &MonoMeasure).scroll.page;
    assert_eq!(app.s.strip_scroll, 0.7 * page);
    app.click(Target::StripPrev);
    assert_eq!(app.s.strip_scroll, 0.0);
}

#[test]
fn opening_a_folder_scrolled_out_of_sight_brings_its_tab_into_view() {
    let mut app = App::with_folders(30);
    app.click(Target::ListAll);
    app.pick("Папка 29");
    let layout = view::panel::layout(&app.s, &MonoMeasure);
    let tab = layout.tab_rect(TabId(29), app.s.strip_scroll).expect("tab");
    assert!(app.s.strip_scroll > 0.0);
    assert!(tab.x >= layout.strip.x && tab.right() <= layout.strip.right());
}

#[test]
fn a_long_folder_scrolls_and_a_shrinking_one_pulls_the_scroll_back() {
    let mut app = App::new();
    app.open_with(WORK, (0..200).map(|n| file(&format!("{n:03}.txt"))).collect());
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: 1e6 });
    let max = view::flyout::scroll_info(&app.s, &MonoMeasure).max;
    assert!(max > 0.0 && app.open().scroll == max);
    app.list(vec![file("only.txt")]);
    assert_eq!(app.open().scroll, 0.0);
}

#[test]
fn the_settings_window_and_long_menus_scroll_too() {
    let mut app = App::with_folders(40);
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Behavior));
    app.send(Msg::Wheel { surface: Surface::Settings, delta: 60.0 });
    assert_eq!(app.s.settings_scroll, 60.0);
    app.click(Target::SettingsTab(SettingsTab::About));
    assert_eq!(app.s.settings_scroll, 0.0, "a new tab starts at its top");

    app.click(Target::ListAll);
    app.send(Msg::Wheel { surface: Surface::Menu, delta: 1e6 });
    let max = view::menu::scroll_info(&app.s, &MonoMeasure).max;
    assert!(max > 0.0);
    assert_eq!(app.s.menu.as_ref().map(|m| m.scroll), Some(max));
}

// ── Settings ────────────────────────────────────────────────────────────────────

#[test]
fn the_gear_toggles_the_settings_window_and_remembers_the_tab() {
    let mut app = App::new();
    app.click(Target::Gear);
    assert_eq!(app.s.settings, Some(SettingsTab::General));
    app.click(Target::SettingsTab(SettingsTab::About));
    app.click(Target::Gear);
    assert_eq!(app.s.settings, None);
    app.click(Target::Gear);
    assert_eq!(app.s.settings, Some(SettingsTab::About));
}

#[test]
fn the_panel_menu_opens_settings_on_the_folders_tab() {
    let mut app = App::new();
    app.context(Target::Panel);
    app.pick("Управление папками");
    assert_eq!(app.s.settings, Some(SettingsTab::Folders));
}

#[test]
fn a_switch_flips_its_setting_and_saves() {
    let mut app = App::new();
    assert!(app.s.behavior.names);
    let effects = app.click(Target::Switch(SwitchKey::Names));
    assert!(!app.s.behavior.names);
    assert!(effects.contains(&Effect::SaveConfig));
}

#[test]
fn every_behaviour_switch_is_wired_to_its_own_setting() {
    let read = |b: &Behavior| [b.names, b.wheel, b.arrows, b.list, b.auto_hide, b.hover_open, b.motion, b.gear, b.confirm_delete];
    let keys = [
        SwitchKey::Names,
        SwitchKey::Wheel,
        SwitchKey::Arrows,
        SwitchKey::List,
        SwitchKey::AutoHide,
        SwitchKey::HoverOpen,
        SwitchKey::Motion,
        SwitchKey::Gear,
        SwitchKey::ConfirmDelete,
    ];
    for (index, key) in keys.into_iter().enumerate() {
        let mut app = App::new();
        let before = read(&app.s.behavior);
        app.click(Target::Switch(key));
        let after = read(&app.s.behavior);
        let changed: Vec<usize> = (0..before.len()).filter(|i| before[*i] != after[*i]).collect();
        assert_eq!(changed, [index], "{key:?}");
    }
}

#[test]
fn windows_settings_are_changed_through_effects_not_saved_in_the_file() {
    let mut app = App::new();
    assert_eq!(app.click(Target::Switch(SwitchKey::TaskbarAutoHide)), vec![Effect::SetTaskbarAutoHide(true)]);
    assert_eq!(app.click(Target::Switch(SwitchKey::Autostart)), vec![Effect::SetAutostart(true)]);
    assert_eq!(app.click(Target::Switch(SwitchKey::Autostart)), vec![Effect::SetAutostart(false)]);
    assert!(!app.saved());
}

#[test]
fn choosing_a_theme_brings_its_own_glass() {
    let mut app = App::new();
    app.click(Target::Seg(SegKey::Theme, 1));
    assert_eq!((app.s.look.theme, app.s.look.bar_opacity.get(), app.s.look.blur.get()), (Theme::Dark, 62, 28));
    app.click(Target::Seg(SegKey::Theme, 2));
    assert_eq!(app.s.look.theme, Theme::Dark, "an option that does not exist changes nothing");
    app.click(Target::Seg(SegKey::Theme, 0));
    assert_eq!((app.s.look.theme, app.s.look.bar_opacity.get(), app.s.look.blur.get()), (Theme::System, 82, 48));
}

#[test]
fn a_material_sets_opacity_and_blur_together() {
    let mut app = App::new();
    app.click(Target::Seg(SegKey::Material, 3));
    let look = &app.s.look;
    assert_eq!((look.bar_opacity.get(), look.win_opacity.get(), look.blur.get()), (100, 100, 0));
}

#[test]
fn position_shape_size_and_alignment_follow_their_controls() {
    let mut app = App::new();
    app.click(Target::Seg(SegKey::Position, 2));
    app.click(Target::Seg(SegKey::Shape, 1));
    app.click(Target::Seg(SegKey::FolderSize, 1));
    app.click(Target::Seg(SegKey::Align, 1));
    assert_eq!((app.s.look.position, app.s.look.shape), (Position::Right, Shape::Island));
    assert!(app.s.behavior.stretch);
    assert_eq!(app.s.behavior.align, Align::Center);

    app.click(Target::Seg(SegKey::Position, 1));
    app.click(Target::Seg(SegKey::Shape, 0));
    app.click(Target::Seg(SegKey::FolderSize, 0));
    app.click(Target::Seg(SegKey::Align, 0));
    assert_eq!((app.s.look.position, app.s.look.shape), (Position::Left, Shape::Bar));
    assert!(!app.s.behavior.stretch);
    assert_eq!(app.s.behavior.align, Align::Left);
    app.click(Target::Seg(SegKey::Position, 0));
    assert_eq!(app.s.look.position, Position::Top);
}

#[test]
fn swatches_pick_tint_and_accent() {
    let mut app = App::new();
    app.click(Target::Swatch(SwatchKey::Tint, 3));
    app.click(Target::Swatch(SwatchKey::Accent, 2));
    app.click(Target::Swatch(SwatchKey::Accent, 99));
    assert_eq!((app.s.look.tint, app.s.look.accent), (Tint::Ocean, Accent::Mint));
}

#[test]
fn dragging_a_slider_sets_its_value_in_steps() {
    let mut app = App::new();
    app.send(Msg::Drag { target: Target::Range(RangeKey::BarHeight), fraction: 0.5, spot: Point::default() });
    assert_eq!(app.s.look.bar_height.get(), 56);
    app.send(Msg::Drag { target: Target::Range(RangeKey::Blur), fraction: 2.0, spot: Point::default() });
    assert_eq!(app.s.look.blur.get(), 60);
    assert!(app.saved());
}

#[test]
fn every_slider_is_wired_to_its_own_setting() {
    let read = |l: &Look| [l.gap.get(), l.bar_opacity.get(), l.win_opacity.get(), l.blur.get(), l.radius.get(), l.bar_height.get()];
    let keys = [RangeKey::Gap, RangeKey::BarOpacity, RangeKey::WinOpacity, RangeKey::Blur, RangeKey::Radius, RangeKey::BarHeight];
    for (index, key) in keys.into_iter().enumerate() {
        let mut app = App::new();
        let before = read(&app.s.look);
        app.send(Msg::Drag { target: Target::Range(key), fraction: 1.0, spot: Point::default() });
        let after = read(&app.s.look);
        let changed: Vec<usize> = (0..before.len()).filter(|i| before[*i] != after[*i]).collect();
        assert_eq!(changed, [index], "{key:?}");
    }
}

#[test]
fn clicking_a_slider_track_jumps_to_that_point() {
    let mut app = App::new();
    let track = Rect::new(200.0, 100.0, 150.0, 24.0);
    let at = Point::new(200.0 + 150.0 * 0.25, 110.0);
    app.send(Msg::Pointer(Pointer {
        kind: PointerKind::Click,
        target: Target::Range(RangeKey::Radius),
        at,
        rect: track,
        mods: Mods::default(),
    }));
    assert_eq!(app.s.look.radius.get(), 6);
}

#[test]
fn reset_restores_defaults_and_can_be_undone() {
    let mut app = App::new();
    app.click(Target::Seg(SegKey::Position, 1));
    app.click(Target::Switch(SwitchKey::Motion));
    let changed = (app.s.look.clone(), app.s.behavior.clone());
    app.settings_action("Сбросить настройки");
    assert_eq!((app.s.look.clone(), app.s.behavior.clone()), changed, "nothing is reset before the answer");
    app.agree();
    assert_eq!((app.s.look.clone(), app.s.behavior.clone()), (Look::default(), Behavior::default()));
    assert_eq!(app.s.folders.len(), 3, "folders are not settings to reset");
    app.click(Target::Undo);
    assert_eq!((app.s.look.clone(), app.s.behavior.clone()), changed);
}

#[test]
fn the_saved_configuration_reflects_the_state() {
    let mut app = App::new();
    app.click(Target::Seg(SegKey::Position, 1));
    app.click(Target::FolderPin(WORK));
    let cfg = app.s.config();
    assert_eq!(cfg.look.position, Position::Left);
    let pinned: Vec<_> = cfg.folders.iter().map(|f| (f.title.as_str(), f.pinned)).collect();
    assert_eq!(pinned, [("Игры", true), ("Работа", false), ("Медиа", true)]);
    assert_eq!(AppState::new(Config::from_toml(&cfg.to_toml()).expect("valid"), app.s.screen, Lang::Ru).config(), cfg);
}

#[test]
fn the_settings_buttons_ask_the_shell_for_what_they_name() {
    let mut app = App::new();
    assert_eq!(app.click(Target::Button(ButtonKey::PickFolder)), vec![Effect::PickFolder]);
    assert_eq!(app.settings_action("Экспорт настроек"), vec![Effect::ExportConfig]);
    assert_eq!(app.settings_action("Импорт настроек"), vec![Effect::ImportConfig]);
    assert_eq!(app.click(Target::Button(ButtonKey::Website)), vec![Effect::OpenWebsite]);
    assert_eq!(
        app.click(Target::Button(ButtonKey::NewPanelFolder)),
        vec![Effect::Fs(FsRequest::CreatePanelFolder { name: "Новая папка".into() })]
    );
}

// ── The outside world ───────────────────────────────────────────────────────────

#[test]
fn a_change_of_windows_colours_recolours_the_system_theme() {
    let mut app = App::new();
    let pink = crate::color::Rgba::rgb(255, 120, 200);
    assert_ne!(app.s.palette().accent, pink);
    app.send(Msg::SystemLook(SystemLook { accent_light: pink, ..SystemLook::default() }));
    assert_eq!(app.s.palette().accent, pink);
}

#[test]
fn the_screen_and_taskbar_are_taken_from_the_shell() {
    let mut app = App::new();
    app.send(Msg::Screen { size: Size::new(1920.0, 1080.0), taskbar: 48.0 });
    app.s.look.position = Position::Left;
    assert_eq!(view::panel::layout(&app.s, &MonoMeasure).window.h, 1080.0 - 48.0);
}

#[test]
fn folder_counts_and_system_toggles_arrive_from_the_shell() {
    let mut app = App::new();
    app.send(Msg::Counted { tab: WORK, found: Found::Holds(6), id: None, again: false });
    assert_eq!(app.s.folder(WORK).and_then(|f| f.count), Some(6));
    app.send(Msg::Toggles(SystemToggles { taskbar_auto_hide: true, autostart: true }));
    assert!(app.s.toggles.taskbar_auto_hide && app.s.toggles.autostart);
}

#[test]
fn how_long_the_pointer_must_rest_at_the_edge_is_the_users_to_set() {
    let mut app = App::new();
    app.send(Msg::Drag { target: Target::Range(RangeKey::RevealDelay), fraction: 0.5, spot: Point::default() });
    assert_eq!(app.s.behavior.reveal_ms(), 1000);
    assert_eq!(app.send(Msg::PanelHover(true)), vec![Effect::Timer(TimerId::Reveal, 1000)]);
    assert!(app.saved());
    assert_eq!(app.s.config().behavior.reveal_delay.get(), 100);

    // Leaving before the wait is over calls the panel off, as before.
    assert_eq!(app.send(Msg::PanelHover(false)), vec![Effect::CancelTimer(TimerId::Reveal)]);
    app.send(Msg::Timer(TimerId::Reveal));
    assert!(!app.s.panel_shown());
}

// ── Being looked for ────────────────────────────────────────────────────────────

#[test]
fn starting_the_program_again_brings_up_its_settings_and_the_panel_with_them() {
    let mut app = App::new();
    assert!(!app.s.panel_shown());
    app.send(Msg::Summon);
    assert_eq!(app.s.settings, Some(SettingsTab::General));
    assert!(app.s.panel_shown(), "a panel that hides is on screen while its settings are");
    app.click(Target::SettingsTab(SettingsTab::About));
    app.send(Msg::Summon);
    assert_eq!(app.s.settings, Some(SettingsTab::About), "already open: left as it is");
}

// ── Questions ───────────────────────────────────────────────────────────────────

#[test]
fn a_question_can_be_declined_and_then_nothing_happens() {
    let mut app = App::new();
    app.settings_action("Закрыть Loftbar");
    assert_eq!(app.s.confirm, Some(Confirm::Quit));
    assert!(app.click(Target::ConfirmNo).is_empty());
    assert_eq!(app.s.confirm, None);
    assert!(app.agree().is_empty(), "a late yes answers nothing");
}

#[test]
fn clicking_past_a_question_or_pressing_escape_declines_it() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.settings_action("Сбросить настройки");
    assert!(app.click(Target::Switch(SwitchKey::Motion)).is_empty());
    assert_eq!(app.s.confirm, None);
    assert!(app.s.behavior.motion, "the click that declined did nothing else");

    app.settings_action("Сбросить настройки");
    app.send(Msg::Dismiss);
    assert_eq!(app.s.confirm, None);
    assert!(app.s.settings.is_some(), "escape put away the question, not the window behind it");
}

// ── Icons ───────────────────────────────────────────────────────────────────────

fn icon_index(icon: Icon) -> usize {
    Icon::FOLDER.iter().position(|i| *i == icon).expect("a folder icon")
}

#[test]
fn a_panel_folder_gets_the_icon_picked_for_it() {
    let mut app = App::new();
    app.context(Target::Tab(WORK));
    app.pick("Значок…");
    assert_eq!(app.s.menu.as_ref().map(|m| m.kind.clone()), Some(MenuKind::Icons(IconFor::Tab(WORK))));
    app.click(Target::IconChoice(icon_index(Icon::Star)));
    assert_eq!(app.s.folder(WORK).map(|f| f.icon), Some(Icon::Star));
    assert!(app.s.menu.is_none() && app.saved());
    assert_eq!(app.s.config().folders[1].icon, Some(Icon::Star));
}

#[test]
fn the_icon_picker_opens_from_the_folder_list_too() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.click(Target::FolderIcon(GAMES));
    app.click(Target::IconChoice(icon_index(Icon::Trophy)));
    assert_eq!(app.s.folder(GAMES).map(|f| f.icon), Some(Icon::Trophy));
    assert!(app.s.settings.is_some(), "the settings window stays");
}

#[test]
fn a_folder_inside_a_folder_can_wear_an_icon_of_its_own() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    assert!(app.labels_of_item("Отчёт.docx").iter().all(|l| l != "Значок…"), "files wear the icon of their kind");
    app.item_menu("Архив", "Значок…");
    app.click(Target::IconChoice(icon_index(Icon::Archive)));
    let dir = app.s.open_dir().expect("open");
    assert_eq!(app.s.icon_of(&dir, &dir_entry("Архив"), Icon::Work), Icon::Archive);
    assert_eq!(app.s.config().icons, vec![IconChoice { path: "C:\\Работа\\Архив".into(), icon: Icon::Archive, picture: None }]);

    // Back to the plain folder: the choice is forgotten rather than stored.
    app.item_menu("Архив", "Значок…");
    app.click(Target::IconChoice(icon_index(Icon::Dir)));
    assert!(app.s.config().icons.is_empty());
}

fn dir_entry(name: &str) -> Entry {
    dir(name)
}

impl App {
    fn labels_of_item(&mut self, name: &str) -> Vec<String> {
        self.context(Target::Item(name.into()));
        let labels = self.labels();
        self.send(Msg::Dismiss);
        labels
    }
}

#[test]
fn icon_choices_survive_a_restart() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.item_menu("Архив", "Значок…");
    app.click(Target::IconChoice(icon_index(Icon::Star)));
    let restarted = AppState::new(Config::from_toml(&app.s.config().to_toml()).expect("valid"), app.s.screen, Lang::Ru);
    assert_eq!(restarted.icon_of(Path::new("c:\\работа"), &dir("Архив"), Icon::Work), Icon::Star, "paths compare without case");
}

// ── Icon colour ─────────────────────────────────────────────────────────────────

#[test]
fn icons_pick_their_own_colour_until_one_is_chosen() {
    let mut app = App::new();
    assert_eq!(app.s.look.icon_color, IconColor::Auto);
    let auto = app.s.palette().icon;
    app.click(Target::Seg(SegKey::IconColor, 1));
    assert_eq!(app.s.look.icon_color, IconColor::Custom(auto), "the own colour starts from what was on screen");
    let marks = |app: &App| match app.s.menu.as_ref().map(|m| &m.kind) {
        Some(MenuKind::Colors { what: ColorFor::Icons, hsv, typing: None }) => *hsv,
        other => panic!("no colour picker: {other:?}"),
    };
    assert_eq!(marks(&app).color(), auto, "the marks stand on the colour in use");

    // Full strength, full brightness, and the hue a third of the way along: green.
    app.send(Msg::Drag { target: Target::ColorSpot, fraction: 1.0, spot: Point::new(1.0, 0.0) });
    app.send(Msg::Drag { target: Target::ColorHue, fraction: 1.0 / 3.0, spot: Point::new(1.0 / 3.0, 0.5) });
    assert_eq!(app.s.palette().icon, Rgba::rgb(0, 255, 0));
    // Down into black the hue is lost from the colour, and kept by the picker.
    app.send(Msg::Drag { target: Target::ColorSpot, fraction: 1.0, spot: Point::new(1.0, 1.0) });
    assert_eq!((app.s.palette().icon, marks(&app).h), (Rgba::BLACK, 120.0));
    assert!(app.s.menu.is_some() && app.saved(), "the picker stays open to try another");

    app.send(Msg::Dismiss);
    app.click(Target::Seg(SegKey::IconColor, 0));
    assert_eq!((app.s.look.icon_color, app.s.palette().icon), (IconColor::Auto, auto));
}

#[test]
fn a_colour_can_be_typed_as_hex_or_rgb() {
    let mut app = App::new();
    app.click(Target::Seg(SegKey::IconColor, 1));
    app.click(Target::ColorField);
    app.send(Msg::Edit(EditMsg::Changed("#FF80".into())));
    assert_ne!(app.s.palette().icon, Rgba::rgb(255, 128, 0), "half a colour changes nothing");
    app.send(Msg::Edit(EditMsg::Commit));
    assert!(matches!(app.s.menu.as_ref().map(|m| &m.kind), Some(MenuKind::Colors { typing: Some(_), .. })), "the field waits for a colour");

    app.send(Msg::Edit(EditMsg::Changed("#FF8000".into())));
    assert_eq!(app.s.palette().icon, Rgba::rgb(255, 128, 0), "applied as soon as it reads as a colour");
    app.send(Msg::Edit(EditMsg::Changed("rgb(10, 20, 30)".into())));
    app.send(Msg::Edit(EditMsg::Commit));
    assert_eq!(app.s.look.icon_color, IconColor::Custom(Rgba::rgb(10, 20, 30)));
    let marks = Hsv::of(Rgba::rgb(10, 20, 30));
    assert_eq!(app.s.menu.as_ref().map(|m| m.kind.clone()), Some(MenuKind::Colors { what: ColorFor::Icons, hsv: marks, typing: None }));
    assert_eq!(app.s.config().look.icon_color, IconColor::Custom(Rgba::rgb(10, 20, 30)));
}

#[test]
fn the_tint_and_the_accent_can_be_any_colour_and_a_colour_on_offer_takes_its_place_again() {
    let mut app = App::new();
    app.s.look.theme = Theme::Dark;
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Look));
    let offered = app.s.palette().tint;
    app.click(Target::Swatch(SwatchKey::Tint, Tint::ALL.len() as u8));
    assert!(matches!(app.s.menu.as_ref().map(|m| &m.kind), Some(MenuKind::Colors { what: ColorFor::Tint, .. })));
    assert_eq!((app.s.look.tint_own, app.s.palette().tint), (None, offered), "opening the picker changes nothing");

    app.send(Msg::Drag { target: Target::ColorHue, fraction: 0.0, spot: Point::default() });
    app.send(Msg::Drag { target: Target::ColorSpot, fraction: 1.0, spot: Point::new(1.0, 0.75) });
    assert_eq!(app.s.palette().tint, Rgba::rgb(64, 0, 0));
    assert_eq!(app.s.config().look.tint_own, Some(Hex(Rgba::rgb(64, 0, 0))));
    let scene = view::settings::build(&app.s, &MonoMeasure).expect("settings").scene;
    assert!(
        scene.nodes.iter().any(|n| matches!(n.paint, Paint::Fill { color, .. } if color == Rgba::rgb(64, 0, 0))),
        "shown among the tints"
    );

    app.send(Msg::Dismiss);
    app.click(Target::Swatch(SwatchKey::Accent, Accent::ALL.len() as u8));
    app.click(Target::ColorField);
    app.send(Msg::Edit(EditMsg::Changed("#00FF80".into())));
    assert_eq!(app.s.look.accent_own, Some(Hex(Rgba::rgb(0, 255, 128))));

    app.send(Msg::Dismiss);
    app.click(Target::Swatch(SwatchKey::Tint, 1));
    app.click(Target::Swatch(SwatchKey::Accent, 2));
    assert_eq!((app.s.look.tint, app.s.look.tint_own), (Tint::Graphite, None));
    assert_eq!((app.s.look.accent, app.s.look.accent_own), (Accent::Mint, None));
}

#[test]
fn the_interface_can_be_written_in_any_font_of_windows_and_given_the_standard_one_back() {
    let mut app = App::new();
    app.send(Msg::Fonts { system: vec!["Arial".into(), "Tahoma".into()], fetched: vec!["Inter".into()] });
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Look));
    let settings = |app: &App| view::settings::build(&app.s, &MonoMeasure).expect("settings").scene;
    assert!(!settings(&app).has_hit(&Target::Button(ButtonKey::FontReset)), "the standard font: nothing to give back");

    app.click(Target::Button(ButtonKey::Font));
    assert_eq!(menu_items(&app.s).len(), 3, "the standard one, and every family of Windows");
    app.pick("Tahoma");
    assert_eq!(app.s.config().look.family(), Some("Tahoma"));
    assert!(settings(&app).has_hit(&Target::Button(ButtonKey::FontReset)));
    app.pointer(PointerKind::Enter, Target::Button(ButtonKey::FontReset));
    app.send(Msg::Timer(TimerId::Tip));
    assert!(matches!(app.s.tip, Some(Tip::Hint { text: "Вернуть стандартный шрифт", .. })));

    app.click(Target::Button(ButtonKey::FontReset));
    assert_eq!((app.s.look.family(), app.s.look.font.clone()), (None, None));
    assert!(app.saved() && app.s.tip.is_none());

    // The size is part of the font: it has its slider, and goes back with the rest.
    app.send(Msg::Drag { target: Target::Range(RangeKey::FontSize), fraction: 1.0, spot: Point::default() });
    assert_eq!((app.s.config().look.font_size.get(), app.s.look.text_scale()), (130, 1.3));
    app.send(Msg::Drag { target: Target::Range(RangeKey::FontSize), fraction: 0.53, spot: Point::default() });
    assert_eq!(app.s.look.font_size.get(), 105, "in steps of five");
    assert!(settings(&app).has_hit(&Target::Button(ButtonKey::FontReset)) && settings(&app).has_text("105%"));
    app.click(Target::Button(ButtonKey::FontReset));
    assert_eq!(app.s.look.font_size.get(), 100);
    assert!(!settings(&app).has_hit(&Target::Button(ButtonKey::FontReset)));
}

#[test]
fn a_font_from_google_fonts_is_switched_on_and_off_and_chosen_among_those_fetched() {
    let mut app = App::new();
    app.send(Msg::Fonts { system: vec!["Tahoma".into()], fetched: Vec::new() });
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Look));
    app.click(Target::Button(ButtonKey::Font));
    app.pick("Tahoma");
    app.click(Target::Switch(SwitchKey::GoogleFonts));
    assert!(!app.s.look.google_fonts, "nothing was fetched: there is nothing to switch on");
    app.click(Target::Button(ButtonKey::GoogleFont));
    assert!(app.s.menu.is_none(), "and nothing to choose from");

    // A font arrives: it is the one in use, and the one of Windows waits behind it.
    app.send(Msg::Fonts { system: vec!["Tahoma".into()], fetched: vec!["Caveat".into(), "Inter".into()] });
    app.send(Msg::FontFetched(Ok("Caveat".into())));
    assert_eq!((app.s.look.family(), app.s.look.font.as_deref()), (Some("Caveat"), Some("Tahoma")));

    app.click(Target::Switch(SwitchKey::GoogleFonts));
    assert_eq!(app.s.look.family(), Some("Tahoma"), "switched off: as it was before");
    app.click(Target::Switch(SwitchKey::GoogleFonts));
    assert_eq!(app.s.look.family(), Some("Caveat"), "and on again: the one chosen last");

    app.click(Target::Button(ButtonKey::GoogleFont));
    assert_eq!(menu_items(&app.s).len(), 2, "every font that was fetched");
    app.pick("Inter");
    assert_eq!((app.s.config().look.google_font.as_deref(), app.s.config().look.google_fonts), (Some("Inter"), true));

    // The standard font is given back whole: the switch goes off with it, the fonts stay.
    app.click(Target::Button(ButtonKey::FontReset));
    assert_eq!((app.s.look.family(), app.s.look.google_fonts, app.s.look.google_font.as_deref()), (None, false, Some("Inter")));
    // One of Windows' own chosen while a fetched one is in use takes its place.
    app.click(Target::Switch(SwitchKey::GoogleFonts));
    app.click(Target::Button(ButtonKey::Font));
    app.pick("Tahoma");
    assert_eq!((app.s.look.family(), app.s.look.google_fonts), (Some("Tahoma"), false));
}

#[test]
fn a_font_is_fetched_from_google_fonts_by_a_link_typed_into_a_field() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Look));
    app.click(Target::Button(ButtonKey::FetchFont));
    app.send(Msg::Edit(EditMsg::Changed("  https://fonts.google.com/specimen/Inter  ".into())));
    let effects = app.send(Msg::Edit(EditMsg::Commit));
    assert_eq!(effects, vec![Effect::FetchFont("https://fonts.google.com/specimen/Inter".into())]);
    assert!(app.s.menu.is_none() && app.s.font_busy);
    app.click(Target::Button(ButtonKey::FetchFont));
    assert!(app.s.menu.is_none(), "one font at a time");

    app.send(Msg::Fonts { system: Vec::new(), fetched: vec!["Inter".into()] });
    app.send(Msg::FontFetched(Ok("Inter".into())));
    assert_eq!((app.s.look.family(), app.s.look.google_fonts, app.s.font_busy), (Some("Inter"), true, false));
    assert_eq!(app.toast_text(), "Шрифт установлен: Inter");
    assert!(app.saved());

    app.click(Target::Button(ButtonKey::FetchFont));
    app.send(Msg::Edit(EditMsg::Commit));
    assert!(app.s.menu.is_none() && !app.s.font_busy, "an empty field asks for nothing");
    app.send(Msg::FontFetched(Err(Failure::FontNotFetched)));
    assert_eq!(app.toast_text(), "Не удалось скачать шрифт");
}

#[test]
fn settings_from_another_machine_have_their_font_fetched_again_once() {
    let mut cfg = Config::default();
    (cfg.look.google_font, cfg.look.google_fonts) = (Some("Inter".into()), true);
    let mut app = App { s: AppState::new(cfg, Size::new(1440.0, 810.0), Lang::Ru), effects: Vec::new(), held: Mods::default() };
    let asked = app.send(Msg::Fonts { system: vec!["Arial".into()], fetched: Vec::new() });
    assert_eq!(asked, vec![Effect::FetchFont("Inter".into())]);
    app.send(Msg::FontFetched(Err(Failure::FontNotFetched)));
    assert!(app.send(Msg::Fonts { system: vec!["Arial".into()], fetched: Vec::new() }).is_empty(), "asked once, not at every turn");
    assert_eq!(app.s.look.google_font.as_deref(), Some("Inter"), "the choice is kept for when the font can be had");

    // A font of Windows that is missing here is nobody's to fetch; nor is one from
    // Google Fonts that is switched off.
    let mut cfg = Config::default();
    (cfg.look.font, cfg.look.google_font) = (Some("Some Corporate Sans".into()), Some("Inter".into()));
    let mut app = App { s: AppState::new(cfg, Size::new(1440.0, 810.0), Lang::Ru), effects: Vec::new(), held: Mods::default() };
    assert!(app.send(Msg::Fonts { system: vec!["Arial".into()], fetched: Vec::new() }).is_empty());
}

#[test]
fn a_folder_windows_keeps_for_the_user_can_leave_the_list_and_is_never_deleted_from_the_disk() {
    let mut app = App::new();
    app.send(Msg::SystemFolders(vec!["C:\\Работа".into(), "C:\\Users\\me\\Desktop".into()]));
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Folders));
    app.context(Target::FolderRow(WORK));
    let delete = menu_items(&app.s).into_iter().find(|item| item.label == "Удалить папку…").expect("the item is there");
    assert!(!delete.enabled, "greyed out: this one is not ours to delete");
    // Even asked for outright, nothing is deleted and nothing is asked.
    let effects = app.send(Msg::Pointer(Pointer {
        kind: PointerKind::Click,
        target: Target::MenuItem(3),
        at: Point::default(),
        rect: Rect::default(),
        mods: Mods::default(),
    }));
    assert!(effects.iter().all(|effect| !matches!(effect, Effect::Fs(_))) && app.s.confirm.is_none());

    app.context(Target::FolderRow(GAMES));
    assert!(menu_items(&app.s).iter().any(|item| item.label == "Удалить папку…" && item.enabled), "an ordinary folder can be");
}

#[test]
fn an_icon_that_was_chosen_can_be_given_back_and_the_button_says_so() {
    let mut app = App::new();
    let usual = app.s.folder(WORK).expect("work").icon;
    let picker = |app: &App| view::menu::build(&app.s, &MonoMeasure).expect("the icons").scene;
    app.context(Target::Tab(WORK));
    app.pick("Значок…");
    assert!(!picker(&app).has_hit(&Target::IconReset), "nothing was chosen: there is nothing to give back");
    app.click(Target::IconChoice(7));
    assert_ne!(app.s.folder(WORK).expect("work").icon, usual);

    app.context(Target::Tab(WORK));
    app.pick("Значок…");
    assert!(picker(&app).has_hit(&Target::IconReset));
    app.pointer(PointerKind::Enter, Target::IconReset);
    app.send(Msg::Timer(TimerId::Tip));
    assert!(matches!(app.s.tip, Some(Tip::Hint { text: "Вернуть обычный значок", .. })), "said even though a menu is open");
    app.click(Target::IconReset);
    let folder = app.s.folder(WORK).expect("work");
    assert_eq!((folder.icon, folder.own_icon, folder.picture.clone()), (usual, false, None));
    assert!(app.s.menu.is_none() && app.s.tip.is_none() && app.saved());
    assert_eq!(app.s.config().folders.iter().find(|f| f.title == "Работа").and_then(|f| f.icon), None, "nothing is kept of the choice");

    // A picture of one's own is given back the same way, and so is the icon of a folder inside.
    app.send(Msg::Pictures(vec!["0123456789abcdef.png".into()]));
    app.context(Target::Tab(WORK));
    app.pick("Значок…");
    app.click(Target::PictureChoice(0));
    assert!(app.s.folder(WORK).is_some_and(|f| f.picture.is_some()));
    app.context(Target::Tab(WORK));
    app.pick("Значок…");
    app.click(Target::IconReset);
    assert!(app.s.folder(WORK).is_some_and(|f| f.picture.is_none() && !f.own_icon));
}

// ── Language ────────────────────────────────────────────────────────────────────

#[test]
fn the_interface_speaks_the_chosen_language_at_once() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.click(Target::Button(ButtonKey::Language));
    assert!(app.labels().contains(&"Как в Windows".to_owned()) && app.labels().contains(&"Deutsch".to_owned()));
    app.pick("English");
    assert_eq!(app.s.language, Language::En);
    app.context(Target::Panel);
    assert!(app.labels().contains(&"Add a folder…".to_owned()));
    assert!(app.saved());
    assert_eq!(app.s.config().language, Language::En);
}

#[test]
fn following_windows_means_its_language() {
    let mut app = App::new();
    app.s.system_lang = Lang::De;
    app.context(Target::Panel);
    assert!(app.labels().contains(&"Leisteneinstellungen".to_owned()), "{:?}", app.labels());
}

// ── Carrying folders ────────────────────────────────────────────────────────────

fn tab_slot(app: &App, id: TabId) -> Slot {
    view::panel::slots(&app.s, &MonoMeasure).into_iter().find(|slot| slot.id == id).expect("on the panel")
}

fn grab_tab(app: &mut App, id: TabId) -> Slot {
    let slot = tab_slot(app, id);
    let rect = Rect::new(slot.start, 2.0, slot.len, 44.0);
    app.send(Msg::Grab { surface: Surface::Panel, target: Target::Tab(id), at: Point::new(slot.start + 10.0, 20.0), rect });
    slot
}

#[test]
fn a_folder_dragged_past_its_neighbour_takes_its_place() {
    let mut app = App::new();
    let games = grab_tab(&mut app, GAMES);
    assert!(app.s.panel_shown() && app.s.busy(), "the panel stays out while a folder is in hand");
    let work = tab_slot(&app, WORK);

    // Not yet past the middle of the neighbour: the order holds.
    app.send(Msg::Carry { at: Point::new(games.start + 10.0 + 20.0, 20.0) });
    assert_eq!(order(&app), ["Игры", "Работа", "Медиа"]);

    // Its middle crosses the neighbour's middle.
    let travel = work.start + work.len / 2.0 - (games.start + games.len / 2.0) + 2.0;
    app.send(Msg::Carry { at: Point::new(games.start + 10.0 + travel, 20.0) });
    assert_eq!(order(&app), ["Работа", "Игры", "Медиа"]);
    assert!(!app.saved(), "saved once, when the folder is let go");

    app.send(Msg::Release);
    assert_eq!(app.s.drag, None);
    assert!(app.saved());
}

#[test]
fn a_folder_can_be_dragged_to_either_end() {
    let mut app = App::new();
    grab_tab(&mut app, GAMES);
    app.send(Msg::Carry { at: Point::new(5000.0, 20.0) });
    assert_eq!(order(&app), ["Работа", "Медиа", "Игры"]);
    app.send(Msg::Carry { at: Point::new(-5000.0, 20.0) });
    assert_eq!(order(&app), ["Игры", "Работа", "Медиа"]);
}

#[test]
fn dragging_on_the_panel_can_be_switched_off() {
    let mut app = App::new();
    app.click(Target::Switch(SwitchKey::DragReorder));
    grab_tab(&mut app, GAMES);
    assert_eq!(app.s.drag, None);
}

#[test]
fn a_side_panel_is_dragged_along_its_height() {
    let mut app = App::new();
    app.s.look.position = Position::Left;
    let slot = tab_slot(&app, GAMES);
    let rect = Rect::new(4.0, slot.start, 168.0, slot.len);
    app.send(Msg::Grab { surface: Surface::Panel, target: Target::Tab(GAMES), at: Point::new(20.0, slot.start + 5.0), rect });
    app.send(Msg::Carry { at: Point::new(20.0, 5000.0) });
    assert_eq!(order(&app), ["Работа", "Медиа", "Игры"]);
}

#[test]
fn folders_are_reordered_in_the_settings_list_whatever_the_panel_switch_says() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Folders));
    app.click(Target::Switch(SwitchKey::DragReorder));
    let slots = view::settings::folder_slots(&app.s, &MonoMeasure);
    let rect = Rect::new(16.0, slots[2].start, 300.0, slots[2].len);
    app.send(Msg::Grab {
        surface: Surface::Settings,
        target: Target::FolderRow(TabId(2)),
        at: Point::new(60.0, slots[2].start + 8.0),
        rect,
    });
    app.send(Msg::Carry { at: Point::new(60.0, slots[0].start) });
    assert_eq!(order(&app), ["Медиа", "Игры", "Работа"]);
    app.send(Msg::Release);
    assert!(app.s.settings.is_some() && app.saved());
}

#[test]
fn letting_go_elsewhere_or_pressing_escape_ends_the_drag() {
    let mut app = App::new();
    grab_tab(&mut app, GAMES);
    app.send(Msg::Dismiss);
    assert_eq!(app.s.drag, None);
    grab_tab(&mut app, GAMES);
    app.send(Msg::Deactivated);
    assert_eq!(app.s.drag, None);
}

// ── Dropping from outside ───────────────────────────────────────────────────────

#[test]
fn folders_dropped_on_the_panel_are_added_to_it() {
    let mut app = App::new();
    let effects = app.send(Msg::FoldersDropped(vec!["D:\\Музыка".into(), "C:\\Игры".into(), "D:\\Фильмы".into()]));
    assert_eq!(order(&app), ["Работа", "Медиа", "Музыка", "Игры", "Фильмы"], "one already there moves to the end, as when pinned again");
    assert_eq!(app.s.folders.len(), 5, "no duplicate of the folder already known");
    assert!(effects.contains(&Effect::SaveConfig));
    assert_eq!(app.s.folders.iter().find(|f| f.title == "Музыка").map(|f| f.icon), Some(Icon::Note));
}

// ── Import and export ───────────────────────────────────────────────────────────

fn foreign_config() -> Config {
    let mut cfg = Config { language: Language::De, ..Config::default() };
    cfg.look.position = Position::Right;
    cfg.behavior.motion = false;
    cfg.folders = vec![FolderConfig {
        path: "E:\\Neu".into(),
        title: "Neu".into(),
        icon: Some(Icon::Star),
        pinned: true,
        id: None,
        picture: None,
        query: None,
    }];
    cfg.icons = vec![
        IconChoice { path: "E:\\Neu\\Unter".into(), icon: Icon::Flag, picture: None },
        IconChoice { path: "relative".into(), icon: Icon::Flag, picture: None },
    ];
    cfg
}

#[test]
fn importing_replaces_settings_and_folders_and_can_be_undone() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let before = app.s.config();
    app.send(Msg::Imported(Some(foreign_config())));
    assert_eq!(order(&app), ["Neu"]);
    assert_eq!((app.s.language, app.s.look.position, app.s.behavior.motion), (Language::De, Position::Right, false));
    assert_eq!(app.s.icon_choices.len(), 1, "a choice for a relative path is dropped");
    assert_eq!(app.s.open, None, "the open window named a folder that is gone");
    assert_eq!(app.toast_text(), "Einstellungen importiert", "in the language just imported");
    assert!(app.saved() && app.effects.contains(&Effect::CountDir { tab: TabId(0), dir: "E:\\Neu".into(), id: None, again: false }));

    app.click(Target::Undo);
    assert_eq!(app.s.config(), before);
}

#[test]
fn a_file_that_is_not_settings_changes_nothing() {
    let mut app = App::new();
    let before = app.s.config();
    app.send(Msg::Imported(None));
    assert_eq!(app.s.config(), before);
    assert_eq!(app.toast_text(), "Файл настроек не удалось прочитать");
    assert!(app.s.toast.as_ref().is_some_and(|t| t.undo.is_none()));
}

#[test]
fn a_finished_export_is_announced() {
    let mut app = App::new();
    app.send(Msg::Exported(true));
    assert_eq!(app.toast_text(), "Настройки сохранены в файл");
    app.s.toast = None;
    app.send(Msg::Exported(false));
    assert_eq!(app.s.toast, None, "the shell says what went wrong itself");
}

#[test]
fn the_shell_can_say_something_in_its_own_words() {
    let mut app = App::new();
    app.send(Msg::Notice("Не удалось открыть: нет программы".into()));
    assert_eq!(app.toast_text(), "Не удалось открыть: нет программы");
}

// ── Updates ─────────────────────────────────────────────────────────────────────

#[test]
fn the_application_looks_for_a_new_version_when_it_starts_and_then_now_and_again() {
    let mut app = App::new();
    let effects = app.send(Msg::Started);
    assert!(effects.contains(&Effect::CheckUpdate { manual: false }));
    assert!(effects.contains(&Effect::Timer(TimerId::UpdateCheck, UPDATE_TICK_MS)));
    assert_eq!(app.s.update, UpdateState::Unknown, "a quiet look does not say it is looking");
    let again = app.send(Msg::Timer(TimerId::UpdateCheck));
    assert_eq!(again, vec![Effect::CheckUpdate { manual: false }, Effect::Timer(TimerId::UpdateCheck, UPDATE_TICK_MS)]);
}

#[test]
fn with_the_daily_check_off_it_looks_only_when_asked() {
    let mut app = App::new();
    app.s.behavior.check_updates = false;
    assert!(!app.send(Msg::Started).contains(&Effect::CheckUpdate { manual: false }));
    assert_eq!(app.send(Msg::Timer(TimerId::UpdateCheck)), vec![Effect::Timer(TimerId::UpdateCheck, UPDATE_TICK_MS)]);
    assert_eq!(app.click(Target::Button(ButtonKey::Update)), vec![Effect::CheckUpdate { manual: true }]);
    assert_eq!(app.s.update, UpdateState::Checking);
    assert!(app.click(Target::Button(ButtonKey::Update)).is_empty(), "one check at a time");
}

#[test]
fn a_new_version_waits_for_the_user_unless_updates_are_automatic() {
    let mut app = App::new();
    assert!(app.send(Msg::UpdateFound(Some("1.2.3".into()))).is_empty());
    assert_eq!(app.s.update, UpdateState::Available("1.2.3".into()));
    assert_eq!(app.click(Target::Button(ButtonKey::Update)), vec![Effect::InstallUpdate]);
    assert_eq!(app.s.update, UpdateState::Downloading("1.2.3".into()));

    let mut auto = App::new();
    auto.s.behavior.auto_update = true;
    assert_eq!(auto.send(Msg::UpdateFound(Some("1.2.3".into()))), vec![Effect::InstallUpdate]);
}

#[test]
fn a_version_already_found_is_not_looked_for_again_behind_the_users_back() {
    let mut app = App::new();
    app.send(Msg::UpdateFound(Some("1.2.3".into())));
    assert_eq!(app.send(Msg::Timer(TimerId::UpdateCheck)), vec![Effect::Timer(TimerId::UpdateCheck, UPDATE_TICK_MS)]);
    assert_eq!(app.s.update, UpdateState::Available("1.2.3".into()));
}

#[test]
fn switching_automatic_updates_on_installs_the_version_already_found() {
    let mut app = App::new();
    app.send(Msg::UpdateFound(Some("1.2.3".into())));
    assert!(app.click(Target::Switch(SwitchKey::AutoUpdate)).contains(&Effect::InstallUpdate));
}

#[test]
fn no_news_and_bad_news_are_both_told() {
    let mut app = App::new();
    app.send(Msg::UpdateFound(None));
    assert_eq!(app.s.update, UpdateState::Current);
    app.send(Msg::UpdateFailed("нет сети".into()));
    assert_eq!(app.s.update, UpdateState::Failed("нет сети".into()));
    assert_eq!(app.click(Target::Button(ButtonKey::Update)), vec![Effect::CheckUpdate { manual: true }], "and can be tried again");
}

#[test]
fn an_automatic_update_restarts_only_when_nothing_is_open() {
    let mut app = App::new();
    app.s.behavior.auto_update = true;
    app.open_with(WORK, work_files());
    app.send(Msg::UpdateFound(Some("1.2.3".into())));
    assert!(!app.send(Msg::UpdateInstalled).contains(&Effect::Restart), "not under the user's hands");
    assert!(!app.send(Msg::PanelHover(true)).contains(&Effect::Restart));
    assert_eq!(app.click(Target::Tab(WORK)), vec![Effect::Restart], "the moment the folder closes");
    assert!(!app.send(Msg::PanelHover(false)).contains(&Effect::Restart), "once");
}

#[test]
fn an_update_asked_for_by_hand_restarts_at_once() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.send(Msg::UpdateFound(Some("1.2.3".into())));
    app.click(Target::Button(ButtonKey::Update));
    assert_eq!(app.send(Msg::UpdateInstalled), vec![Effect::Restart]);
}

// ── Odds and ends ───────────────────────────────────────────────────────────────

#[test]
fn an_icon_nobody_chose_follows_the_name_and_a_chosen_one_stays() {
    let mut app = App::new();
    assert_eq!(app.s.folder(WORK).map(|f| (f.icon, f.own_icon)), Some((Icon::Work, false)));
    app.context(Target::Tab(WORK));
    app.pick("Переименовать");
    app.send(Msg::Edit(EditMsg::Changed("Музыка".into())));
    app.send(Msg::Edit(EditMsg::Commit));
    assert_eq!(app.s.folder(WORK).map(|f| f.icon), Some(Icon::Note), "renamed: the icon goes with the name");
    assert_eq!(app.s.config().folders[1].icon, None, "and nothing is written down for it");

    app.context(Target::Tab(WORK));
    app.pick("Значок…");
    app.click(Target::IconChoice(icon_index(Icon::Dir)));
    app.context(Target::Tab(WORK));
    app.pick("Переименовать");
    app.send(Msg::Edit(EditMsg::Changed("Игры 2".into())));
    app.send(Msg::Edit(EditMsg::Commit));
    assert_eq!(app.s.folder(WORK).map(|f| (f.icon, f.own_icon)), Some((Icon::Dir, true)), "chosen, even if it is the plain folder");
}

#[test]
fn things_can_be_shown_in_file_explorer() {
    let mut app = App::new();
    app.context(Target::Tab(GAMES));
    assert_eq!(app.pick("Открыть в Проводнике"), vec![Effect::Open("C:\\Игры".into())]);
    app.open_with(WORK, work_files());
    assert_eq!(app.item_menu("Отчёт.docx", "Показать в Проводнике"), vec![Effect::Reveal("C:\\Работа\\Отчёт.docx".into())]);
}

#[test]
fn a_scroll_bar_scrolls_its_own_surface() {
    let mut app = App::with_folders(40);
    app.click(Target::ListAll);
    let max = view::menu::scroll_info(&app.s, &MonoMeasure).max;
    assert!(max > 0.0);
    app.send(Msg::Drag { target: Target::ScrollBar(Surface::Menu), fraction: 1.0, spot: Point::default() });
    assert_eq!(app.s.menu.as_ref().map(|m| m.scroll), Some(max));
    app.send(Msg::Drag { target: Target::ScrollBar(Surface::Menu), fraction: 0.0, spot: Point::default() });
    assert_eq!(app.s.menu.as_ref().map(|m| m.scroll), Some(0.0));
    assert!(app.s.menu.is_some(), "pressing the bar is not clicking away from the menu");
}

// ── Names the panel does not show in full ───────────────────────────────────────

fn long_named() -> App {
    let mut app = App::new();
    app.s.folders[1].title = "Очень длинное название рабочей папки".into();
    app
}

#[test]
fn a_long_name_is_cut_short_on_the_panel_and_said_in_full_by_a_tooltip() {
    let mut app = long_named();
    let scene = view::panel::build(&app.s, &MonoMeasure).scene;
    assert!(scene.has_text("Очень длинное название р…") && !scene.has_text("Очень длинное название рабочей папки"));

    assert_eq!(app.pointer(PointerKind::Enter, Target::Tab(WORK)), vec![Effect::Timer(TimerId::Tip, TIP_MS)]);
    assert_eq!(app.s.tip, None, "not before the pointer has rested");
    app.send(Msg::Timer(TimerId::Tip));
    assert_eq!(app.s.tip, Some(Tip::Name(WORK)));

    assert_eq!(app.pointer(PointerKind::Enter, Target::Tab(GAMES)), vec![Effect::CancelTimer(TimerId::Tip)]);
    assert_eq!(app.s.tip, None, "a name shown in full needs no tooltip");
}

#[test]
fn hidden_names_are_all_said_by_tooltips() {
    let mut app = App::new();
    app.s.behavior.names = false;
    app.pointer(PointerKind::Enter, Target::Tab(GAMES));
    app.send(Msg::Timer(TimerId::Tip));
    assert_eq!(app.s.tip, Some(Tip::Name(GAMES)));
    app.send(Msg::PanelHover(false));
    assert_eq!(app.s.tip, None, "gone with the pointer");
}

#[test]
fn a_click_takes_the_tooltip_away_and_nothing_is_said_over_an_open_folder() {
    let mut app = long_named();
    app.pointer(PointerKind::Enter, Target::Tab(WORK));
    app.send(Msg::Timer(TimerId::Tip));
    app.click(Target::Tab(WORK));
    assert_eq!(app.s.tip, None);
    app.pointer(PointerKind::Enter, Target::Tab(WORK));
    assert_eq!(app.s.tip_for, None, "the folder window is open: no tooltip over it");
}

#[test]
fn the_buttons_of_a_folder_window_say_what_they_do_and_one_hint_leads_to_the_next() {
    let mut app = App::new();
    app.click(Target::Tab(WORK));
    let by = Rect::new(90.0, 2.0, 44.0, 44.0);
    assert_eq!(app.pointer(PointerKind::Enter, Target::SortButton), vec![Effect::Timer(TimerId::Tip, TIP_MS)]);
    assert_eq!(app.s.tip, None, "not before the pointer has rested");
    app.send(Msg::Timer(TimerId::Tip));
    assert_eq!(app.s.tip, Some(Tip::Hint { text: "Сортировка", by }));

    assert_eq!(app.pointer(PointerKind::Enter, Target::NewFolder), vec![Effect::CancelTimer(TimerId::Tip)]);
    assert_eq!(app.s.tip, Some(Tip::Hint { text: "Новая папка", by }), "said at once: the pause was before the first");
    app.send(Msg::PointerLeft);
    assert_eq!((&app.s.tip, &app.s.tip_for), (&None, &None), "gone with the pointer");

    app.pointer(PointerKind::Enter, Target::SearchButton);
    app.send(Msg::Timer(TimerId::Tip));
    assert_eq!(app.s.tip, Some(Tip::Hint { text: "Поиск", by }));
    app.click(Target::SearchButton);
    assert_eq!(app.s.tip, None, "a click takes it away");
    app.pointer(PointerKind::Enter, Target::SearchButton);
    assert_eq!(app.s.tip_for, None, "the field the words are typed in says nothing about itself");
}

#[test]
fn a_folder_window_shows_its_entries_as_icons_large_or_as_a_table_and_remembers_which() {
    let mut app = App::new();
    let sized = |name: &str, size, modified| Entry {
        size, modified, type_name: "Текстовый документ".into(), zone: 3 * 3600, ..file(name)
    };
    app.open_with(WORK, vec![sized("б.txt", 3_145_728, 1_757_243_100), sized("а.txt", 10, 0), dir("Я")]);
    let scene = |app: &App| view::flyout::build(&app.s, &MonoMeasure).expect("a folder window").scene;
    let small = scene(&app).hit_rect(&Target::Item("а.txt".into()));

    // Ctrl with the wheel makes the icons larger, a step at a time.
    (0..5).for_each(|_| drop(app.send(Msg::Zoom { surface: Surface::Flyout, closer: true })));
    let large = scene(&app).hit_rect(&Target::Item("а.txt".into()));
    assert!(large.h > small.h + 40.0 && large.w > small.w, "{small:?} {large:?}");
    assert_eq!((app.s.config().behavior.view, app.s.config().behavior.icon_size.get()), (ViewMode::Icons, 100));

    app.click(Target::ViewButton);
    app.pick("Таблица");
    assert!(matches!(app.s.menu, Some(Menu { kind: MenuKind::View, .. })), "the choice stays open for what sizes the view");
    app.send(Msg::Dismiss);
    let table = scene(&app);
    let line = table.hit_rect(&Target::Item("б.txt".into()));
    assert!(line.h < small.h && line.w > 500.0, "one entry to a line: {line:?}");
    assert!(table.has_text("3,0 МБ") && table.has_text("Текстовый документ") && table.has_text("07.09.2025 14:05"), "what a table is for");
    assert!(table.has_text("Дата изменения") && table.has_text("Размер"), "the columns are titled");

    // A title orders by its column; the same title again turns the order round.
    app.click(Target::Column(SortBy::Size));
    assert_eq!((app.s.behavior.sort, app.s.behavior.sort_desc), (SortBy::Size, false));
    app.click(Target::Column(SortBy::Size));
    assert_eq!((app.s.behavior.sort, app.s.behavior.sort_desc), (SortBy::Size, true));
    let names = app.open().shown().iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    assert_eq!(names, ["Я", "б.txt", "а.txt"]);
}

#[test]
fn each_button_of_a_folder_window_can_be_put_away() {
    let mut app = App::new();
    app.click(Target::Tab(WORK));
    let shown = |app: &App, target: Target| view::flyout::build(&app.s, &MonoMeasure).expect("a folder window").scene.has_hit(&target);
    for (key, target) in [
        (SwitchKey::SearchButton, Target::SearchButton),
        (SwitchKey::SortButton, Target::SortButton),
        (SwitchKey::ViewButton, Target::ViewButton),
        (SwitchKey::NewFolderButton, Target::NewFolder),
    ] {
        assert!(shown(&app, target.clone()), "all are there to begin with");
        app.click(Target::Switch(key));
        assert!(!shown(&app, target.clone()) && app.saved());
    }
    // What a button did is still a key away.
    app.key_with(Key::Char('f'), CTRL);
    assert!(app.s.open.as_ref().is_some_and(|open| open.search.is_some()));
}

#[test]
fn tooltips_and_shortening_can_each_be_switched_off() {
    let mut app = long_named();
    app.click(Target::Switch(SwitchKey::Tooltips));
    app.pointer(PointerKind::Enter, Target::Tab(WORK));
    assert_eq!(app.s.tip_for, None);

    app.click(Target::Switch(SwitchKey::Shorten));
    assert!(view::panel::build(&app.s, &MonoMeasure).scene.has_text("Очень длинное название рабочей папки"));
    app.click(Target::Switch(SwitchKey::Shorten));
    app.send(Msg::Drag { target: Target::Range(RangeKey::NameLimit), fraction: 0.0, spot: Point::default() });
    assert_eq!(app.s.behavior.name_limit.get(), 6);
    assert!(view::panel::build(&app.s, &MonoMeasure).scene.has_text("Очень…"));
}

// ── Searching and sorting ───────────────────────────────────────────────────────

fn searching(words: &str) -> App {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::SearchButton);
    app.send(Msg::Edit(EditMsg::Changed(words.into())));
    app
}

fn found(names: &[&str]) -> Vec<Entry> {
    names.iter().map(|name| file(name)).collect()
}

#[test]
fn typing_in_the_search_field_searches_once_the_typing_pauses() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::SearchButton);
    assert!(app.open().search.as_ref().is_some_and(|s| s.typing && s.query.is_empty()));
    assert_eq!(app.open().shown().len(), 3, "nothing typed yet: the folder as it is");

    let effects = app.send(Msg::Edit(EditMsg::Changed("отч".into())));
    assert_eq!(effects, vec![Effect::Timer(TimerId::Search, SEARCH_PAUSE_MS)]);
    assert!(app.open().shown().is_empty() && app.open().searched(), "searching: nothing to show yet");
    assert_eq!(app.send(Msg::Timer(TimerId::Search)), vec![Effect::Search { dir: "C:\\Работа".into(), query: "отч".into() }]);

    app.send(Msg::Found {
        dir: "C:\\Работа".into(), query: "отч".into(), entries: found(&["Архив\\2024\\Отчёт.docx", "Отчёт.docx"])
    });
    let shown: Vec<_> = app.open().shown().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(shown, ["Отчёт.docx", "Архив\\2024\\Отчёт.docx"], "of two with one name, the nearer first");
}

#[test]
fn an_answer_to_words_since_changed_or_to_another_folder_is_dropped() {
    let mut app = searching("отч");
    app.send(Msg::Edit(EditMsg::Changed("отчёт".into())));
    app.send(Msg::Found { dir: "C:\\Работа".into(), query: "отч".into(), entries: found(&["Отчёт.docx"]) });
    assert_eq!(app.open().search.as_ref().and_then(|s| s.found.clone()), None);
    app.send(Msg::Found { dir: "C:\\Игры".into(), query: "отчёт".into(), entries: found(&["x"]) });
    assert_eq!(app.open().search.as_ref().and_then(|s| s.found.clone()), None);
}

#[test]
fn what_a_search_found_can_be_opened_but_not_changed_from_there() {
    let mut app = searching("отч");
    let entries = vec![file("Архив\\2024\\Отчёт.docx"), dir("Архив\\Отчёты")];
    app.send(Msg::Found { dir: "C:\\Работа".into(), query: "отч".into(), entries });
    app.context(Target::Item("Архив\\2024\\Отчёт.docx".into()));
    assert_eq!(app.labels(), ["Открыть", "Быстрый просмотр", "Копировать", "Показать в Проводнике", "Копировать путь", "Свойства"]);
    assert_eq!(app.pick("Показать в Проводнике"), vec![Effect::Reveal("C:\\Работа\\Архив\\2024\\Отчёт.docx".into())]);

    // A folder that was found is entered where it lies, and the search is over.
    app.click(Target::Item("Архив\\Отчёты".into()));
    assert_eq!(app.open().rel, ["Архив", "Отчёты"]);
    assert_eq!(app.open().search, None);
}

#[test]
fn clearing_the_search_brings_the_folder_back_and_gives_the_search_up() {
    let mut app = searching("отч");
    let effects = app.click(Target::SearchClear);
    assert!(effects.contains(&Effect::StopSearch));
    assert_eq!((app.open().search.clone(), app.open().shown().len()), (None, 3));

    // Escape puts the search away before it closes the window.
    let mut app = searching("отч");
    app.send(Msg::Dismiss);
    assert!(app.s.open.as_ref().is_some_and(|o| o.search.is_none()));

    // A search nobody waits for is given up, however the folder window went away.
    let mut app = searching("отч");
    assert!(app.click(Target::Tab(GAMES)).contains(&Effect::StopSearch), "another folder was opened");
    let mut app = searching("отч");
    assert!(app.send(Msg::Edit(EditMsg::Changed("  ".into()))).contains(&Effect::StopSearch), "nothing is looked for any more");
    assert_eq!(app.send(Msg::Timer(TimerId::Search)), vec![], "and nothing is searched for");
}

#[test]
fn a_new_folder_ends_the_search_so_that_it_can_be_seen_and_named() {
    let mut app = searching("отч");
    app.send(Msg::Found { dir: "C:\\Работа".into(), query: "отч".into(), entries: found(&["Отчёт.docx"]) });
    let effects = app.click(Target::NewFolder);
    assert!(effects.iter().any(|e| matches!(e, Effect::Fs(FsRequest::MakeDir { .. }))));
    assert_eq!(app.open().search, None);
}

#[test]
fn a_folder_too_long_to_show_whole_is_read_again_when_the_order_changes() {
    let mut app = App::new();
    app.click(Target::Tab(WORK));
    app.send(Msg::Listed { dir: "C:\\Работа".into(), result: Ok(work_files()), total: 9000 });
    app.click(Target::SortButton);
    assert!(app.pick("Размер").contains(&Effect::ListDir("C:\\Работа".into())));

    // One that is shown whole is only put in the new order.
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::SortButton);
    assert!(!app.pick("Размер").iter().any(|e| matches!(e, Effect::ListDir(_))));
}

#[test]
fn leaving_the_field_keeps_what_was_found_and_an_empty_field_ends_the_search() {
    let mut app = searching("отч");
    app.send(Msg::Edit(EditMsg::Commit));
    assert!(app.open().search.as_ref().is_some_and(|s| !s.typing && s.query == "отч"));
    app.click(Target::SearchButton);
    app.send(Msg::Edit(EditMsg::Changed(String::new())));
    // The click on the cross takes the keyboard from the field first: the cross must
    // still be there when the click itself arrives, and must close the search.
    app.send(Msg::Edit(EditMsg::Blur));
    let header = view::flyout::build(&app.s, &MonoMeasure).expect("open").scene;
    assert!(header.has_hit(&Target::SearchClear), "the cross has not gone from under the pointer");
    app.click(Target::SearchClear);
    assert_eq!(app.open().search, None);

    // An empty search left alone goes away with the next click elsewhere, or with Enter.
    app.click(Target::SearchButton);
    app.send(Msg::Edit(EditMsg::Blur));
    app.click(Target::Flyout);
    assert_eq!(app.open().search, None);
    app.click(Target::SearchButton);
    app.send(Msg::Edit(EditMsg::Commit));
    assert_eq!(app.open().search, None);
}

#[test]
fn the_folder_window_can_be_sorted_and_remembers_how() {
    let mut app = App::new();
    let sized = |name: &str, size| Entry { size, ..file(name) };
    app.open_with(WORK, vec![sized("б.txt", 30), sized("а.txt", 10), dir("Я"), sized("в.txt", 20)]);
    let names = |app: &App| app.open().shown().iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&app), ["Я", "а.txt", "б.txt", "в.txt"], "by name to begin with");

    // The menu stays open: what a folder is ordered by is chosen a thing after another.
    app.click(Target::SortButton);
    app.pick("Размер");
    assert_eq!(names(&app), ["Я", "а.txt", "в.txt", "б.txt"]);
    app.pick("По убыванию");
    assert_eq!(names(&app), ["Я", "б.txt", "в.txt", "а.txt"]);
    assert!(app.saved());
    assert_eq!((app.s.config().behavior.sort, app.s.config().behavior.sort_desc), (SortBy::Size, true));
    app.pick("По возрастанию");
    assert_eq!(names(&app), ["Я", "а.txt", "в.txt", "б.txt"]);
    let offered = menu_items(&app.s).len();
    let orders = menu_items(&app.s).iter().filter(|item| item.column == 0).count();
    assert_eq!(orders, SortBy::ALL.len() + 2 + 3, "every order File Explorer offers, the two directions, and where folders stand");
    assert_eq!(offered - orders, 2 + SortBy::ALL.len() + 1, "and beside them what entries are gathered by");
    // The size of pictures is not in a listing: the folder is read again for it.
    let effects = app.pick("Размеры");
    assert!(effects.contains(&Effect::ListDir("C:\\Работа".into())), "{effects:?}");
    app.pick("Размер");
    app.pick("По убыванию");
    app.send(Msg::Dismiss);

    // The next folder opens in the same order.
    app.click(Target::Tab(GAMES));
    app.list(vec![sized("1", 1), sized("2", 2)]);
    assert_eq!(names(&app), ["2", "1"]);
}

// ── Small things of the panel and the folder window ─────────────────────────────

#[test]
fn properties_are_asked_of_windows_for_the_item_itself() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    assert!(app.item_menu("Отчёт.docx", "Свойства").contains(&Effect::Properties("C:\\Работа\\Отчёт.docx".into())));
    assert!(app.s.open.is_none(), "the folder window does not lie over the window Windows opens");
}

// ── Carrying files ──────────────────────────────────────────────────────────────

impl App {
    /// Files come to the edge of the screen and bring the panel out, as the shell has it.
    fn files_arrive(&mut self) {
        self.send(Msg::PanelHover(true));
        self.send(Msg::Timer(TimerId::Reveal));
    }

    fn files_over(&mut self, surface: Surface, on: Target) -> Vec<Effect> {
        self.send(Msg::DropOver { surface, on: Some(on) })
    }

    /// Picks an entry of the open folder up and starts carrying it.
    fn pick_up(&mut self, name: &str) -> Vec<Effect> {
        let rect = Rect::new(20.0, 80.0, 96.0, 96.0);
        self.send(Msg::Grab { surface: Surface::Flyout, target: Target::Item(name.into()), at: Point::new(40.0, 100.0), rect })
    }

    /// Where files could be let go in a scene, and what would take them there.
    fn spots(scene: &crate::scene::Scene) -> Vec<(Target, DropInto)> {
        scene.drops.iter().map(|spot| (spot.target.clone(), spot.into.clone())).collect()
    }

    fn panel_spots(&self) -> Vec<(Target, DropInto)> {
        Self::spots(&view::panel::build(&self.s, &MonoMeasure).scene)
    }

    fn flyout_spots(&self) -> Vec<(Target, DropInto)> {
        Self::spots(&view::flyout::build(&self.s, &MonoMeasure).expect("a folder is open").scene)
    }

    fn invited(&self) -> bool {
        view::tip::build(&self.s, &MonoMeasure).is_some_and(|tip| tip.scene.has_text("Отпустите, чтобы добавить на панель"))
    }
}

fn into(path: &str) -> DropInto {
    DropInto::Dir(path.into())
}

#[test]
fn files_held_over_the_panels_own_ground_are_invited_onto_it_until_they_leave() {
    let mut app = App::new();
    app.files_arrive();
    app.files_over(Surface::Panel, Target::Panel);
    assert!(app.invited(), "said beside the panel, where it hides none of the folders");
    assert_eq!(app.s.dropping_on(Surface::Panel), Some(&Target::Panel));

    app.files_over(Surface::Panel, Target::Tab(WORK));
    assert!(!app.invited(), "over a folder they would go into it instead");

    app.files_over(Surface::Panel, Target::Panel);
    app.send(Msg::DropLeft { surface: Surface::Panel });
    assert!(!app.invited() && app.s.dropping.is_none());
}

#[test]
fn files_leaving_one_window_do_not_take_away_what_is_known_of_another() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.files_over(Surface::Panel, Target::Tab(GAMES));
    // The pointer went from the panel to the folder window: it is over the second
    // before the first hears that it left.
    app.files_over(Surface::Flyout, Target::Flyout);
    app.send(Msg::DropLeft { surface: Surface::Panel });
    assert_eq!(app.s.dropping_on(Surface::Flyout), Some(&Target::Flyout));
}

#[test]
fn the_folders_of_the_panel_take_files_in_and_its_own_ground_puts_them_on_the_panel() {
    let mut app = App::new();
    assert!(app.panel_spots().is_empty(), "out of view, the panel takes nothing: files at the edge bring it out first");

    app.files_arrive();
    let spots = app.panel_spots();
    assert_eq!(spots[0], (Target::Panel, DropInto::Panel), "the ground lies under the folders");
    assert!(spots.contains(&(Target::Tab(WORK), into("C:\\Работа"))));
    assert!(spots.contains(&(Target::Tab(GAMES), into("C:\\Игры"))));
}

#[test]
fn a_folder_of_the_panel_that_is_gone_takes_nothing_in() {
    let mut app = App::new();
    app.files_arrive();
    app.s.folders.iter_mut().find(|f| f.id == WORK).expect("the folder").missing = true;
    assert!(!app.panel_spots().iter().any(|(target, _)| *target == Target::Tab(WORK)));
}

#[test]
fn files_held_over_a_closed_folder_of_the_panel_open_it_after_a_moment() {
    let mut app = App::new();
    app.files_arrive();
    let effects = app.files_over(Surface::Panel, Target::Tab(WORK));
    assert!(effects.contains(&Effect::Timer(TimerId::Spring, SPRING_MS)));
    let effects = app.send(Msg::Timer(TimerId::Spring));
    assert_eq!(app.open().tab, WORK);
    assert!(effects.contains(&Effect::ListDir("C:\\Работа".into())));

    // Over the folder that is open already there is nothing to wait for.
    let effects = app.files_over(Surface::Panel, Target::Tab(WORK));
    assert!(
        effects.contains(&Effect::CancelTimer(TimerId::Spring)) && !effects.iter().any(|e| matches!(e, Effect::Timer(TimerId::Spring, _)))
    );
}

#[test]
fn files_that_moved_on_before_the_moment_was_up_open_nothing() {
    let mut app = App::new();
    app.files_arrive();
    app.files_over(Surface::Panel, Target::Tab(WORK));
    let effects = app.files_over(Surface::Panel, Target::Panel);
    assert!(effects.contains(&Effect::CancelTimer(TimerId::Spring)));
    // A timer that fired all the same finds nothing to open.
    app.send(Msg::Timer(TimerId::Spring));
    assert!(app.s.open.is_none());

    app.files_over(Surface::Panel, Target::Tab(WORK));
    let effects = app.send(Msg::DropLeft { surface: Surface::Panel });
    assert!(effects.contains(&Effect::CancelTimer(TimerId::Spring)));
}

#[test]
fn a_folder_window_takes_files_into_its_directory_and_into_the_folders_in_it() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let spots = app.flyout_spots();
    assert_eq!(spots[0], (Target::Flyout, into("C:\\Работа")), "the window itself lies under its folders");
    assert!(spots.contains(&(Target::Item("Архив".into()), into("C:\\Работа\\Архив"))));
    assert_eq!(spots.len(), 2, "a file takes nothing in: {spots:?}");
}

#[test]
fn a_folder_window_that_is_still_being_read_or_asks_something_takes_nothing_in() {
    let mut app = App::new();
    app.click(Target::Tab(WORK));
    assert!(app.flyout_spots().is_empty(), "nothing is known of the directory yet");
    app.list(work_files());
    app.item_menu("Отчёт.docx", "Переименовать");
    assert!(app.flyout_spots().is_empty(), "a name is being typed");
}

#[test]
fn an_entry_picked_up_is_carried_out_as_its_own_path() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let effects = app.pick_up("Отчёт.docx");
    assert_eq!(effects, vec![Effect::DragOut(vec!["C:\\Работа\\Отчёт.docx".into()])]);
    assert!(app.s.open.is_some(), "the window it is carried out of stays: it may be going to a folder in it");
}

#[test]
fn one_of_several_picked_entries_takes_the_others_along() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click_with(Target::Item("Отчёт.docx".into()), true, false);
    app.click_with(Target::Item("Бюджет.xlsx".into()), true, false);
    let effects = app.pick_up("Отчёт.docx");
    let carried = vec!["C:\\Работа\\Бюджет.xlsx".into(), "C:\\Работа\\Отчёт.docx".into()];
    assert_eq!(effects, vec![Effect::DragOut(carried)], "in the order they stand in the window");
    assert_eq!(app.open().selected.len(), 2, "they stay picked while they are carried");
}

#[test]
fn an_entry_picked_up_from_outside_the_picked_ones_goes_alone() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click_with(Target::Item("Отчёт.docx".into()), true, false);
    app.click_with(Target::Item("Бюджет.xlsx".into()), true, false);
    let effects = app.pick_up("Архив");
    assert_eq!(effects, vec![Effect::DragOut(vec!["C:\\Работа\\Архив".into()])]);
    assert!(app.open().selected.is_empty(), "the others are let go, as in File Explorer");
}

#[test]
fn nothing_is_carried_out_while_a_name_is_typed_or_a_question_stands() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.item_menu("Отчёт.docx", "Переименовать");
    assert!(app.pick_up("Бюджет.xlsx").is_empty());
    app.send(Msg::Edit(EditMsg::Cancel));

    app.item_menu("Отчёт.docx", "Удалить");
    assert!(app.open().ask.is_some());
    assert!(app.pick_up("Бюджет.xlsx").is_empty());
}

#[test]
fn the_entries_of_a_folder_window_can_be_picked_up() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let grabs = |app: &App, name: &str| {
        let scene = view::flyout::build(&app.s, &MonoMeasure).expect("a folder is open").scene;
        let target = Target::Item(name.into());
        scene.hits.iter().find(|hit| hit.target == target).is_some_and(|hit| hit.grab)
    };
    assert!(grabs(&app, "Отчёт.docx") && grabs(&app, "Архив"));
    app.item_menu("Отчёт.docx", "Переименовать");
    assert!(!grabs(&app, "Архив"), "not while a name is being typed");
}

#[test]
fn what_is_carried_cannot_be_let_go_where_it_already_lies_nor_into_itself() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.files_arrive();
    app.pick_up("Архив");
    let spots = app.flyout_spots();
    assert!(spots.is_empty(), "neither the window it lies in nor the folder itself: {spots:?}");
    let on_panel = app.panel_spots();
    assert!(!on_panel.iter().any(|(target, _)| *target == Target::Tab(WORK)), "it lies in that folder already");
    assert!(on_panel.contains(&(Target::Tab(GAMES), into("C:\\Игры"))), "another folder of the panel takes it");
    assert!(on_panel.contains(&(Target::Panel, DropInto::Panel)), "and a folder can be put on the panel");
}

#[test]
fn a_file_that_is_carried_can_go_into_a_folder_beside_it() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.pick_up("Отчёт.docx");
    assert_eq!(app.flyout_spots(), vec![(Target::Item("Архив".into()), into("C:\\Работа\\Архив"))]);

    // Held over it, the folder lights up.
    app.files_over(Surface::Flyout, Target::Item("Архив".into()));
    let scene = view::flyout::build(&app.s, &MonoMeasure).expect("a folder is open").scene;
    let accent = app.s.palette().accent_fill;
    let lit = scene.nodes.iter().any(|node| matches!(node.paint, Paint::Stroke { color, .. } if color == accent));
    assert!(lit, "an edge in the accent colour around the folder under the files");
}

#[test]
fn once_what_was_carried_is_let_go_everything_takes_files_again_and_the_folders_are_read_anew() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.pick_up("Отчёт.docx");
    let effects = app.send(Msg::DragEnded);
    assert!(app.s.carried.is_empty());
    assert!(effects.contains(&Effect::Timer(TimerId::Refresh, REFRESH_MS)), "it may have landed in a folder that is shown");
    assert_eq!(app.flyout_spots().len(), 2);
}

#[test]
fn what_another_program_carries_is_for_windows_to_judge() {
    let app = App::new();
    assert!(app.s.takes(Path::new("C:\\Работа")), "nothing is known of it: every folder is offered");
}

#[test]
fn a_folder_that_is_carried_does_not_go_into_what_lies_inside_it() {
    let mut app = App::new();
    app.s.carried = vec!["C:\\Работа\\Архив".into()];
    assert!(!app.s.takes(Path::new("C:\\Работа\\Архив")));
    assert!(!app.s.takes(Path::new("c:\\работа\\архив\\2023")), "whatever the case of the letters");
    assert!(!app.s.takes(Path::new("C:\\Работа")), "it is there already");
    assert!(app.s.takes(Path::new("C:\\Игры")));
    // Two things from two places: neither place is where all of it lies.
    app.s.carried.push("C:\\Игры\\Сейвы".into());
    assert!(app.s.takes(Path::new("C:\\Работа")));
}

#[test]
fn nothing_is_dropped_or_carried_while_a_question_waits_for_its_answer() {
    let mut app = App::new();
    app.open_with(GAMES, vec![dir("Сейвы"), file("Ярлык.lnk")]);
    app.files_arrive();
    assert!(!app.panel_spots().is_empty() && !app.flyout_spots().is_empty());

    // Whether to delete the folder "Работа" from the disk is being asked.
    app.s.confirm = Some(Confirm::DeleteFolder(WORK));
    assert!(app.panel_spots().is_empty(), "a file dropped into it now would go to the Recycle Bin with it");
    assert!(app.flyout_spots().is_empty());
    assert!(app.pick_up("Ярлык.lnk").is_empty(), "and nothing is picked up");
    let scene = view::flyout::build(&app.s, &MonoMeasure).expect("a folder is open").scene;
    assert!(!scene.hits.iter().any(|hit| hit.grab));
}

#[test]
fn a_folder_on_its_way_to_the_recycle_bin_takes_nothing_in() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.s.open.as_mut().expect("a folder is open").dying.push("Архив".into());
    assert_eq!(app.flyout_spots(), vec![(Target::Flyout, into("C:\\Работа"))], "its tile is still there, fading");
}

#[test]
fn the_mark_of_the_open_folder_is_one_thing_that_travels() {
    let mut app = App::new();
    let mark = |app: &App| {
        let scene = view::panel::build(&app.s, &MonoMeasure).scene;
        scene.groups.iter().find(|g| g.key.target == Target::OpenMark).map(|g| (g.key.clone(), g.rect.x, g.glide))
    };
    assert_eq!(mark(&app), None);
    app.open_with(WORK, work_files());
    let (first, at_work, glides) = mark(&app).expect("a mark under the open folder");
    app.click(Target::Tab(GAMES));
    let (second, at_games, _) = mark(&app).expect("still a mark");
    assert!(glides && first == second && at_work != at_games, "the same mark, in another place");
}

#[test]
fn a_folder_window_keeps_its_room_while_the_next_directory_is_read() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let before = view::flyout::build(&app.s, &MonoMeasure).expect("open").rect;
    app.click(Target::Item("Архив".into()));
    assert_eq!(app.open().listing, Listing::Loading);
    let during = view::flyout::build(&app.s, &MonoMeasure).expect("open");
    assert_eq!(during.rect, before, "no jump to an empty window and back");
    assert!(during.scene.nodes.iter().any(|n| n.pulse), "stand-ins wait where the entries will be");
    app.list(vec![file("старое.txt")]);
    let after = view::flyout::build(&app.s, &MonoMeasure).expect("open");
    assert!(!after.scene.nodes.iter().any(|n| n.pulse) && after.scene.has_text("1 объект"));
}

#[test]
fn the_count_stands_at_the_bottom_left_and_tiles_scrolled_into_view_do_not_wait() {
    let mut app = App::new();
    let many: Vec<Entry> = (0..400).map(|n| file(&format!("файл {n:03}.txt"))).collect();
    app.open_with(WORK, many);
    let frame = view::flyout::build(&app.s, &MonoMeasure).expect("open");
    let count = frame.scene.nodes.iter().find(|n| matches!(&n.paint, Paint::Text { text, .. } if text == "400 объектов")).expect("count");
    assert!(count.rect.x < frame.rect.w / 3.0 && count.rect.y > frame.rect.h - 40.0, "{:?}", count.rect);
    let entrances = |app: &App| {
        let scene = view::flyout::build(&app.s, &MonoMeasure).expect("open").scene;
        scene.groups.iter().filter(|g| matches!(g.key.target, Target::Item(_)) && g.enter.is_some()).count()
    };
    assert!(entrances(&app) > 0, "a directory just opened comes in tile by tile");
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: 4000.0 });
    assert_eq!(entrances(&app), 0);
}

// ── Folders that change behind our back ─────────────────────────────────────────

#[test]
fn a_folder_whose_directory_is_gone_leaves_the_panel_and_comes_back_with_it() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.send(Msg::Counted { tab: WORK, found: Found::Gone, id: None, again: false });
    assert!(app.s.open.is_none(), "its window closes: there is nothing to show");
    let on_panel = |app: &App| app.s.on_panel().map(|f| f.id).collect::<Vec<_>>();
    assert!(!on_panel(&app).contains(&WORK) && app.s.pinned().any(|f| f.id == WORK), "hidden, not forgotten");
    assert!(!view::panel::build(&app.s, &MonoMeasure).scene.has_hit(&Target::Tab(WORK)));
    assert!(app.click(Target::Tab(WORK)).is_empty() && app.s.open.is_none(), "and it cannot be opened");

    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Folders));
    assert!(view::settings::build(&app.s, &MonoMeasure).expect("open").scene.has_text("папка не найдена"));

    app.send(Msg::Counted { tab: WORK, found: Found::Holds(3), id: None, again: false });
    assert!(on_panel(&app).contains(&WORK));
}

#[test]
fn a_folder_still_gone_on_a_second_look_is_forgotten_and_one_on_an_absent_drive_is_kept() {
    let mut app = App::new();
    let first = app.send(Msg::Counted { tab: WORK, found: Found::Gone, id: None, again: false });
    assert_eq!(first, vec![Effect::Timer(TimerId::Recheck, RECHECK_MS)], "it is looked for once more before it is given up");
    assert!(
        app.send(Msg::Counted { tab: GAMES, found: Found::Gone, id: None, again: false }).is_empty(),
        "one second look for all of them"
    );
    let looks = app.send(Msg::Timer(TimerId::Recheck));
    assert!(looks.contains(&Effect::CountDir { tab: WORK, dir: "C:\\Работа".into(), id: None, again: true }));
    assert_eq!(looks.len(), 2, "only those found gone are looked at again");

    app.send(Msg::Counted { tab: WORK, found: Found::Gone, id: None, again: true });
    app.send(Msg::Counted { tab: GAMES, found: Found::Holds(4), id: None, again: true });
    assert!(app.s.folder(WORK).is_none() && app.saved(), "still gone: nothing is left to list");
    assert!(app.s.folder(GAMES).is_some_and(|f| !f.missing), "back in time: kept");
    assert_eq!(app.toast_text(), "Папки, которых больше нет на диске, убраны из списка: 1");

    // A drive that is not connected says nothing about what is on it.
    let mut app = App::new();
    assert!(app.send(Msg::Counted { tab: WORK, found: Found::Unreachable, id: None, again: false }).is_empty());
    app.send(Msg::Counted { tab: WORK, found: Found::Unreachable, id: None, again: true });
    assert!(app.s.folder(WORK).is_some_and(|f| f.missing), "hidden from the panel, and remembered");
}

#[test]
fn a_change_on_disk_is_looked_at_once_things_have_settled() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    assert_eq!(app.send(Msg::DiskChanged), vec![Effect::Timer(TimerId::Refresh, REFRESH_MS)]);
    assert!(app.send(Msg::DiskChanged).is_empty(), "a burst of changes is one look");
    let effects = app.send(Msg::Timer(TimerId::Refresh));
    assert!(effects.contains(&Effect::ListDir("C:\\Работа".into())), "the open folder is read again");
    assert!(effects.iter().any(|e| matches!(e, Effect::CountDir { tab, .. } if *tab == GAMES)), "and every folder is checked");
    assert_eq!(app.send(Msg::DiskChanged), vec![Effect::Timer(TimerId::Refresh, REFRESH_MS)], "the next change is looked at too");
}

#[test]
fn a_directory_found_at_another_place_takes_its_folder_there() {
    let mut app = App::new();
    app.send(Msg::DirMoved { from: "C:\\Работа".into(), to: "C:\\Дела".into() });
    let work = app.s.folder(WORK).expect("still on the panel");
    assert_eq!(
        (work.path.clone(), work.title.as_str()),
        ("C:\\Дела".into(), "Дела"),
        "it was called by the directory's name, and still is"
    );
    assert!(app.saved());
}

#[test]
fn a_directorys_identity_is_remembered_and_sent_along_when_it_is_looked_for() {
    let mut app = App::new();
    let id = DirId { volume: 7, file: 42 };
    app.send(Msg::Counted { tab: WORK, found: Found::Holds(3), id: Some(id), again: false });
    assert!(app.saved(), "it is kept with the settings");
    assert_eq!(app.s.config().folders.iter().find(|f| f.title == "Работа").and_then(|f| f.id.clone()), Some(id.to_text()));
    app.effects.clear();
    app.send(Msg::Counted { tab: WORK, found: Found::Holds(4), id: Some(id), again: false });
    assert!(!app.saved(), "nothing new to write down");
    app.send(Msg::DiskChanged);
    let effects = app.send(Msg::Timer(TimerId::Refresh));
    assert!(effects.contains(&Effect::CountDir { tab: WORK, dir: "C:\\Работа".into(), id: Some(id), again: false }));
}

#[test]
fn folders_inside_a_moved_directory_go_with_it_and_keep_the_names_they_were_given() {
    let mut app = App::new();
    if let Some(folder) = app.s.folder_mut(GAMES) {
        (folder.path, folder.title) = ("C:\\Работа\\Старое\\Игры".into(), "Мои игры".into());
    }
    app.send(Msg::DirMoved { from: "c:\\работа".into(), to: "D:\\Архив\\Работа".into() });
    let path = |id| app.s.folder(id).map(|f| (f.path.clone(), f.title.clone())).expect("there");
    assert_eq!(path(GAMES), ("D:\\Архив\\Работа\\Старое\\Игры".into(), "Мои игры".into()));
    assert_eq!(path(WORK).0, std::path::PathBuf::from("D:\\Архив\\Работа"));
}

// ── The keyboard ────────────────────────────────────────────────────────────────

const CTRL: Mods = Mods { ctrl: true, shift: false, alt: false };
const ALT: Mods = Mods { ctrl: false, shift: false, alt: true };

impl App {
    fn key(&mut self, key: Key) -> Vec<Effect> {
        self.key_with(key, Mods::default())
    }

    fn key_with(&mut self, key: Key, mods: Mods) -> Vec<Effect> {
        let surface = if self.s.settings.is_some() && self.s.open.is_none() { Surface::Settings } else { Surface::Flyout };
        self.send(Msg::Key { surface, key, mods })
    }

    fn cursor_name(&self) -> Option<String> {
        self.open().cursor.and_then(|at| self.open().shown().get(at)).map(|e| e.name.clone())
    }
}

fn many(count: usize) -> Vec<Entry> {
    (0..count).map(|n| file(&format!("файл {n:03}.txt"))).collect()
}

#[test]
fn arrows_walk_the_tiles_and_the_window_scrolls_to_keep_up() {
    let mut app = App::new();
    app.open_with(WORK, many(200));
    assert_eq!(app.open().cursor, None, "the keyboard is nowhere until it is used");
    app.key(Key::Down);
    assert_eq!(app.open().cursor, Some(0), "the first press lands on the first entry in view");
    let columns = view::flyout::layout(&app.s, &MonoMeasure).expect("open").columns;
    app.key(Key::Right);
    app.key(Key::Down);
    assert_eq!(app.open().cursor, Some(1 + columns));
    app.key(Key::Left);
    app.key(Key::Up);
    assert_eq!(app.open().cursor, Some(0));
    app.key(Key::Up);
    assert_eq!(app.open().cursor, Some(0), "no further than the first row");

    app.key(Key::End);
    assert_eq!(app.open().cursor, Some(199));
    let l = view::flyout::layout(&app.s, &MonoMeasure).expect("open");
    let tile = l.tile(199, app.open().scroll);
    assert!(tile.y >= l.grid.y - 0.5 && tile.bottom() <= l.grid.bottom() + 0.5, "the entry under the keyboard is in view: {tile:?}");
    app.key(Key::PageUp);
    assert!(app.open().cursor.is_some_and(|at| at < 199 && at > 100));
    app.key(Key::Home);
    assert_eq!((app.open().cursor, app.open().scroll), (Some(0), 0.0));
}

#[test]
fn enter_opens_what_the_keyboard_is_on_and_backspace_goes_back_to_it() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.key(Key::Down);
    assert_eq!(app.cursor_name().as_deref(), Some("Архив"));
    app.key(Key::Enter);
    assert_eq!(app.open().rel, ["Архив"]);
    app.list(vec![dir("2024"), file("старое.txt")]);
    assert_eq!(app.cursor_name().as_deref(), Some("2024"), "arrows go on from the top");

    app.key(Key::Back);
    assert!(app.open().rel.is_empty());
    app.list(work_files());
    assert_eq!(app.cursor_name().as_deref(), Some("Архив"), "back on the folder that was left");
    assert!(app.key(Key::Back).is_empty() && app.s.open.is_some(), "at the top there is nowhere further up");

    app.key(Key::Right);
    assert_eq!(app.key(Key::Enter), vec![Effect::Open("C:\\Работа\\Бюджет.xlsx".into())]);
}

#[test]
fn the_entry_under_the_keyboard_can_be_renamed_deleted_and_asked_about() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.key(Key::End);
    app.key(Key::F2);
    assert_eq!(app.open().rename.as_ref().map(|r| r.name.as_str()), Some("Отчёт.docx"));
    app.send(Msg::Edit(EditMsg::Cancel));

    app.key(Key::Delete);
    assert_eq!(app.open().ask.as_ref().map(|a| a.names.as_slice()), Some(["Отчёт.docx".to_owned()].as_slice()));
    assert_eq!(app.key(Key::Enter), vec![Effect::Timer(TimerId::Die, DIE_MS)], "Enter agrees");

    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.key(Key::End);
    assert_eq!(app.key_with(Key::Enter, CTRL), vec![Effect::Reveal("C:\\Работа\\Отчёт.docx".into())]);
    app.key(Key::Menu);
    assert_eq!(app.labels()[0], "Открыть", "the entry's own menu opens at it");
    assert_eq!(app.s.menu.as_ref().and_then(|m| m.cursor), Some(0));
    app.key(Key::Escape);

    let asked = app.key_with(Key::Enter, ALT);
    assert!(asked.contains(&Effect::Properties("C:\\Работа\\Отчёт.docx".into())));
    assert!(app.s.open.is_none(), "the folder window gets out of the way of the Properties window");
}

#[test]
fn a_menu_is_walked_with_the_arrows_and_enter_takes_the_item() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::SortButton);
    app.key(Key::Down);
    app.key(Key::Down);
    app.key(Key::Down);
    app.key(Key::Up);
    assert_eq!(app.s.menu.as_ref().and_then(|m| m.cursor), Some(1));
    app.key(Key::Enter);
    assert_eq!((app.s.behavior.sort, app.s.menu.is_some()), (SortBy::Modified, true), "the menu of orders stays open");
    app.key(Key::Escape);

    app.click(Target::SortButton);
    app.key(Key::Up);
    assert_eq!(app.s.menu.as_ref().and_then(|m| m.cursor), Some(menu_items(&app.s).len() - 1), "up from nowhere is the last item");
    app.key(Key::Down);
    assert_eq!(app.s.menu.as_ref().and_then(|m| m.cursor), Some(0), "and round again");
    app.key(Key::Escape);
    assert!(app.s.menu.is_none() && app.s.open.is_some(), "Escape puts away one thing at a time");
}

#[test]
fn shortcuts_search_refresh_make_a_folder_and_go_from_folder_to_folder() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.key_with(Key::Char('f'), CTRL);
    assert!(app.open().search.as_ref().is_some_and(|s| s.typing));
    app.key(Key::Escape);
    app.key(Key::F3);
    assert!(app.open().search.is_some());
    app.key(Key::Escape);

    let refreshed = app.key(Key::F5);
    assert!(refreshed.contains(&Effect::ListDir("C:\\Работа".into())));
    let made = app.key_with(Key::Char('n'), Mods { ctrl: true, shift: true, alt: false });
    assert!(made.iter().any(|e| matches!(e, Effect::Fs(FsRequest::MakeDir { .. }))));

    let on_panel: Vec<TabId> = app.s.on_panel().map(|f| f.id).collect();
    app.key_with(Key::Tab, CTRL);
    assert_eq!(app.open().tab, on_panel[2], "the folder after the open one");
    app.key_with(Key::Tab, CTRL);
    assert_eq!(app.open().tab, GAMES, "after the last folder comes the first");
    app.key_with(Key::Tab, Mods { ctrl: true, shift: true, alt: false });
    assert_eq!(app.open().tab, on_panel[2], "and back round the other way");

    app.key_with(Key::Char(','), CTRL);
    assert!(app.s.settings.is_some(), "Ctrl+comma opens the settings");
}

#[test]
fn typing_a_letter_goes_to_the_next_entry_that_begins_with_it() {
    let mut app = App::new();
    app.open_with(WORK, vec![dir("Архив"), file("альбом.png"), file("Бюджет.xlsx"), file("Апрель.txt")]);
    app.key(Key::Char('а'));
    assert_eq!(app.cursor_name().as_deref(), Some("Архив"));
    app.key(Key::Char('А'));
    assert_eq!(app.cursor_name().as_deref(), Some("альбом.png"), "whatever the case");
    app.key(Key::Char('а'));
    app.key(Key::Char('а'));
    assert_eq!(app.cursor_name().as_deref(), Some("Архив"), "round to the first again");
    app.key(Key::Char('я'));
    assert_eq!(app.cursor_name().as_deref(), Some("Архив"), "nothing begins with it: the keyboard stays");
}

#[test]
fn in_settings_the_keyboard_changes_tabs_and_scrolls_and_enter_answers_a_question() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.key_with(Key::Tab, CTRL);
    assert_eq!(app.s.settings, Some(SettingsTab::Look));
    app.key(Key::PageDown);
    assert!(app.s.settings_scroll > 0.0);
    app.key(Key::Home);
    assert_eq!(app.s.settings_scroll, 0.0);
    app.key_with(Key::Tab, Mods { ctrl: true, shift: true, alt: false });
    assert_eq!(app.s.settings, Some(SettingsTab::General));

    app.click(Target::SettingsMore);
    app.pick("Сбросить настройки");
    assert!(app.s.confirm.is_some());
    app.key(Key::Enter);
    assert!(app.s.confirm.is_none() && app.toast_text().contains("сброшены"), "{}", app.toast_text());
}

// ── Other monitors ──────────────────────────────────────────────────────────────

#[test]
fn edges_are_shared_where_monitors_meet_and_overlap() {
    let own = (0, 0, 1920, 1080);
    let left = (-1920, 0, 0, 1080);
    let above_right = (1920, -1080, 3840, 0);
    let on_top = (200, -900, 1800, 0);
    assert_eq!(SharedEdges::of(own, &[]), SharedEdges::default());
    assert_eq!(SharedEdges::of(own, &[left]), SharedEdges { left: true, ..SharedEdges::default() });
    assert_eq!(SharedEdges::of(own, &[above_right]), SharedEdges::default(), "touching at a corner is not lying beyond an edge");
    assert_eq!(SharedEdges::of(own, &[on_top, (1920, 500, 3000, 1500)]), SharedEdges { top: true, right: true, left: false });
}

#[test]
fn an_edge_with_a_monitor_beyond_it_cannot_be_chosen_and_is_left_if_the_panel_is_on_it() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Behavior));
    app.send(Msg::Neighbours(SharedEdges { left: true, ..SharedEdges::default() }));
    assert_eq!(app.s.look.position, Position::Top, "the top is free: nothing to do");
    app.send(Msg::Pointer(Pointer {
        kind: PointerKind::Click,
        target: Target::Seg(SegKey::Position, 1),
        at: Point::default(),
        rect: Rect::default(),
        mods: Mods::default(),
    }));
    assert_eq!(app.s.look.position, Position::Top, "the left edge is closed");
    let scene = view::settings::build(&app.s, &MonoMeasure).expect("open").scene;
    assert!(!scene.has_hit(&Target::Seg(SegKey::Position, 1)) && scene.has_hit(&Target::Seg(SegKey::Position, 2)));
    assert!(scene.has_text("за недоступным краем — другой монитор"));

    app.click(Target::Seg(SegKey::Position, 2));
    assert_eq!(app.s.look.position, Position::Right);
    app.send(Msg::Neighbours(SharedEdges { left: true, right: true, top: false }));
    assert_eq!(app.s.look.position, Position::Top, "a monitor appeared beyond the panel's edge: it moves to a free one");
    assert!(app.saved());
}

#[test]
fn the_panel_can_be_told_to_keep_to_the_desktop_and_that_is_kept() {
    let mut app = App::new();
    app.click(Target::Gear);
    assert!(!app.s.behavior.desktop_only);
    app.click(Target::Switch(SwitchKey::DesktopOnly));
    assert!(app.s.behavior.desktop_only && app.saved());
    let kept = Config::from_toml(&app.s.config().to_toml()).expect("what is saved is read again");
    assert!(kept.behavior.desktop_only);
    assert!(!Config::from_toml("").expect("an old file").behavior.desktop_only, "a file from before the switch leaves it off");
}

#[test]
fn minding_the_monitors_can_be_switched_off() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.send(Msg::Neighbours(SharedEdges { left: true, ..SharedEdges::default() }));
    app.click(Target::Switch(SwitchKey::MindMonitors));
    app.click(Target::Seg(SegKey::Position, 1));
    assert_eq!(app.s.look.position, Position::Left, "the user knows best");
    app.click(Target::Switch(SwitchKey::MindMonitors));
    assert_eq!(app.s.look.position, Position::Top, "switched on again, the panel leaves the shared edge");

    // With every edge shared there is nowhere better to go.
    let mut app = App::new();
    app.send(Msg::Neighbours(SharedEdges { top: true, left: true, right: true }));
    assert_eq!(app.s.look.position, Position::Top);
}

// ── Pictures of the user's own ──────────────────────────────────────────────────

const LOGO: &str = "0123456789abcdef.png";

#[test]
fn a_picture_file_is_asked_for_and_once_kept_the_folder_wears_it() {
    let mut app = App::new();
    app.s.pictures_dir = "C:\\Data\\icons".into();
    app.context(Target::Tab(WORK));
    app.pick("Значок…");
    assert_eq!(app.click(Target::PickPicture), vec![Effect::PickPicture]);
    assert!(app.s.menu.is_none(), "the menu gives way to the file dialog");

    app.send(Msg::PictureKept(Ok(Some(LOGO.into()))));
    assert_eq!(app.s.folder(WORK).and_then(|f| f.picture.clone()).as_deref(), Some(LOGO));
    assert_eq!(app.s.pictures, [LOGO], "and it stays among the user's own, to be worn again");
    assert!(app.saved());
    assert_eq!(app.s.config().folders.iter().find(|f| f.title == "Работа").and_then(|f| f.picture.clone()).as_deref(), Some(LOGO));

    let panel = view::panel::build(&app.s, &MonoMeasure).scene;
    let worn = panel.nodes.iter().any(|n| matches!(&n.paint, Paint::FileIcon { path, thumb: true, .. } if path == std::path::Path::new("C:\\Data\\icons").join(LOGO).as_path()));
    assert!(worn, "the panel draws the picture, not an icon");
}

#[test]
fn a_kept_picture_can_be_worn_again_and_an_icon_takes_it_off() {
    let mut app = App::new();
    app.send(Msg::Pictures(vec![LOGO.into(), "..\\evil.png".into()]));
    assert_eq!(app.s.pictures, [LOGO], "only names of its own making are believed");

    app.context(Target::Tab(GAMES));
    app.pick("Значок…");
    let picker = view::menu::build(&app.s, &MonoMeasure).expect("open").scene;
    assert!(picker.has_hit(&Target::PickPicture) && picker.has_hit(&Target::PictureChoice(0)) && picker.has_hit(&Target::IconChoice(0)));
    app.click(Target::PictureChoice(0));
    assert_eq!(app.s.folder(GAMES).and_then(|f| f.picture.clone()).as_deref(), Some(LOGO));

    app.context(Target::Tab(GAMES));
    app.pick("Значок…");
    app.click(Target::IconChoice(3));
    assert_eq!(app.s.folder(GAMES).map(|f| (f.picture.clone(), f.own_icon)), Some((None, true)), "an icon is an icon again");
}

#[test]
fn a_picture_of_ones_own_is_asked_about_before_it_is_deleted() {
    let mut app = App::new();
    app.send(Msg::Pictures(vec![LOGO.into()]));
    app.context(Target::Tab(GAMES));
    app.pick("Значок…");
    assert!(view::menu::build(&app.s, &MonoMeasure).expect("open").scene.has_hit(&Target::PictureDelete(0)));
    app.pointer(PointerKind::Enter, Target::PictureDelete(0));
    app.send(Msg::Timer(TimerId::Tip));
    assert!(matches!(app.s.tip, Some(Tip::Hint { text: "Удалить значок", .. })), "a cross without words says what it does");

    let effects = app.click(Target::PictureDelete(0));
    assert_eq!(app.s.confirm, Some(Confirm::DeletePicture(0)));
    assert!(app.s.menu.is_some(), "the picker stays where it was, under the question");
    assert!(app.s.tip.is_none() && !effects.iter().any(|effect| matches!(effect, Effect::DeletePicture(_))));
    assert_eq!(app.s.pictures, [LOGO], "nothing is deleted before the answer");
    let question = view::confirm::build(&app.s, &MonoMeasure).expect("asked").scene;
    assert!(question.has_text("Удалить этот значок?") && question.has_text("Удалить"));

    // Said no: the picture stays, and the picker with it.
    app.click(Target::ConfirmNo);
    assert!(app.s.confirm.is_none() && app.s.menu.is_some());
    assert_eq!(app.s.pictures, [LOGO]);

    // A click beside the question takes the question away and nothing else.
    app.click(Target::PictureDelete(0));
    app.click(Target::PictureChoice(0));
    assert!(app.s.confirm.is_none() && app.s.menu.is_some());
    assert_eq!(app.s.folder(GAMES).and_then(|f| f.picture.clone()), None, "that click chose nothing");
}

#[test]
fn a_deleted_picture_leaves_every_folder_that_wore_it() {
    const OTHER: &str = "fedcba9876543210.png";
    let mut app = App::new();
    app.send(Msg::Pictures(vec![LOGO.into(), OTHER.into()]));
    for (tab, picture) in [(GAMES, 0), (WORK, 1)] {
        app.context(Target::Tab(tab));
        app.pick("Значок…");
        app.click(Target::PictureChoice(picture));
    }
    app.open_with(WORK, work_files());
    app.item_menu("Архив", "Значок…");
    app.click(Target::PictureChoice(0));
    assert_eq!(app.s.config().icons.len(), 1, "a folder inside wears it too");
    let icon_before = app.s.folder(GAMES).map(|f| (f.icon, f.own_icon));

    app.context(Target::Tab(GAMES));
    app.pick("Значок…");
    app.click(Target::PictureDelete(0));
    app.effects.clear();
    let effects = app.agree();
    assert!(effects.contains(&Effect::DeletePicture(LOGO.into())), "the file goes too");
    assert_eq!(app.s.pictures, [OTHER]);
    let games = app.s.folder(GAMES).expect("games");
    assert_eq!((games.picture.clone(), Some((games.icon, games.own_icon))), (None, icon_before), "back to the icon it had");
    assert_eq!(app.s.folder(WORK).and_then(|f| f.picture.clone()).as_deref(), Some(OTHER), "another picture is not touched");
    assert!(app.s.config().icons.is_empty(), "the folder inside is a plain folder again");
    assert!(app.s.confirm.is_none() && app.saved());

    // The picker is still there, now without the picture.
    let picker = view::menu::build(&app.s, &MonoMeasure).expect("still open").scene;
    assert!(picker.has_hit(&Target::PictureChoice(0)) && !picker.has_hit(&Target::PictureChoice(1)));
}

#[test]
fn a_folder_inside_a_folder_can_wear_a_picture_too() {
    let mut app = App::new();
    app.s.pictures_dir = "C:\\Data\\icons".into();
    app.send(Msg::Pictures(vec![LOGO.into()]));
    app.open_with(WORK, work_files());
    app.item_menu("Архив", "Значок…");
    app.click(Target::PictureChoice(0));
    let entry = app.open().shown()[0].clone();
    assert_eq!(app.s.picture_of(std::path::Path::new("C:\\Работа"), &entry), Some(std::path::Path::new("C:\\Data\\icons").join(LOGO)));
    assert_eq!(app.s.config().icons.first().and_then(|c| c.picture.clone()).as_deref(), Some(LOGO));
}

#[test]
fn a_file_that_is_refused_is_said_so_and_a_choice_given_up_says_nothing() {
    let mut app = App::new();
    app.context(Target::Tab(WORK));
    app.pick("Значок…");
    app.click(Target::PickPicture);
    app.send(Msg::PictureKept(Err(Failure::NotAPicture)));
    assert_eq!(app.toast_text(), "Этот файл не подойдёт: нужно изображение до 4 МБ или программа");
    assert_eq!(app.s.folder(WORK).and_then(|f| f.picture.clone()), None);

    let mut app = App::new();
    app.context(Target::Tab(WORK));
    app.pick("Значок…");
    app.click(Target::PickPicture);
    app.send(Msg::PictureKept(Ok(None)));
    assert_eq!((app.toast_text(), app.s.picture_for.clone()), ("", None));
    // A picture that arrives when nothing waits for one is only added to the set.
    app.send(Msg::PictureKept(Ok(Some(LOGO.into()))));
    assert_eq!((app.s.pictures.len(), app.s.folder(WORK).and_then(|f| f.picture.clone())), (1, None));
}

// ── Names and the room they get ─────────────────────────────────────────────────

#[test]
fn folders_of_one_size_on_a_scrolling_panel_are_as_wide_as_the_longest_name_allowed() {
    let mut app = App::with_folders(30);
    app.s.behavior.stretch = true;
    app.s.folders[3].title = "Очень длинное название рабочей папки".into();
    let whole = |app: &App, at: usize| view::panel::shows_whole_name(&app.s, &MonoMeasure, &app.s.folders[at]);
    assert!(whole(&app, 0) && whole(&app, 7), "a name within the limit is not cut by its tab");
    assert!(!whole(&app, 3), "one past the limit is cut by the limit, and that is what the tooltip is for");
    let scene = view::panel::build(&app.s, &MonoMeasure).scene;
    assert!(scene.has_text("Очень длинное название р…"));

    // A longer limit gives every tab more room.
    let width = |app: &App| view::panel::layout(&app.s, &MonoMeasure).tabs[0].len;
    let before = width(&app);
    app.send(Msg::Drag { target: Target::Range(RangeKey::NameLimit), fraction: 1.0, spot: Point::default() });
    assert!(width(&app) > before);
    assert!(whole(&app, 3), "now the long name fits");
}

#[test]
fn a_name_cut_by_a_crowded_panel_that_cannot_scroll_gets_a_tooltip_too() {
    let mut app = App::with_folders(30);
    app.s.behavior.wheel = false;
    app.s.behavior.arrows = false;
    let folder = app.s.folders[5].clone();
    assert!(!view::panel::is_shortened(&app.s, &folder), "not cut by the limit");
    assert!(!view::panel::shows_whole_name(&app.s, &MonoMeasure, &folder), "but its tab is too narrow for it");
    assert_eq!(app.pointer(PointerKind::Enter, Target::Tab(folder.id)), vec![Effect::Timer(TimerId::Tip, TIP_MS)]);
}

// ── Dragging near an end ────────────────────────────────────────────────────────

#[test]
fn a_folder_held_near_the_end_of_the_list_scrolls_it_until_it_is_let_go() {
    let mut app = App::with_folders(40);
    app.s.screen = Size::new(1440.0, 600.0);
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Folders));
    let (top, bottom) = view::settings::list_span(&app.s, &MonoMeasure);
    let first = view::settings::folder_slots(&app.s, &MonoMeasure)[0];
    let row = Rect::new(16.0, first.start, 300.0, first.len);
    app.send(Msg::Grab {
        surface: Surface::Settings,
        target: Target::FolderRow(first.id),
        at: Point::new(40.0, first.start + 10.0),
        rect: row,
    });

    let effects = app.send(Msg::Carry { at: Point::new(40.0, bottom - 8.0) });
    assert!(effects.contains(&Effect::Timer(TimerId::DragScroll, DRAG_SCROLL_MS)));
    let after_one = app.s.settings_scroll;
    assert!(after_one > 0.0, "the list moved under the folder");
    assert!(app.send(Msg::Carry { at: Point::new(41.0, bottom - 8.0) }).is_empty(), "one step at a time, however the hand trembles");
    app.send(Msg::Timer(TimerId::DragScroll));
    assert!(app.s.settings_scroll > after_one, "and goes on while the folder is held there");
    assert!(app.s.folders.iter().position(|f| f.id == first.id).unwrap_or(0) > 3, "the folder has travelled down with it");

    // Back in the middle the list stands still; at the top it runs the other way.
    app.send(Msg::Carry { at: Point::new(40.0, (top + bottom) / 2.0) });
    let still = app.s.settings_scroll;
    assert!(app.send(Msg::Timer(TimerId::DragScroll)).is_empty() && app.s.settings_scroll == still);
    app.send(Msg::Carry { at: Point::new(40.0, top + 4.0) });
    assert!(app.s.settings_scroll < still);
    app.send(Msg::Release);
    assert!(app.send(Msg::Timer(TimerId::DragScroll)).is_empty(), "let go: nothing scrolls any more");
}

// ── The list of folders in settings ─────────────────────────────────────────────

#[test]
fn a_folder_can_be_taken_off_the_list_with_its_directory_left_alone() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Folders));
    app.context(Target::FolderRow(WORK));
    assert_eq!(app.labels(), ["Открыть в Проводнике", "Значок…", "Убрать из списка", "Удалить папку…"]);
    let effects = app.pick("Убрать из списка");
    assert!(app.s.folder(WORK).is_none() && app.saved());
    assert!(!effects.iter().any(|e| matches!(e, Effect::Fs(_))), "nothing on disk is touched");
    assert_eq!(app.toast_text(), "«Работа» убрана из списка");
    app.click(Target::Undo);
    assert!(app.s.folder(WORK).is_some(), "and it can be taken back");
}

#[test]
fn deleting_a_folder_from_the_list_asks_first_and_recycles_its_directory() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.context(Target::FolderPin(WORK));
    assert!(app.pick("Удалить папку…").is_empty(), "first the question");
    assert_eq!(app.s.confirm, Some(Confirm::DeleteFolder(WORK)));
    assert_eq!(app.agree(), vec![Effect::Fs(FsRequest::Recycle { paths: vec!["C:\\Работа".into()] })]);
    assert!(app.s.folder(WORK).is_some(), "it stays listed until the disk has agreed");
    app.send(Msg::Fs(Ok(FsOutcome::Recycled { names: vec!["Работа".into()] })));
    assert!(app.s.folder(WORK).is_none() && app.saved());

    // A directory the Recycle Bin would not take stays, and so does its folder.
    let mut app = App::new();
    app.click(Target::Gear);
    app.context(Target::FolderRow(GAMES));
    app.pick("Удалить папку…");
    app.agree();
    app.send(Msg::Fs(Err(Failure::NotRecycled)));
    assert!(app.s.folder(GAMES).is_some());
    app.send(Msg::Fs(Ok(FsOutcome::Recycled { names: vec!["other.txt".into()] })));
    assert!(app.s.folder(GAMES).is_some(), "a later deletion of something else does not take it along");
}

// ── Where the folders gather ────────────────────────────────────────────────────

#[test]
fn folders_that_do_not_fill_the_panel_can_gather_at_its_end() {
    let mut app = App::new();
    app.click(Target::Gear);
    let first = |app: &App| view::panel::layout(&app.s, &MonoMeasure).tabs[0].start;
    let (left, strip) = (first(&app), view::panel::strip_span(&app.s, &MonoMeasure));
    app.click(Target::Seg(SegKey::Align, 2));
    assert_eq!(app.s.behavior.align, Align::Right);
    let l = view::panel::layout(&app.s, &MonoMeasure);
    let last = l.tabs.last().expect("folders");
    assert!(first(&app) > left, "the folders moved away from the start");
    assert!(((last.start + last.len) - (strip.1 - strip.0)).abs() < 1.5, "and end where the strip ends");
    assert!(app.saved());
}

// ── Names that follow the language ──────────────────────────────────────────────

#[test]
fn the_starter_folders_are_called_by_their_names_in_the_language_in_use() {
    let named = |title: &str| FolderConfig {
        path: format!("C:\\Users\\me\\{title}").into(),
        title: title.into(),
        icon: None,
        pinned: true,
        id: None,
        picture: None,
        query: None,
    };
    let folders = vec![named("Музыка"), named("Downloads"), named("Мои игры")];
    let mut app = App {
        s: AppState::new(Config { folders, ..Config::default() }, Size::new(1440.0, 810.0), Lang::En),
        effects: Vec::new(),
        held: Mods::default(),
    };
    let titles = |app: &App| app.s.folders.iter().map(|f| f.title.clone()).collect::<Vec<_>>();
    assert_eq!(titles(&app), ["Music", "Downloads", "Мои игры"], "named when the interface was Russian, read in English now");
    assert_eq!(app.s.folders[0].icon, Icon::Note, "and still wearing the icon of what it is");

    app.click(Target::Gear);
    app.click(Target::Button(ButtonKey::Language));
    app.pick("Deutsch");
    assert_eq!(titles(&app), ["Musik", "Downloads", "Мои игры"], "a name the user gave is nobody's to change");
    assert!(app.saved());
}

// ── The wall of pictures ────────────────────────────────────────────────────────

fn pictures(count: usize) -> Vec<Entry> {
    (0..count).map(|n| file(&format!("p{n:05}.png"))).collect()
}

impl App {
    /// A panel whose folder windows show their entries as a wall of pictures.
    fn mosaic() -> Self {
        let mut app = Self::new();
        app.s.behavior.view = ViewMode::Mosaic;
        app
    }

    /// Opens a folder and delivers its listing; returns what the listing asked for.
    fn open_wall(&mut self, entries: Vec<Entry>) -> Vec<Effect> {
        self.click(Target::Tab(WORK));
        let total = entries.len();
        self.send(Msg::Listed { dir: "C:\\Работа".into(), result: Ok(entries), total })
    }

    /// Answers the request for sizes that was made last, as the worker would: every
    /// picture asked about gets the size `of` gives for its name.
    fn answer_sizes(&mut self, of: impl Fn(&str) -> (u32, u32)) -> Vec<Effect> {
        let asked = self.effects.iter().rev().find_map(|effect| match effect {
            Effect::ReadSizes { dir, wanted } => Some((dir.clone(), wanted.clone())),
            _ => None,
        });
        let (dir, wanted) = asked.expect("sizes were asked for");
        let sizes = wanted.into_iter().map(|(name, _)| (of(&name), name)).map(|(size, name)| (name, size)).collect();
        self.send(Msg::Sized { dir, sizes })
    }

    /// Answers every request for sizes until no more is made.
    fn size_all(&mut self, of: impl Fn(&str) -> (u32, u32)) {
        let mut answered = self.answer_sizes(&of);
        while asked_for(&answered).is_some() {
            answered = self.answer_sizes(&of);
        }
    }

    fn wall_scene(&self) -> crate::scene::Scene {
        view::flyout::build(&self.s, &MonoMeasure).expect("a folder window").scene
    }

    fn tiles_shown(&self) -> Vec<String> {
        let name = |target: &Target| match target {
            Target::Item(name) => Some(name.clone()),
            _ => None,
        };
        self.wall_scene().hits.iter().filter_map(|hit| name(&hit.target)).collect()
    }
}

/// The names a request for sizes asks about, if `effects` hold one.
fn asked_for(effects: &[Effect]) -> Option<Vec<String>> {
    effects.iter().find_map(|effect| match effect {
        Effect::ReadSizes { wanted, .. } => Some(wanted.iter().map(|(name, _)| name.clone()).collect()),
        _ => None,
    })
}

#[test]
fn a_wall_of_pictures_asks_for_their_sizes_a_batch_at_a_time_from_the_top() {
    let mut app = App::mosaic();
    let mut entries = pictures(600);
    entries.extend([dir("Архив"), file("notes.txt"), file("clip.mp4")]);
    let asked = asked_for(&app.open_wall(entries)).expect("the listing asks at once");
    assert_eq!(asked.len(), SIZES_AT_ONCE, "no more in one go: whatever else waits for the disk gets its turn");
    assert_eq!((asked[0].as_str(), asked[511].as_str()), ("p00000.png", "p00511.png"), "from the top, in order");

    assert!(asked_for(&app.send(Msg::PointerLeft)).is_none(), "nothing more is asked while the answer is on its way");
    let more = asked_for(&app.answer_sizes(|_| (300, 400))).expect("the answer brings the next batch");
    assert_eq!((more.len(), more[0].as_str()), (88, "p00512.png"), "only pictures tell a size: no folder, no text, no video");

    assert!(asked_for(&app.answer_sizes(|_| (300, 400))).is_none(), "with every size in, nothing is asked");
    assert!(asked_for(&app.send(Msg::PointerLeft)).is_none());
    assert!(app.open().shown().iter().filter(|entry| entry.tells_its_size()).all(|entry| entry.pixels == (300, 400)));
}

#[test]
fn nothing_is_read_for_a_folder_that_is_not_shown_as_a_wall() {
    let mut app = App::new();
    assert!(asked_for(&app.open_wall(pictures(20))).is_none());
    assert!(app.open().shown().iter().all(|entry| entry.wall == 0), "nor is a shape worked out");
}

#[test]
fn a_wall_stands_behind_blocks_until_the_pictures_at_its_top_have_told_their_sizes() {
    let mut app = App::mosaic();
    app.open_wall(pictures(30));
    let scene = app.wall_scene();
    assert!(app.tiles_shown().is_empty(), "laid before the sizes, it would shift as they came");
    assert!(scene.nodes.iter().any(|node| node.pulse), "blocks in the shapes of pictures hold the room");

    app.answer_sizes(|_| (300, 400));
    let scene = app.wall_scene();
    assert!(!app.tiles_shown().is_empty(), "now the wall is there");
    assert!(!scene.nodes.iter().any(|node| node.pulse));
    let picture = scene.nodes.iter().find(|node| matches!(node.paint, Paint::Picture { .. })).expect("a picture fills its tile");
    assert!((picture.rect.h / picture.rect.w - 400.0 / 300.0).abs() < 0.02, "in the picture's own proportions: {:?}", picture.rect);
}

#[test]
fn a_picture_longer_one_way_than_a_tile_may_be_shows_its_middle() {
    let mut app = App::mosaic();
    app.open_wall(pictures(3));
    app.answer_sizes(|name| match name {
        "p00000.png" => (100, 5000),
        "p00001.png" => (5000, 100),
        _ => (1, 1),
    });
    let shapes: Vec<u16> = app.open().shown().iter().map(|entry| entry.wall).collect();
    assert_eq!(shapes, [2400, 450, 1000], "a strip is held to what a tile may be; a picture that told no size is a square");
}

#[test]
fn only_the_tiles_that_show_are_made_however_many_pictures_the_folder_holds() {
    let mut app = App::mosaic();
    app.open_wall(pictures(5000));
    app.size_all(|name| if name.as_bytes()[5] % 2 == 0 { (300, 400) } else { (400, 300) });
    let at_top = app.tiles_shown();
    assert!((10..60).contains(&at_top.len()), "{} tiles for 5000 pictures", at_top.len());
    assert!(app.wall_scene().nodes.len() < 600);

    app.s.open.as_mut().expect("open").scroll = 40_000.0;
    let deep = app.tiles_shown();
    assert!((10..60).contains(&deep.len()), "{} tiles deep in the wall", deep.len());
    assert!(deep.iter().all(|name| !at_top.contains(name)), "and they are other pictures");
}

#[test]
fn what_is_at_the_top_of_the_window_stays_there_when_sizes_come_in_for_pictures_above_it() {
    let mut app = App::mosaic();
    app.open_wall(pictures(1200));
    app.answer_sizes(|_| (300, 300));
    // The user has run ahead of the reading: picture 900 has told no size yet.
    let held = Target::Item("p00900.png".into());
    let l = view::flyout::layout(&app.s, &MonoMeasure).expect("a layout");
    app.s.open.as_mut().expect("open").scroll = l.wall.as_ref().expect("a wall").placed[900].top - 20.0;
    let before = app.wall_scene().hit_rect(&held);

    // The pictures between come in, every one twice as tall as the square it held.
    app.answer_sizes(|_| (300, 600));
    let after = app.wall_scene().hit_rect(&held);
    assert_eq!((after.x, after.y), (before.x, before.y), "the wall grew above it, and the window went along");
    assert!(after.h > before.h, "the picture itself took its shape");
}

#[test]
fn a_folder_read_again_keeps_the_sizes_of_the_pictures_that_did_not_change() {
    let mut app = App::mosaic();
    let aged = |modified: u64| -> Vec<Entry> { pictures(40).into_iter().map(|entry| Entry { size: 10, modified, ..entry }).collect() };
    app.open_wall(aged(100));
    app.size_all(|_| (300, 400));

    // The disk changed and the directory was read again: the worker knows no sizes.
    let again = app.send(Msg::Listed { dir: "C:\\Работа".into(), result: Ok(aged(100)), total: 40 });
    assert!(asked_for(&again).is_none(), "nothing is read twice");
    assert!(!app.tiles_shown().is_empty(), "and the wall never left for its blocks");
    assert!(app.open().shown().iter().all(|entry| entry.pixels == (300, 400)));

    let mut changed = aged(100);
    changed[7].modified = 200;
    let again = app.send(Msg::Listed { dir: "C:\\Работа".into(), result: Ok(changed), total: 40 });
    assert_eq!(asked_for(&again), Some(vec!["p00007.png".to_owned()]), "a picture that was written anew is read anew");
}

#[test]
fn sizes_that_come_back_for_entries_put_in_another_order_are_found_by_name() {
    let mut app = App::mosaic();
    app.open_wall(pictures(5));
    let sizes = (0..5).rev().map(|n| (format!("p{n:05}.png"), (100 + n, 100))).collect();
    app.send(Msg::Sized { dir: "C:\\Работа".into(), sizes });
    let read: Vec<u32> = app.open().shown().iter().map(|entry| entry.pixels.0).collect();
    assert_eq!(read, [100, 101, 102, 103, 104]);
}

#[test]
fn sizes_for_a_directory_the_window_has_left_are_dropped() {
    let mut app = App::mosaic();
    app.open_wall(pictures(5));
    app.send(Msg::Sized { dir: "C:\\Игры".into(), sizes: vec![("p00000.png".into(), (9, 9))] });
    assert_eq!(app.open().shown()[0].pixels, (0, 0));
}

#[test]
fn turning_a_folder_on_show_into_a_wall_reads_sizes_and_not_the_directory() {
    let mut app = App::new();
    app.open_wall(pictures(12));
    app.click(Target::ViewButton);
    let effects = app.pick("Мозаика");
    assert!(asked_for(&effects).is_some_and(|asked| asked.len() == 12));
    assert!(!effects.iter().any(|effect| matches!(effect, Effect::ListDir(_))), "what is on show is what is laid");
    assert_eq!(app.s.config().behavior.view, ViewMode::Mosaic);
    assert!(app.open().shown().iter().all(|entry| entry.wall == 1000), "a square each until its size is read");
}

#[test]
fn in_a_wall_up_and_down_keep_to_the_column() {
    let mut app = App::mosaic();
    app.open_wall(pictures(7));
    // Five columns. The second picture is the shortest of the first row, so the sixth
    // goes under it; the fifth is the next shortest and takes the seventh.
    app.answer_sizes(|name| match name {
        "p00001.png" => (400, 200),
        "p00004.png" => (400, 300),
        _ => (300, 400),
    });
    assert_eq!(view::flyout::layout(&app.s, &MonoMeasure).expect("a layout").columns, 5);
    app.key(Key::Down);
    assert_eq!(app.cursor_name().as_deref(), Some("p00000.png"), "the first press lands on the first picture in view");
    app.key(Key::Right);
    app.key(Key::Down);
    assert_eq!(app.cursor_name().as_deref(), Some("p00005.png"), "the one under it, not the one five further on");
    app.key(Key::Right);
    assert_eq!(app.cursor_name().as_deref(), Some("p00006.png"));
    app.key(Key::Up);
    assert_eq!(app.cursor_name().as_deref(), Some("p00004.png"));
    app.key(Key::End);
    app.key(Key::Home);
    assert_eq!(app.cursor_name().as_deref(), Some("p00000.png"));
}

#[test]
fn what_is_not_a_picture_keeps_its_place_in_the_wall_with_its_icon_and_name() {
    let mut app = App::mosaic();
    app.open_wall(vec![dir("Архив"), file("Отчёт.docx"), file("p.png")]);
    app.answer_sizes(|_| (300, 400));
    let scene = app.wall_scene();
    assert!(scene.has_text("Архив") && scene.has_text("Отчёт.docx"));
    assert_eq!(
        scene.nodes.iter().filter(|node| matches!(node.paint, Paint::Picture { .. })).count(),
        1,
        "the picture alone fills its tile"
    );
    assert!(scene.drops.iter().any(|spot| spot.target == Target::Item("Архив".into())), "a folder takes files in here too");
    assert!(scene.hits.iter().filter(|hit| matches!(hit.target, Target::Item(_))).all(|hit| hit.grab), "and every tile can be picked up");
}

#[test]
fn a_wall_of_twenty_thousand_tiles_is_laid_in_no_time_to_speak_of() {
    let mut app = App::mosaic();
    app.open_wall(pictures(20_000));
    app.size_all(|name| (300, 200 + u32::from(name.as_bytes()[5]) * 3));
    let started = std::time::Instant::now();
    for _ in 0..20 {
        assert!(view::flyout::build(&app.s, &MonoMeasure).is_some());
    }
    // An unoptimised build lays it in a couple of milliseconds. The bound leaves room
    // for a slow machine with other tests running beside this one: what it is there to
    // catch is a wall that costs more the longer it is, which would take seconds.
    let each = started.elapsed() / 20;
    assert!(each < std::time::Duration::from_millis(100), "one frame of the wall took {each:?}");
}

#[test]
fn ctrl_with_the_wheel_brings_the_pictures_of_a_wall_closer_or_sets_them_further_off() {
    let mut app = App::mosaic();
    app.open_wall(pictures(60));
    app.size_all(|_| (300, 400));
    let columns = |app: &App| view::flyout::layout(&app.s, &MonoMeasure).expect("a layout").columns;
    let width = |app: &App| app.wall_scene().hit_rect(&Target::Item("p00000.png".into())).w;
    let (five, usual) = (columns(&app), width(&app));
    assert_eq!(five, 5);

    app.send(Msg::Zoom { surface: Surface::Flyout, closer: true });
    assert_eq!(columns(&app), 4, "a column fewer");
    assert!(width(&app) > usual + 20.0, "and so every picture is larger");
    assert!(app.saved(), "the choice is kept");

    for _ in 0..10 {
        app.send(Msg::Zoom { surface: Surface::Flyout, closer: true });
    }
    assert_eq!(columns(&app), 2, "no closer than two columns");
    for _ in 0..10 {
        app.send(Msg::Zoom { surface: Surface::Flyout, closer: false });
    }
    assert_eq!(columns(&app), 8, "no further off than eight");
    assert_eq!(app.s.config().behavior.mosaic_columns.get(), 8);
}

#[test]
fn what_is_at_the_top_of_a_wall_stays_in_view_when_its_pictures_change_size() {
    let mut app = App::mosaic();
    app.open_wall(pictures(400));
    app.size_all(|_| (300, 400));
    let held = Target::Item("p00200.png".into());
    let l = view::flyout::layout(&app.s, &MonoMeasure).expect("a layout");
    app.s.open.as_mut().expect("open").scroll = l.wall.as_ref().expect("a wall").placed[200].top - 12.0;
    let before = app.wall_scene().hit_rect(&held);

    app.send(Msg::Zoom { surface: Surface::Flyout, closer: true });
    let after = app.wall_scene().hit_rect(&held);
    assert_eq!(after.y, before.y, "the picture looked at did not run away");
}

#[test]
fn the_wheel_with_ctrl_changes_the_wall_only_while_the_wall_is_on_show() {
    let mut app = App::new();
    app.open_wall(pictures(60));
    app.send(Msg::Zoom { surface: Surface::Flyout, closer: true });
    assert_eq!(app.s.behavior.mosaic_columns.get(), 5, "in icons it is the icons that grow");
    let mut app = App::mosaic();
    app.open_wall(pictures(60));
    app.send(Msg::Zoom { surface: Surface::Panel, closer: true });
    assert_eq!(app.s.behavior.mosaic_columns.get(), 5, "nor over the panel");
    assert!(!app.saved());
}

#[test]
fn a_wall_without_pictures_of_files_is_laid_plainly_and_reads_no_sizes() {
    let mut app = App::mosaic();
    app.s.behavior.thumbnails = false;
    assert!(asked_for(&app.open_wall(pictures(30))).is_none(), "no picture is shown, so none is measured");
    let scene = app.wall_scene();
    assert!(!app.tiles_shown().is_empty(), "the entries are there at once");
    assert!(!scene.nodes.iter().any(|node| matches!(node.paint, Paint::Picture { .. })));
    assert!(scene.has_text("p00000.png"), "each with its icon and its name");
    let tiles: Vec<f32> = scene.hits.iter().filter(|hit| matches!(hit.target, Target::Item(_))).map(|hit| hit.rect.h).collect();
    assert!(tiles.windows(2).all(|pair| pair[0] == pair[1]), "all of one shape");
}

#[test]
fn a_picture_in_a_wall_says_its_name_under_the_pointer() {
    let mut app = App::mosaic();
    app.open_wall(pictures(3));
    app.answer_sizes(|_| (300, 400));
    let scene = app.wall_scene();
    let target = Target::Item("p00001.png".into());
    let name = scene.nodes.iter().find(|node| matches!(&node.paint, Paint::Text { text, .. } if text == "p00001.png")).expect("its name");
    assert_eq!(name.hover, Some((target, HoverKind::Highlight)), "shown only while the pointer is on the picture");
}

// ── Hidden entries and the endings of names ─────────────────────────────────────

#[test]
fn ctrl_h_brings_hidden_entries_into_view_and_everything_is_read_anew() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    let effects = app.key_with(Key::Char('h'), CTRL);
    assert!(app.s.behavior.show_hidden && app.saved());
    assert!(effects.contains(&Effect::ListDir("C:\\Работа".into())), "what is on show was read by the other rule");
    let counted = effects.iter().filter(|effect| matches!(effect, Effect::CountDir { .. })).count();
    assert_eq!(counted, 3, "and so was what every folder of the panel is said to hold");

    app.key_with(Key::Char('h'), CTRL);
    assert!(!app.s.behavior.show_hidden, "pressed again, they go out of sight");
    assert!(!app.s.config().behavior.show_hidden);
}

#[test]
fn the_switch_for_hidden_entries_does_what_the_keys_do() {
    let mut app = App::new();
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Window));
    let effects = app.click(Target::Switch(SwitchKey::Hidden));
    assert!(app.s.behavior.show_hidden);
    assert!(effects.iter().any(|effect| matches!(effect, Effect::CountDir { .. })));
}

#[test]
fn an_entry_that_windows_hides_is_shown_paler_than_the_others() {
    let mut app = App::new();
    let hidden = Entry { attributes: 0x2, ..file("тайна.txt") };
    app.open_with(WORK, vec![hidden, file("явь.txt")]);
    let scene = view::flyout::build(&app.s, &MonoMeasure).expect("a folder window").scene;
    let opacity = |name: &str| {
        let text = |node: &&crate::scene::Node| matches!(&node.paint, Paint::Text { text, .. } if text == name);
        scene.nodes.iter().find(text).unwrap_or_else(|| panic!("{name} is shown")).opacity
    };
    assert!(opacity("тайна.txt") < 0.7 && opacity("явь.txt") == 1.0);
}

#[test]
fn files_can_be_named_without_what_comes_after_the_last_dot() {
    let mut app = App::new();
    app.open_with(WORK, vec![dir("Архив.2024"), file("Отчёт.docx"), file(".gitignore"), file("Steam.lnk")]);
    let texts = |app: &App| view::flyout::build(&app.s, &MonoMeasure).expect("a folder window").scene.texts().join("|");
    assert!(texts(&app).contains("Отчёт.docx"));

    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::Window));
    app.click(Target::Switch(SwitchKey::Extensions));
    assert!(!app.s.behavior.extensions && app.saved());
    app.send(Msg::Dismiss);
    app.open_with(WORK, vec![dir("Архив.2024"), file("Отчёт.docx"), file(".gitignore"), file("Steam.lnk")]);
    let shown = texts(&app);
    assert!(shown.contains("Отчёт") && !shown.contains("Отчёт.docx"), "{shown}");
    assert!(shown.contains("Архив.2024"), "a folder's name is all name: {shown}");
    assert!(shown.contains(".gitignore"), "and so is a name that is nothing but an ending: {shown}");
    assert!(shown.contains("Steam") && !shown.contains("Steam.lnk"));
}

#[test]
fn the_rename_field_holds_the_whole_name_even_where_endings_are_not_shown() {
    let mut app = App::new();
    app.s.behavior.extensions = false;
    app.open_with(WORK, work_files());
    app.item_menu("Отчёт.docx", "Переименовать");
    assert_eq!(app.open().rename.as_ref().map(|r| r.value.as_str()), Some("Отчёт.docx"), "what a file is, is not changed blindly");
}

// ── Columns ─────────────────────────────────────────────────────────────────────

impl App {
    /// A panel whose folder windows show the way down in columns.
    fn columns() -> Self {
        let mut app = Self::new();
        app.s.behavior.view = ViewMode::Columns;
        app
    }

    /// Delivers the listing of a directory, whichever column shows it.
    fn list_dir(&mut self, dir: &str, entries: Vec<Entry>) -> Vec<Effect> {
        let total = entries.len();
        self.send(Msg::Listed { dir: dir.into(), result: Ok(entries), total })
    }

    fn levels(&self) -> Vec<usize> {
        view::flyout::layout(&self.s, &MonoMeasure).expect("a layout").panes.iter().map(|pane| pane.level).collect()
    }
}

fn listed(effects: &[Effect]) -> Vec<String> {
    let dir = |effect: &Effect| match effect {
        Effect::ListDir(dir) => Some(dir.to_string_lossy().into_owned()),
        _ => None,
    };
    effects.iter().filter_map(dir).collect()
}

#[test]
fn a_folder_entered_in_columns_keeps_its_parent_beside_it() {
    let mut app = App::columns();
    app.open_with(WORK, work_files());
    assert_eq!(app.levels(), [0], "the folder of the panel alone, to begin with");

    let effects = app.click(Target::Item("Архив".into()));
    assert_eq!(app.open().rel, ["Архив"]);
    assert_eq!(app.levels(), [0, 1], "its parent has the column to the left");
    assert_eq!(app.open().panes[0].listing.entries().len(), 3, "with what was read for it, not read again first");
    assert_eq!(app.open().listing, Listing::Loading);
    assert!(listed(&effects).contains(&"C:\\Работа\\Архив".to_owned()));

    app.list_dir("C:\\Работа\\Архив", vec![dir("2023"), file("старое.txt")]);
    let scene = app.wall_scene();
    assert!(scene.has_text("Отчёт.docx") && scene.has_text("старое.txt"), "both columns are on show");
    assert!(scene.has_hit(&Target::PaneItem(0, "Архив".into())) && scene.has_hit(&Target::Item("2023".into())));
    let parent = scene.hit_rect(&Target::PaneItem(0, "Бюджет.xlsx".into()));
    let child = scene.hit_rect(&Target::Item("старое.txt".into()));
    assert!(child.x > parent.right(), "side by side: {parent:?} {child:?}");
}

#[test]
fn a_folder_clicked_in_a_column_above_replaces_what_lay_below_it() {
    let mut app = App::columns();
    app.open_with(WORK, vec![dir("Архив"), dir("Проекты"), file("a.txt")]);
    app.click(Target::Item("Архив".into()));
    app.list_dir("C:\\Работа\\Архив", vec![dir("2023")]);
    app.click(Target::Item("2023".into()));
    app.list_dir("C:\\Работа\\Архив\\2023", vec![file("old.txt")]);
    assert_eq!(app.levels(), [0, 1, 2]);

    let effects = app.click(Target::PaneItem(0, "Проекты".into()));
    assert_eq!(app.open().rel, ["Проекты"]);
    assert_eq!(app.levels(), [0, 1], "the columns of the other way down are gone");
    assert!(listed(&effects).contains(&"C:\\Работа\\Проекты".to_owned()));
    assert_eq!(app.open().panes[0].listing.entries().len(), 3, "the column that was clicked in stays as it was");
}

#[test]
fn a_file_clicked_in_a_column_above_is_opened_from_where_it_lies() {
    let mut app = App::columns();
    app.open_with(WORK, work_files());
    app.click(Target::Item("Архив".into()));
    let effects = app.click(Target::PaneItem(0, "Отчёт.docx".into()));
    assert!(effects.contains(&Effect::Open("C:\\Работа\\Отчёт.docx".into())));
}

#[test]
fn going_back_up_in_columns_shows_at_once_what_was_read_before() {
    let mut app = App::columns();
    app.open_with(WORK, work_files());
    app.click(Target::Item("Архив".into()));
    app.list_dir("C:\\Работа\\Архив", vec![file("старое.txt")]);

    app.key(Key::Left);
    assert!(app.open().rel.is_empty());
    assert_eq!(app.open().listing.entries().len(), 3, "no blocks standing in: the column was there all along");
    assert!(app.open().panes.is_empty());
    app.list_dir("C:\\Работа", work_files());
    assert_eq!(app.cursor_name().as_deref(), Some("Архив"), "the keyboard is on the folder it came out of");

    app.key(Key::Right);
    assert_eq!(app.open().rel, ["Архив"], "and right goes into the folder the keyboard is on");
    app.key(Key::Left);
    app.list_dir("C:\\Работа", work_files());
    app.key(Key::Down);
    app.key(Key::Right);
    assert!(app.open().rel.is_empty(), "a file is not gone into");
}

#[test]
fn the_column_of_a_directory_above_keeps_up_with_the_disk() {
    let mut app = App::columns();
    app.open_with(WORK, work_files());
    app.click(Target::Item("Архив".into()));
    app.list_dir("C:\\Работа\\Архив", vec![file("старое.txt")]);

    let effects = app.send(Msg::Timer(TimerId::Refresh));
    let read = listed(&effects);
    assert!(read.contains(&"C:\\Работа".to_owned()) && read.contains(&"C:\\Работа\\Архив".to_owned()), "both columns are read: {read:?}");
    app.list_dir("C:\\Работа", vec![dir("Архив"), file("новое.txt")]);
    assert!(app.wall_scene().has_text("новое.txt"));
    assert_eq!(app.open().listing.entries().len(), 1, "the column of the directory the window is in is not touched by it");
}

#[test]
fn the_wheel_turns_the_column_the_pointer_is_over() {
    let mut app = App::columns();
    let many: Vec<Entry> = std::iter::once(dir("Архив")).chain((0..80).map(|n| file(&format!("f{n:03}.txt")))).collect();
    app.open_with(WORK, many);
    app.click(Target::Item("Архив".into()));
    app.list_dir("C:\\Работа\\Архив", (0..80).map(|n| file(&format!("g{n:03}.txt"))).collect());

    app.pointer(PointerKind::Enter, Target::PaneItem(0, "f001.txt".into()));
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: 200.0 });
    assert_eq!((app.open().panes[0].scroll, app.open().scroll), (200.0, 0.0));

    app.pointer(PointerKind::Enter, Target::Item("g001.txt".into()));
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: 90.0 });
    assert_eq!((app.open().panes[0].scroll, app.open().scroll), (200.0, 90.0));
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: 1e6 });
    app.pointer(PointerKind::Enter, Target::Pane(0));
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: 1e6 });
    let l = view::flyout::layout(&app.s, &MonoMeasure).expect("a layout");
    assert_eq!(app.open().panes[0].scroll, l.panes[0].scroll.max, "no further than the column is long");
}

#[test]
fn only_the_last_three_directories_of_the_way_down_have_columns() {
    let mut app = App::columns();
    app.open_with(WORK, vec![dir("a")]);
    for (at, name) in ["a", "b", "c", "d"].into_iter().enumerate() {
        app.click(Target::Item(name.into()));
        let here = format!("C:\\Работа\\{}", ["a", "b", "c", "d"][..=at].join("\\"));
        let next = ["b", "c", "d", "e"][at];
        app.list_dir(&here, vec![dir(next)]);
    }
    assert_eq!(app.open().rel.len(), 4);
    assert_eq!(app.levels(), [2, 3, 4]);
    assert_eq!(app.open().panes.len(), 4, "the others are kept, for the way back");
}

#[test]
fn choosing_columns_for_a_folder_on_show_reads_the_directories_above_it() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::Item("Архив".into()));
    app.list_dir("C:\\Работа\\Архив", vec![file("старое.txt")]);
    assert!(app.open().panes.is_empty(), "no other view keeps them");

    app.click(Target::ViewButton);
    let effects = app.pick("Колонки");
    assert_eq!(app.open().panes.len(), 1);
    assert!(listed(&effects).contains(&"C:\\Работа".to_owned()));
    app.list_dir("C:\\Работа", work_files());
    assert!(app.wall_scene().has_hit(&Target::PaneItem(0, "Архив".into())));

    // The choice of a view is still open: another is picked from it at once.
    app.pick("Таблица");
    assert!(app.open().panes.is_empty() && app.levels().is_empty());
}

#[test]
fn a_column_of_thousands_makes_only_the_lines_that_show() {
    let mut app = App::columns();
    let many: Vec<Entry> = std::iter::once(dir("Архив")).chain((0..5000).map(|n| file(&format!("f{n:04}.txt")))).collect();
    app.open_with(WORK, many);
    app.click(Target::Item("Архив".into()));
    app.list_dir("C:\\Работа\\Архив", (0..5000).map(|n| file(&format!("g{n:04}.txt"))).collect());
    let scene = app.wall_scene();
    assert!(scene.hits.len() < 60, "{} hits for two columns of five thousand", scene.hits.len());
}

#[test]
fn what_a_search_finds_in_the_view_in_columns_is_shown_as_a_table() {
    let mut app = App::columns();
    app.open_with(WORK, work_files());
    app.key_with(Key::Char('f'), CTRL);
    app.send(Msg::Edit(EditMsg::Changed("отч".into())));
    app.send(Msg::Found {
        dir: "C:\\Работа".into(), query: "отч".into(), entries: vec![file("Архив\\Отчёт 2023.docx")]
    });
    assert!(app.levels().is_empty(), "it comes from many directories at once");
    assert!(app.wall_scene().has_hit(&Target::Item("Архив\\Отчёт 2023.docx".into())));
}

#[test]
fn a_folder_in_a_column_above_takes_files_in() {
    let mut app = App::columns();
    app.open_with(WORK, vec![dir("Архив"), dir("Проекты")]);
    app.click(Target::Item("Архив".into()));
    app.list_dir("C:\\Работа\\Архив", vec![file("старое.txt")]);
    let spots = app.flyout_spots();
    assert!(spots.contains(&(Target::PaneItem(0, "Проекты".into()), into("C:\\Работа\\Проекты"))), "{spots:?}");
}

// ── The list ────────────────────────────────────────────────────────────────────

#[test]
fn the_list_is_chosen_like_any_view_and_the_wheel_and_the_keys_turn_it_sideways() {
    let mut app = App::new();
    app.open_with(WORK, (0..400).map(|n| file(&format!("f{n:03}.txt"))).collect());
    app.click(Target::ViewButton);
    app.pick("Список");
    app.send(Msg::Dismiss);
    assert_eq!(app.s.behavior.view, ViewMode::List);
    assert!(app.saved());
    let l = view::flyout::layout(&app.s, &MonoMeasure).expect("open");
    let rows = l.list_rows.expect("names in columns");
    // A notch of the wheel is a whole column, whatever a notch is worth; a longer turn
    // is as many columns as it covers.
    let stride = l.column_w + 4.0;
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: 64.0 });
    assert_eq!(app.open().scroll, stride, "the wheel moves the columns, a whole one at a time");
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: 2.1 * stride });
    assert_eq!(app.open().scroll, 3.0 * stride);
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: -64.0 });
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: -64.0 });
    assert_eq!(app.open().scroll, stride);
    // The keyboard starts on the first name of the first column in view.
    app.key(Key::Down);
    assert_eq!(app.open().cursor, Some(rows));
    app.key(Key::End);
    assert_eq!((app.open().cursor, app.open().scroll), (Some(399), l.scroll.max), "the last column is brought in");
    app.key(Key::Home);
    assert_eq!((app.open().cursor, app.open().scroll), (Some(0), 0.0));
    // The bar under the columns is dragged from end to end.
    app.send(Msg::Drag { target: Target::ScrollBar(Surface::Flyout), fraction: 1.0, spot: Point::new(1.0, 0.5) });
    assert_eq!(app.open().scroll, l.scroll.max);
}

// ── How large things are drawn ──────────────────────────────────────────────────

fn zoom(app: &mut App, closer: bool) -> Vec<Effect> {
    app.send(Msg::Zoom { surface: Surface::Flyout, closer })
}

#[test]
fn ctrl_with_the_wheel_makes_icons_larger_and_smaller_within_what_a_tile_may_be() {
    let mut app = App::new();
    app.open_with(WORK, (0..200).map(|n| file(&format!("f{n:03}.txt"))).collect());
    assert_eq!(zoom(&mut app, false), vec![], "they are as small as they get");
    assert_eq!(zoom(&mut app, true), vec![Effect::SaveConfig]);
    assert_eq!(app.s.behavior.icon_size.get(), 52);
    (0..20).for_each(|_| drop(zoom(&mut app, true)));
    assert_eq!(app.s.behavior.icon_size.get(), 160, "and no larger than this");
    // The window grows wider for the largest, so that more than two stand side by side.
    let l = view::flyout::layout(&app.s, &MonoMeasure).expect("open");
    assert!(l.columns >= 3 && l.column_w >= 192.0, "{} columns of {}", l.columns, l.column_w);
}

#[test]
fn what_was_at_the_top_of_a_scrolled_window_stays_there_when_the_icons_change_size() {
    let mut app = App::new();
    app.open_with(WORK, (0..200).map(|n| file(&format!("f{n:03}.txt"))).collect());
    let before = view::flyout::layout(&app.s, &MonoMeasure).expect("open");
    app.send(Msg::Wheel { surface: Surface::Flyout, delta: 10.0 * before.pitch });
    let held = before.first_in_view(app.open().scroll, 200);
    zoom(&mut app, true);
    let after = view::flyout::layout(&app.s, &MonoMeasure).expect("open");
    let tile = after.tile(held, app.open().scroll);
    assert!((tile.y - after.grid.y).abs() < after.pitch, "the row it is in is the one at the top: {tile:?}");
    assert!(tile.y >= after.grid.y - 0.5);
}

#[test]
fn in_lines_the_wheel_with_ctrl_sets_them_closer_or_further_apart() {
    let mut app = App::new();
    app.s.behavior.view = ViewMode::Details;
    app.open_with(WORK, (0..40).map(|n| file(&format!("f{n:02}.txt"))).collect());
    let line = |app: &App| view::flyout::layout(&app.s, &MonoMeasure).expect("open").pitch;
    let usual = line(&app);
    zoom(&mut app, false);
    assert_eq!(app.s.behavior.density, Density::Compact);
    assert!(line(&app) < usual);
    assert_eq!(zoom(&mut app, false), vec![], "no closer than that");
    zoom(&mut app, true);
    zoom(&mut app, true);
    assert_eq!(app.s.behavior.density, Density::Comfortable);
    assert!(line(&app) > usual && app.saved());
    // The list and the columns stand by the same setting.
    app.s.behavior.view = ViewMode::List;
    assert_eq!(line(&app), Density::Comfortable.line() + 4.0);
}

// ── The choice of a view ────────────────────────────────────────────────────────

fn view_choice(app: &App) -> crate::scene::Scene {
    view::menu::build(&app.s, &MonoMeasure).expect("the choice of a view").scene
}

#[test]
fn the_choice_of_a_view_holds_what_sizes_the_view_on_show() {
    let mut app = App::new();
    app.open_with(WORK, (0..200).map(|n| file(&format!("f{n:03}.txt"))).collect());
    app.click(Target::ViewButton);
    let scene = view_choice(&app);
    for view in ["Значки", "Список", "Таблица", "Колонки", "Мозаика"] {
        assert!(scene.has_text(view), "{view} is offered");
    }
    assert!(scene.has_text("Размер значков") && scene.has_text("40 px") && scene.has_hit(&Target::Range(RangeKey::IconSize)));
    // The slider is dragged, and the menu stays where it is.
    app.send(Msg::Drag { target: Target::Range(RangeKey::IconSize), fraction: 0.5, spot: Point::new(0.5, 0.5) });
    assert_eq!(app.s.behavior.icon_size.get(), 100);
    assert!(view_choice(&app).has_text("100 px") && app.saved());
    // A click on its line goes there too.
    app.send(Msg::Pointer(Pointer {
        kind: PointerKind::Click,
        target: Target::Range(RangeKey::IconSize),
        at: Point::new(300.0, 10.0),
        rect: Rect::new(100.0, 0.0, 200.0, 20.0),
        mods: Mods::default(),
    }));
    assert_eq!(app.s.behavior.icon_size.get(), 160);
    assert!(app.s.menu.is_some(), "a click on a control of the menu does not put it away");

    // In lines the same place holds how close they stand.
    app.pick("Таблица");
    let scene = view_choice(&app);
    assert!(scene.has_text("Плотность") && scene.has_text("Компактно") && !scene.has_text("Размер значков"));
    app.click(Target::Seg(SegKey::Density, 0));
    assert_eq!(app.s.behavior.density, Density::Compact);
    assert!(app.s.menu.is_some());

    // In the wall it is the pictures: further along the slider there are fewer columns.
    app.pick("Мозаика");
    assert!(view_choice(&app).has_text("Размер картинок"));
    app.send(Msg::Drag { target: Target::Range(RangeKey::PictureSize), fraction: 1.0, spot: Point::new(1.0, 0.5) });
    assert_eq!(app.s.behavior.mosaic_columns.get(), 2);
    app.send(Msg::Drag { target: Target::Range(RangeKey::PictureSize), fraction: 0.0, spot: Point::new(0.0, 0.5) });
    assert_eq!(app.s.behavior.mosaic_columns.get(), 8);
}

#[test]
fn hidden_entries_and_extensions_are_switched_from_the_choice_of_a_view() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::ViewButton);
    let scene = view_choice(&app);
    assert!(scene.has_text("Показывать скрытые элементы") && scene.has_text("Ctrl+H"));
    let effects = app.click(Target::Switch(SwitchKey::Hidden));
    assert!(app.s.behavior.show_hidden && app.s.menu.is_some());
    assert!(effects.contains(&Effect::ListDir("C:\\Работа".into())), "the folder is read again with them in it");
    app.click(Target::Switch(SwitchKey::Extensions));
    assert!(!app.s.behavior.extensions && app.s.menu.is_some());
    // The same switch of the settings window, with no such menu open, is a click like any other.
    app.send(Msg::Dismiss);
    app.click(Target::SortButton);
    app.click(Target::Switch(SwitchKey::Extensions));
    assert!(!app.s.behavior.extensions && app.s.menu.is_none(), "a click past another menu only puts it away");
}

#[test]
fn the_arrows_walk_the_views_side_by_side_and_enter_takes_one() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::ViewButton);
    app.key(Key::Right);
    app.key(Key::Right);
    app.key(Key::Enter);
    assert_eq!(app.s.behavior.view, ViewMode::List);
    app.key(Key::Left);
    app.key(Key::Enter);
    assert_eq!(app.s.behavior.view, ViewMode::Icons);
    assert!(app.s.menu.is_some());
}

// ── Where folders stand ─────────────────────────────────────────────────────────

#[test]
fn folders_stand_before_the_files_or_among_them_as_the_menu_of_orders_says() {
    let mut app = App::new();
    app.open_with(WORK, vec![file("б.txt"), dir("Я"), file("а.txt"), dir("Архив")]);
    let names = |app: &App| app.open().shown().iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&app), ["Архив", "Я", "а.txt", "б.txt"], "first, to begin with");
    app.click(Target::SortButton);
    let scene = view::menu::build(&app.s, &MonoMeasure).expect("the menu of orders").scene;
    assert!(scene.has_text("Сортировка") && scene.has_text("Папки"), "its parts are named");
    app.pick("Вместе с файлами");
    assert_eq!(names(&app), ["а.txt", "Архив", "б.txt", "Я"]);
    assert!(app.saved() && app.s.menu.is_some());
    app.pick("Перед файлами");
    app.pick("По убыванию");
    assert_eq!(names(&app), ["б.txt", "а.txt", "Я", "Архив"], "the whole order turned round, folders with it");
    app.pick("Всегда первыми");
    assert_eq!(names(&app), ["Я", "Архив", "б.txt", "а.txt"]);
    assert_eq!(app.s.config().behavior.sort_folders, FolderOrder::First);
    // A folder read afresh comes in the order chosen.
    app.pick("Вместе с файлами");
    app.list(vec![file("б.txt"), dir("Я"), file("а.txt")]);
    assert_eq!(names(&app), ["Я", "б.txt", "а.txt"]);
}

// ── Groups ──────────────────────────────────────────────────────────────────────

fn kinds() -> Vec<Entry> {
    let of = |name: &str, kind: &str| Entry { type_name: kind.into(), ..file(name) };
    vec![of("б.txt", "Текст"), of("а.zip", "Архив"), dir("Я"), of("а.txt", "Текст"), of("в.zip", "Архив")]
}

fn flyout_scene(app: &App) -> crate::scene::Scene {
    view::flyout::build(&app.s, &MonoMeasure).expect("a folder window").scene
}

#[test]
fn entries_are_gathered_into_groups_from_the_menu_of_orders_and_the_window_names_them() {
    let mut app = App::new();
    app.open_with(WORK, kinds());
    assert!(app.open().groups.is_empty() && view::flyout::layout(&app.s, &MonoMeasure).expect("open").sections.is_empty());
    app.click(Target::SortButton);
    let menu = view::menu::build(&app.s, &MonoMeasure).expect("the menu of orders");
    assert!(menu.scene.has_text("Группировка") && menu.scene.has_text("Как сортировка") && menu.scene.has_text("Папки отдельной группой"));
    assert!(menu.rect.w > 400.0, "two columns side by side: {}", menu.rect.w);

    app.pick_action(MenuAction::GroupBy(GroupBy::Type));
    let names = |app: &App| app.open().shown().iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&app), ["Я", "а.zip", "в.zip", "а.txt", "б.txt"]);
    let keys = |app: &App| app.open().groups.iter().map(|g| (g.key.clone(), g.count)).collect::<Vec<_>>();
    let kind = |name: &str| GroupKey::Kind(name.into());
    assert_eq!(keys(&app), [(GroupKey::Folders, 1), (kind("Архив"), 2), (kind("Текст"), 2)]);
    assert!(app.saved() && app.s.menu.is_some());
    assert_eq!(app.s.config().behavior.group, GroupBy::Type);
    let scene = flyout_scene(&app);
    assert!(scene.has_text("Папки") && scene.has_text("Архив") && scene.has_text("Текст"), "each group is named");
    // The name of a group stands over its entries.
    let l = view::flyout::layout(&app.s, &MonoMeasure).expect("open");
    assert_eq!(l.sections.len(), 3);
    assert!(l.name_of(&l.sections[1], 0.0).bottom() <= l.tile(1, 0.0).y && l.tile(1, 0.0).y < l.name_of(&l.sections[2], 0.0).y);

    // A folder read afresh comes in groups; with nothing gathered there are none.
    app.list(kinds());
    assert_eq!(keys(&app).len(), 3);
    app.pick_action(MenuAction::GroupBy(GroupBy::None));
    assert!(app.open().groups.is_empty() && !flyout_scene(&app).has_text("Архив"));
    assert_eq!(names(&app), ["Я", "а.txt", "а.zip", "б.txt", "в.zip"]);
}

#[test]
fn folders_can_be_a_group_of_their_own_and_groups_can_follow_the_order() {
    let mut app = App::new();
    app.open_with(WORK, kinds());
    app.click(Target::SortButton);
    app.pick_action(MenuAction::GroupFolders);
    let keys = |app: &App| app.open().groups.iter().map(|g| g.key.clone()).collect::<Vec<_>>();
    assert_eq!(keys(&app), [GroupKey::Folders, GroupKey::Files]);
    assert!(flyout_scene(&app).has_text("Файлы"));
    // Gathered by whatever they are ordered by: by name now, by kind once ordered by kind.
    app.pick_action(MenuAction::GroupBy(GroupBy::Sort));
    assert_eq!(keys(&app), [GroupKey::Folders, GroupKey::Letter('А'), GroupKey::Letter('Б'), GroupKey::Letter('В')]);
    app.pick_action(MenuAction::SortBy(SortBy::Type));
    assert_eq!(keys(&app), [GroupKey::Folders, GroupKey::Kind("Архив".into()), GroupKey::Kind("Текст".into())]);
    app.pick_action(MenuAction::GroupFolders);
    assert!(!app.s.behavior.group_folders);
}

#[test]
fn what_a_search_finds_is_gathered_too_and_the_columns_have_no_groups() {
    let mut app = App::new();
    app.s.behavior.group = GroupBy::Name;
    app.open_with(WORK, kinds());
    assert_eq!(app.open().groups.len(), 4);
    app.key_with(Key::Char('f'), CTRL);
    app.send(Msg::Edit(EditMsg::Changed("а".into())));
    app.send(Msg::Found {
        dir: "C:\\Работа".into(), query: "а".into(), entries: vec![file("Архив\\банан.txt"), file("арбуз.txt")]
    });
    let found: Vec<_> = app.open().shown_groups().iter().map(|g| (g.key.clone(), g.first, g.count)).collect();
    assert_eq!(found, [(GroupKey::Letter('А'), 0, 1), (GroupKey::Letter('Б'), 1, 1)]);
    app.send(Msg::Dismiss);
    assert_eq!(app.open().shown_groups().len(), 4, "the folder's own again once the search is put away");

    // Columns are plain runs of names: the order loses its groups there, and has them back afterwards.
    app.click(Target::ViewButton);
    app.pick("Колонки");
    assert!(app.open().groups.is_empty());
    assert_eq!(app.open().shown().iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Я", "а.txt", "а.zip", "б.txt", "в.zip"]);
    app.list(kinds());
    assert!(app.open().groups.is_empty());
    app.pick("Таблица");
    assert_eq!(app.open().groups.len(), 4);
}

#[test]
fn the_keyboard_walks_rows_from_one_group_into_the_next() {
    let mut app = App::new();
    app.s.behavior.group = GroupBy::Type;
    let of = |name: String, kind: &str| Entry { type_name: kind.into(), ..file(&name) };
    let many: Vec<Entry> =
        (0..8).map(|n| of(format!("a{n}.zip"), "Архив")).chain((0..3).map(|n| of(format!("t{n}.txt"), "Текст"))).collect();
    app.open_with(WORK, many);
    let l = view::flyout::layout(&app.s, &MonoMeasure).expect("open");
    assert!(l.columns >= 4, "{}", l.columns);
    let step = |from: usize, key: Key| l.step(from, 11, key);
    let last_row = (7 / l.columns) * l.columns;
    // Down from the last row of the archives is the first row of the texts, in the same column or the last there is.
    assert_eq!(step(last_row, Key::Down), 8);
    assert_eq!(step(8, Key::Up), last_row);
    assert_eq!(step(10, Key::Down), 10, "nothing below the last group");
    assert_eq!(step(0, Key::Up), 0);
    assert_eq!(step(0, Key::PageDown), 8, "a page down stops at the last row there is");
    // The first entries of a group are brought into view together with its name.
    assert_eq!(l.start_of(8), l.sections[1].top);
    assert!(l.start_of(8) < l.tile(8, 0.0).y - l.grid.y);
}

// ── The path and what is said about things ──────────────────────────────────────

fn rest_on(app: &mut App, target: Target) -> Rect {
    let by = Rect::new(90.0, 2.0, 44.0, 44.0);
    app.pointer(PointerKind::Enter, target);
    app.send(Msg::Timer(TimerId::Tip));
    by
}

#[test]
fn the_path_is_copied_from_the_button_after_it_from_the_keyboard_and_from_an_entrys_menu() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.click(Target::Item("Архив".into()));
    app.list(vec![file("старое.txt")]);
    assert!(flyout_scene(&app).has_hit(&Target::CopyPath), "the button stands after the path");
    let effects = app.click(Target::CopyPath);
    assert!(effects.contains(&Effect::CopyText("C:\\Работа\\Архив".into())), "{effects:?}");
    assert_eq!(app.toast_text(), "Путь скопирован");
    // Ctrl+Shift+C, as in File Explorer: the directory, or the entry the keyboard is on.
    let shifted = Mods { ctrl: true, shift: true, alt: false };
    assert!(app.key_with(Key::Char('c'), shifted).contains(&Effect::CopyText("C:\\Работа\\Архив".into())));
    app.key(Key::Down);
    assert!(app.key_with(Key::Char('c'), shifted).contains(&Effect::CopyText("C:\\Работа\\Архив\\старое.txt".into())));
    let effects = app.item_menu("старое.txt", "Копировать путь");
    assert!(effects.contains(&Effect::CopyText("C:\\Работа\\Архив\\старое.txt".into())));
    // Without toasts the path is copied all the same, and nothing is said.
    app.s.behavior.toasts = false;
    app.s.toast = None;
    assert!(app.click(Target::CopyPath).contains(&Effect::CopyText("C:\\Работа\\Архив".into())));
    assert!(app.s.toast.is_none());
}

#[test]
fn a_place_in_the_path_says_the_whole_way_to_it_and_the_button_after_it_what_it_does() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    for (level, name) in ["Архив", "2024", "Квартал", "Отчёты"].iter().enumerate() {
        app.click(Target::Item((*name).into()));
        let inside = if level < 3 { dir(["2024", "Квартал", "Отчёты"][level]) } else { file("итог.txt") };
        app.list(vec![inside]);
    }
    let by = rest_on(&mut app, Target::Crumb(4));
    let said = |text: &str| Some(Tip::Note { first: text.into(), second: String::new(), by });
    assert_eq!(app.s.tip, said("C:\\Работа\\Архив\\2024\\Квартал\\Отчёты"), "the place one is in says where that is");
    rest_on(&mut app, Target::Crumb(3));
    assert_eq!(app.s.tip, said("C:\\Работа\\Архив\\2024\\Квартал"));
    rest_on(&mut app, Target::CrumbDots);
    assert_eq!(app.s.tip, said("C:\\Работа\\Архив\\2024"), "the dots stand for the way down to here");
    rest_on(&mut app, Target::CopyPath);
    assert_eq!(app.s.tip, Some(Tip::Hint { text: "Копировать путь", by }));
    // The place one is in can be rested on, and leads nowhere.
    let scene = flyout_scene(&app);
    assert!(scene.has_hit(&Target::Crumb(4)));
    app.click(Target::Crumb(4));
    assert_eq!(app.open().rel.len(), 4);
}

#[test]
fn an_entry_says_its_whole_name_and_what_else_is_known_of_it() {
    let mut app = App::new();
    let report = Entry {
        size: 3_145_728,
        modified: 1_757_243_100,
        zone: 3 * 3600,
        type_name: "Документ".into(),
        ..file("Очень длинное имя отчёта.docx")
    };
    app.open_with(WORK, vec![dir("Архив"), report, file("без всего")]);
    let by = rest_on(&mut app, Target::Item("Очень длинное имя отчёта.docx".into()));
    let note = |first: &str, second: &str| Some(Tip::Note { first: first.into(), second: second.into(), by });
    assert_eq!(app.s.tip, note("Очень длинное имя отчёта.docx", "Документ · 3,0 МБ · 07.09.2025 14:05"));
    rest_on(&mut app, Target::Item("Архив".into()));
    assert_eq!(app.s.tip, note("Архив", ""), "a folder nothing more is known of says its name");
    rest_on(&mut app, Target::Item("без всего".into()));
    assert_eq!(app.s.tip, note("без всего", "0 Б"));
    // With the extensions put away, the tooltip still says the name whole.
    app.s.behavior.extensions = false;
    rest_on(&mut app, Target::Flyout);
    assert_eq!(app.s.tip, None, "nothing is said over the ground of the window");
    rest_on(&mut app, Target::Item("Очень длинное имя отчёта.docx".into()));
    assert!(matches!(&app.s.tip, Some(Tip::Note { first, .. }) if first == "Очень длинное имя отчёта.docx"));
    // Not while the entry is being renamed, and not when tooltips are switched off.
    app.item_menu("без всего", "Переименовать");
    rest_on(&mut app, Target::Item("без всего".into()));
    assert_eq!(app.s.tip, None);
    app.send(Msg::Dismiss);
    app.s.behavior.tooltips = false;
    rest_on(&mut app, Target::Item("Архив".into()));
    assert_eq!(app.s.tip, None);
}

#[test]
fn what_a_search_found_says_where_it_lies_in_its_tooltip() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.key_with(Key::Char('f'), CTRL);
    app.send(Msg::Edit(EditMsg::Changed("отч".into())));
    app.send(Msg::Found {
        dir: "C:\\Работа".into(), query: "отч".into(), entries: vec![file("Архив\\2023\\Отчёт.docx")]
    });
    let by = rest_on(&mut app, Target::Item("Архив\\2023\\Отчёт.docx".into()));
    assert_eq!(app.s.tip, Some(Tip::Note { first: "Отчёт.docx".into(), second: "Архив\\2023 · DOCX · 0 Б".into(), by }));
}

// ── The clipboard ───────────────────────────────────────────────────────────────

#[test]
fn entries_go_on_the_clipboard_to_be_copied_or_moved_where_they_are_pasted() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    assert_eq!(app.key_with(Key::Char('c'), CTRL), vec![], "nothing is picked and the keyboard is nowhere");
    app.key(Key::Down);
    let effects = app.key_with(Key::Char('c'), CTRL);
    assert!(effects.contains(&Effect::CopyFiles { paths: vec!["C:\\Работа\\Архив".into()], cut: false }), "{effects:?}");
    assert_eq!(app.toast_text(), format!("Скопировано: {}", Lang::Ru.objects(1)));
    assert!(app.s.cut.is_empty());

    // What is picked goes together. Cut, it waits paler until it is pasted somewhere.
    app.click_with(Target::Item("Бюджет.xlsx".into()), true, false);
    app.click_with(Target::Item("Отчёт.docx".into()), true, false);
    let both: Vec<PathBuf> = vec!["C:\\Работа\\Бюджет.xlsx".into(), "C:\\Работа\\Отчёт.docx".into()];
    let effects = app.key_with(Key::Char('x'), CTRL);
    assert!(effects.contains(&Effect::CopyFiles { paths: both.clone(), cut: true }), "{effects:?}");
    assert_eq!((app.s.cut.clone(), app.toast_text().to_owned()), (both, format!("Вырезано: {}", Lang::Ru.objects(2))));
    let pale = |app: &App, name: &str| {
        let target = Target::Item(name.into());
        flyout_scene(app).nodes.iter().filter(|n| n.key.target == target && matches!(n.paint, Paint::Text { .. })).all(|n| n.opacity < 1.0)
    };
    assert!(pale(&app, "Бюджет.xlsx") && pale(&app, "Отчёт.docx") && !pale(&app, "Архив"));

    // Pasted into another folder: the clipboard is asked, and the folder is read again when it is done.
    app.click(Target::Tab(GAMES));
    assert_eq!(app.key_with(Key::Char('v'), CTRL), vec![], "not into a folder that is still being read");
    app.list(Vec::new());
    assert_eq!(app.key_with(Key::Char('v'), CTRL), vec![Effect::Paste("C:\\Игры".into())]);
    app.send(Msg::Pasted(true));
    assert!(app.s.cut.is_empty() && app.s.refresh_due, "what was cut is cut no longer, and the disk is looked at");
    app.send(Msg::Pasted(false));
    assert_eq!(app.toast_text(), "В буфере обмена нет файлов");
}

#[test]
fn what_was_cut_is_forgotten_when_the_clipboard_holds_something_else() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.item_menu("Бюджет.xlsx", "Вырезать");
    assert_eq!(app.s.cut, vec![PathBuf::from("C:\\Работа\\Бюджет.xlsx")]);
    app.send(Msg::ClipboardChanged);
    assert!(app.s.cut.is_empty(), "another program copied something");
    app.item_menu("Бюджет.xlsx", "Вырезать");
    app.item_menu("Отчёт.docx", "Копировать");
    assert!(app.s.cut.is_empty(), "a copy takes the place of what was cut");
    app.item_menu("Бюджет.xlsx", "Вырезать");
    app.click(Target::CopyPath);
    assert!(app.s.cut.is_empty(), "so does a path");
}

#[test]
fn the_ground_of_a_folder_window_has_a_menu_of_its_own() {
    let mut app = App::new();
    app.click(Target::Tab(WORK));
    app.context(Target::Flyout);
    assert!(app.s.menu.is_none(), "not while the folder is still being read");
    app.list(work_files());
    app.context(Target::Flyout);
    assert_eq!(app.labels(), ["Вставить", "Новая папка", "Копировать путь", "Открыть в Проводнике"]);
    assert_eq!(app.pick("Вставить"), vec![Effect::Paste("C:\\Работа".into())]);
    app.context(Target::Flyout);
    assert_eq!(app.pick("Открыть в Проводнике"), vec![Effect::Open("C:\\Работа".into())]);
    app.context(Target::Flyout);
    assert!(app.pick("Копировать путь").contains(&Effect::CopyText("C:\\Работа".into())));
    // What a search found is not a place to paste into, and is copied but not cut.
    app.key_with(Key::Char('f'), CTRL);
    app.send(Msg::Edit(EditMsg::Changed("отч".into())));
    app.send(Msg::Found {
        dir: "C:\\Работа".into(), query: "отч".into(), entries: vec![file("Архив\\Отчёт 2023.docx")]
    });
    app.context(Target::Flyout);
    assert!(app.s.menu.is_none());
    assert_eq!(app.key_with(Key::Char('v'), CTRL), vec![]);
    app.context(Target::Item("Архив\\Отчёт 2023.docx".into()));
    assert!(app.labels().contains(&"Копировать".to_owned()) && !app.labels().contains(&"Вырезать".to_owned()));
    app.send(Msg::Dismiss);
    app.key(Key::Down);
    assert_eq!(app.key_with(Key::Char('x'), CTRL), vec![]);
    let copied = app.key_with(Key::Char('c'), CTRL);
    assert!(copied.contains(&Effect::CopyFiles { paths: vec!["C:\\Работа\\Архив\\Отчёт 2023.docx".into()], cut: false }));
}

// ── The keys that call the panel ────────────────────────────────────────────────

#[test]
fn the_keys_that_call_the_panel_are_chosen_in_the_settings_and_asked_of_windows() {
    let mut app = App::new();
    assert!(!app.send(Msg::Started).iter().any(|effect| matches!(effect, Effect::SetHotkey(_))), "none to begin with: nothing is asked");
    app.click(Target::Gear);
    app.click(Target::SettingsTab(SettingsTab::General));
    app.click(Target::Button(ButtonKey::Hotkey));
    assert_eq!(app.labels(), ["Выключено", "Ctrl + Alt + Space", "Ctrl + Shift + Space", "Alt + `", "Win + Alt + Space"]);
    let effects = app.pick("Ctrl + Alt + Space");
    assert!(effects.contains(&Effect::SetHotkey(Hotkey::CtrlAltSpace)) && app.saved());
    assert_eq!(app.s.config().behavior.hotkey, Hotkey::CtrlAltSpace);
    // Another program has them: the settings say none again, and the user is told.
    let effects = app.send(Msg::HotkeyRefused);
    assert_eq!(app.s.behavior.hotkey, Hotkey::Off);
    assert!(effects.contains(&Effect::SetHotkey(Hotkey::Off)) && app.toast_text() == "Это сочетание занято другой программой");
    // Settings that name keys ask for them when the program starts.
    let mut app = App::new();
    app.s.behavior.hotkey = Hotkey::AltBackquote;
    assert!(app.send(Msg::Started).contains(&Effect::SetHotkey(Hotkey::AltBackquote)));
    assert!(!app.click(Target::Gear).iter().any(|effect| matches!(effect, Effect::SetHotkey(_))), "and not again while they stay the same");
}

#[test]
fn the_keys_bring_back_the_folder_that_was_open_last_with_its_search_ready() {
    let mut app = App::new();
    let effects = app.send(Msg::Hotkey);
    assert_eq!(app.open().tab, GAMES, "the first of the panel, when none was open before");
    assert!(app.open().search.as_ref().is_some_and(|search| search.typing));
    assert!(effects.contains(&Effect::ListDir("C:\\Игры".into())) && effects.contains(&Effect::PrepareSearch("C:\\Игры".into())));
    assert!(app.s.panel_shown(), "the panel is out for as long as the folder is open");
    app.send(Msg::Hotkey);
    assert!(app.s.open.is_none(), "pressed again, they put it away");

    app.open_with(WORK, work_files());
    app.send(Msg::Deactivated);
    assert!(app.s.open.is_none());
    app.send(Msg::Hotkey);
    assert_eq!(app.open().tab, WORK, "the one that was open last");
    // A folder taken off the panel in the meantime is not the one that comes back.
    app.send(Msg::Hotkey);
    app.context(Target::Tab(WORK));
    app.pick("Убрать с панели");
    app.send(Msg::Hotkey);
    assert_eq!(app.open().tab, GAMES);
    // The settings window gives way to it.
    app.send(Msg::Hotkey);
    app.click(Target::Gear);
    app.send(Msg::Hotkey);
    assert!(app.s.settings.is_none() && app.s.open.is_some());
}

// ── A look at a file ────────────────────────────────────────────────────────────

fn looked_at(app: &App) -> Option<(String, Shows)> {
    app.s.preview.as_ref().map(|preview| (preview.name.clone(), preview.shows.clone()))
}

#[test]
fn the_space_bar_looks_at_the_entry_the_keyboard_is_on_and_the_look_follows_the_arrows() {
    let mut app = App::new();
    app.s.behavior.view = ViewMode::Details;
    app.open_with(WORK, vec![dir("Архив"), file("заметки.txt"), file("кот.png"), file("setup.exe")]);
    assert_eq!(app.key(Key::Char(' ')), vec![], "the keyboard is on nothing yet");
    assert_eq!(looked_at(&app), None);
    app.key(Key::Down);
    app.key(Key::Char(' '));
    assert_eq!(looked_at(&app), Some(("Архив".into(), Shows::Card)));

    // The arrows go on to the next entry, and the look goes with them.
    app.key(Key::Down);
    assert_eq!(looked_at(&app), Some(("setup.exe".into(), Shows::Card)));
    let effects = app.key(Key::Down);
    assert_eq!(looked_at(&app), Some(("заметки.txt".into(), Shows::Text(None))));
    assert!(effects.contains(&Effect::ReadText("C:\\Работа\\заметки.txt".into())), "the beginning of a text is read");
    app.send(Msg::TextRead { path: "C:\\Работа\\другой.txt".into(), lines: Some(vec!["чужое".into()]) });
    assert_eq!(looked_at(&app), Some(("заметки.txt".into(), Shows::Text(None))), "an answer about another file is not this one's");
    app.send(Msg::TextRead { path: "C:\\Работа\\заметки.txt".into(), lines: Some(vec!["первая".into()]) });
    assert_eq!(looked_at(&app), Some(("заметки.txt".into(), Shows::Text(Some(vec!["первая".into()])))));

    let effects = app.key(Key::Down);
    assert_eq!(looked_at(&app), Some(("кот.png".into(), Shows::Picture)));
    let asked =
        effects.iter().any(|effect| matches!(effect, Effect::ReadSizes { wanted, .. } if wanted.len() == 1 && wanted[0].0 == "кот.png"));
    assert!(asked, "the picture is fitted by its proportions, which are read: {effects:?}");

    // Space again puts it away; so does Escape, before anything else; so does a click on it.
    app.key(Key::Char(' '));
    assert_eq!(looked_at(&app), None);
    app.key(Key::Char(' '));
    app.key(Key::Escape);
    assert!(app.s.preview.is_none() && app.s.open.is_some(), "Escape puts away the look, and only the look");
    app.key(Key::Char(' '));
    app.click(Target::Preview);
    assert!(app.s.preview.is_none() && app.s.open.is_some());
}

#[test]
fn a_look_is_taken_from_an_entrys_menu_too_and_goes_away_with_its_folder() {
    let mut app = App::new();
    app.open_with(WORK, vec![dir("Архив"), file("данные.txt")]);
    app.item_menu("данные.txt", "Быстрый просмотр");
    assert_eq!(looked_at(&app), Some(("данные.txt".into(), Shows::Text(None))));
    assert_eq!(app.cursor_name().as_deref(), Some("данные.txt"), "the keyboard is on what is looked at");
    // What was called text and is not shows as any other file does.
    app.send(Msg::TextRead { path: "C:\\Работа\\данные.txt".into(), lines: None });
    assert_eq!(looked_at(&app), Some(("данные.txt".into(), Shows::Card)));
    // Going into a folder, or closing the window, takes the look away.
    app.click(Target::Item("Архив".into()));
    assert_eq!(looked_at(&app), None);
    app.list(vec![file("старое.txt")]);
    app.key(Key::Down);
    app.key(Key::Char(' '));
    assert!(app.s.preview.is_some());
    app.send(Msg::Deactivated);
    assert!(app.s.preview.is_none() && app.s.open.is_none());
}

// ── A search kept on the panel ──────────────────────────────────────────────────

#[test]
fn a_search_is_kept_on_the_panel_as_a_folder_that_opens_already_searched() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    assert!(!flyout_scene(&app).has_hit(&Target::SearchPin), "there is nothing to keep before something is looked for");
    app.key_with(Key::Char('f'), CTRL);
    app.send(Msg::Edit(EditMsg::Changed(" отчёт ".into())));
    assert!(flyout_scene(&app).has_hit(&Target::SearchPin));
    let before = app.s.folders.len();
    app.click(Target::SearchPin);
    assert_eq!(app.s.folders.len(), before + 1);
    let kept = app.s.folders.last().expect("the search").clone();
    assert_eq!((kept.title.as_str(), kept.query.as_deref(), kept.icon, kept.pinned), ("отчёт", Some("отчёт"), Icon::Search, true));
    assert_eq!(kept.path, PathBuf::from("C:\\Работа"));
    assert!(app.saved() && app.toast_text() == "Поиск «отчёт» закреплён на панели");
    assert_eq!(app.s.config().folders.last().and_then(|f| f.query.clone()).as_deref(), Some("отчёт"));
    // Kept twice, it is on the panel once.
    app.click(Target::SearchPin);
    assert_eq!(app.s.folders.len(), before + 1);

    // Opened from the panel, the folder is searched at once, and says so in its field.
    let effects = app.click(Target::Tab(kept.id));
    assert!(effects.contains(&Effect::Search { dir: "C:\\Работа".into(), query: "отчёт".into() }), "{effects:?}");
    assert!(effects.contains(&Effect::ListDir("C:\\Работа".into())), "the directory under the search is read too");
    assert_eq!(app.open().search.as_ref().map(|search| (search.query.as_str(), search.typing)), Some(("отчёт", false)));
    app.send(Msg::Found {
        dir: "C:\\Работа".into(), query: "отчёт".into(), entries: vec![file("Архив\\Отчёт 2023.docx")]
    });
    assert_eq!(app.open().shown().len(), 1);
    let scene = flyout_scene(&app);
    assert!(scene.has_text("отчёт") && !scene.has_hit(&Target::SearchPin), "it is the search the panel keeps: nothing more to keep");
    // With the search put away it is the directory itself.
    app.list(work_files());
    app.click(Target::SearchClear);
    assert_eq!(app.open().shown().len(), 3);
}

#[test]
fn a_kept_search_is_not_its_directory_and_cannot_delete_it() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.key_with(Key::Char('f'), CTRL);
    app.send(Msg::Edit(EditMsg::Changed("смета".into())));
    app.click(Target::SearchPin);
    let kept = app.s.folders.last().expect("the search").id;
    // The directory is added to the panel as itself: the search of it does not stand for it.
    app.send(Msg::Dismiss);
    app.send(Msg::Dismiss);
    app.click(Target::Tab(WORK));
    app.context(Target::Tab(WORK));
    app.pick("Убрать с панели");
    app.send(Msg::FolderPicked(Some("C:\\Работа".into())));
    assert!(app.s.folder(WORK).is_some_and(|f| f.pinned), "the folder itself came back, not another search");
    assert_eq!(app.s.folders.iter().filter(|f| f.path == Path::new("C:\\Работа")).count(), 2);
    // From the list in settings it is taken off the list, and never deletes a directory.
    app.s.menu = Some(Menu { kind: MenuKind::Folder(kept), anchor: Anchor::At(Point::new(10.0, 10.0)), scroll: 0.0, cursor: None });
    let delete = menu_items(&app.s).into_iter().find(|item| item.action == MenuAction::DeleteTab(kept)).expect("the item");
    assert!(!delete.enabled);
    app.pick_action(MenuAction::ForgetTab(kept));
    assert!(app.s.folder(kept).is_none() && app.s.folder(WORK).is_some());
    assert!(!app.effects.iter().any(|effect| matches!(effect, Effect::Fs(FsRequest::Recycle { .. }))));
}

// ── How a search looks while it is typed ────────────────────────────────────────

#[test]
fn what_was_found_stays_on_show_paler_until_the_new_words_are_answered() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.key_with(Key::Char('f'), CTRL);
    app.send(Msg::Edit(EditMsg::Changed("от".into())));
    // Nothing was found yet: stand-ins hold the room of what was on show, and no words are needed.
    let waiting = flyout_scene(&app);
    assert!(waiting.nodes.iter().any(|node| node.pulse) && !waiting.has_text("Ищем…"), "a skeleton, not a line of words");
    app.send(Msg::Found {
        dir: "C:\\Работа".into(), query: "от".into(), entries: vec![file("Отчёт.docx"), file("Архив\\отпуск.txt")]
    });
    let pale = |app: &App, name: &str| {
        let target = Target::Item(name.into());
        flyout_scene(app).nodes.iter().filter(|n| n.key.target == target && matches!(n.paint, Paint::Text { .. })).all(|n| n.opacity < 1.0)
    };
    assert!(!pale(&app, "Отчёт.docx") && !flyout_scene(&app).nodes.iter().any(|node| node.pulse));

    // Another letter: what was found for the words before is still there, paler, and the line under it says why.
    app.send(Msg::Edit(EditMsg::Changed("отч".into())));
    assert_eq!(app.open().shown().len(), 2, "nothing blinks away while one types");
    assert!(app.open().awaits_an_answer() && pale(&app, "Отчёт.docx") && flyout_scene(&app).has_text("Ищем…"));
    app.send(Msg::Found { dir: "C:\\Работа".into(), query: "отч".into(), entries: vec![file("Отчёт.docx")] });
    assert_eq!(app.open().shown().len(), 1);
    assert!(!app.open().awaits_an_answer() && !pale(&app, "Отчёт.docx"));
    // With no words left it is the folder again, and nothing of the search is kept to flash up later.
    app.send(Msg::Edit(EditMsg::Changed(String::new())));
    assert_eq!(app.open().shown().len(), 3);
    app.send(Msg::Edit(EditMsg::Changed("б".into())));
    assert_eq!(app.open().shown().len(), 0, "what was found for other words long ago is not shown for these");
}

#[test]
fn the_search_is_typed_into_one_field_that_holds_everything_of_the_search() {
    let mut app = App::new();
    app.open_with(WORK, work_files());
    app.key_with(Key::Char('f'), CTRL);
    let scene = flyout_scene(&app);
    let slot = scene.edit.clone().expect("the field the words are typed in");
    assert!(slot.bare && slot.hint == "Поиск в «Работа»", "it stands inside the field drawn for it, and says what it is for");
    let field =
        scene.nodes.iter().find(|n| n.key.target == Target::SearchButton && matches!(n.paint, Paint::Fill { .. })).expect("the field").rect;
    let inside = |rect: Rect| rect.x >= field.x && rect.right() <= field.right() && rect.y >= field.y && rect.bottom() <= field.bottom();
    assert!(inside(slot.rect) && inside(scene.hit_rect(&Target::SearchClear)), "the words and the cross are in it");
    assert!(!scene.has_hit(&Target::SearchPin), "nothing to keep yet");
    let accent = app.s.palette().accent_fill;
    let lit = |scene: &crate::scene::Scene| {
        scene
            .nodes
            .iter()
            .any(|n| n.key.target == Target::SearchButton && matches!(n.paint, Paint::Stroke { color, .. } if color == accent))
    };
    assert!(lit(&scene), "lit round its edge while it has the keyboard");

    app.send(Msg::Edit(EditMsg::Changed("отч".into())));
    let scene = flyout_scene(&app);
    assert!(
        inside(scene.hit_rect(&Target::SearchPin))
            && scene.hit_rect(&Target::SearchPin).right() <= scene.hit_rect(&Target::SearchClear).x + 0.5
    );
    // The keyboard gone, the words stay in the field, which is no longer lit; a click on them goes back to typing.
    app.send(Msg::Edit(EditMsg::Blur));
    let scene = flyout_scene(&app);
    assert!(scene.edit.is_none() && scene.has_text("отч") && !lit(&scene) && scene.has_hit(&Target::SearchButton));
    app.click(Target::SearchButton);
    assert!(flyout_scene(&app).edit.is_some());
}
