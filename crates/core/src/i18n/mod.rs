//! Interface languages. Every string the user reads comes from a [`Strings`] table, and
//! every language supplies the whole table: a missing translation does not compile.

mod de;
mod en;
mod ja;
mod kk;
mod ko;
mod ru;
mod uk;
mod zh;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Ru,
    Kk,
    Uk,
    Ja,
    Zh,
    Ko,
    De,
}

/// The language setting: follow Windows, or one fixed language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    En,
    Ru,
    Kk,
    Uk,
    Ja,
    Zh,
    Ko,
    De,
}

impl Language {
    pub const ALL: [Language; 9] =
        [Language::System, Language::En, Language::Ru, Language::Kk, Language::Uk, Language::Ja, Language::Zh, Language::Ko, Language::De];

    /// The language actually used, given what Windows speaks.
    pub fn resolve(self, system: Lang) -> Lang {
        match self {
            Language::System => system,
            Language::En => Lang::En,
            Language::Ru => Lang::Ru,
            Language::Kk => Lang::Kk,
            Language::Uk => Lang::Uk,
            Language::Ja => Lang::Ja,
            Language::Zh => Lang::Zh,
            Language::Ko => Lang::Ko,
            Language::De => Lang::De,
        }
    }

    /// The name shown in the language list: each language in its own words.
    pub fn label(self, strings: &Strings) -> &'static str {
        match self {
            Language::System => strings.language_system,
            Language::En => "English",
            Language::Ru => "Русский",
            Language::Kk => "Қазақша",
            Language::Uk => "Українська",
            Language::Ja => "日本語",
            Language::Zh => "简体中文",
            Language::Ko => "한국어",
            Language::De => "Deutsch",
        }
    }
}

/// The names given to the folders a first run starts with.
const STARTER_NAMES: [fn(&Strings) -> &'static str; 5] = [|t| t.music, |t| t.downloads, |t| t.documents, |t| t.pictures, |t| t.videos];

/// If `title` is the name one of the starter folders was given in any language, the
/// name it has in the language of `to`. A folder still called "Music" is called
/// «Музыка» once the interface is Russian; one the user named themselves is left alone.
pub fn starter_name(title: &str, to: &Strings) -> Option<&'static str> {
    let named = |name: &fn(&Strings) -> &'static str| Lang::ALL.iter().any(|lang| name(lang.strings()) == title);
    STARTER_NAMES.iter().find(|name| named(name)).map(|name| name(to))
}

impl Lang {
    pub const ALL: [Lang; 8] = [Lang::En, Lang::Ru, Lang::Kk, Lang::Uk, Lang::Ja, Lang::Zh, Lang::Ko, Lang::De];

    pub fn strings(self) -> &'static Strings {
        match self {
            Lang::En => &en::EN,
            Lang::Ru => &ru::RU,
            Lang::Kk => &kk::KK,
            Lang::Uk => &uk::UK,
            Lang::Ja => &ja::JA,
            Lang::Zh => &zh::ZH,
            Lang::Ko => &ko::KO,
            Lang::De => &de::DE,
        }
    }

    /// The language for a Windows locale name such as `ru-RU`; English when unknown.
    pub fn from_locale(name: &str) -> Lang {
        let primary = name.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
        match primary.as_str() {
            "ru" => Lang::Ru,
            "kk" => Lang::Kk,
            "uk" => Lang::Uk,
            "ja" => Lang::Ja,
            "zh" => Lang::Zh,
            "ko" => Lang::Ko,
            "de" => Lang::De,
            _ => Lang::En,
        }
    }

    /// The locale text is shaped with: it picks the right glyph variants for CJK.
    pub const fn locale(self) -> &'static str {
        match self {
            Lang::En => "en-US",
            Lang::Ru => "ru-RU",
            Lang::Kk => "kk-KZ",
            Lang::Uk => "uk-UA",
            Lang::Ja => "ja-JP",
            Lang::Zh => "zh-CN",
            Lang::Ko => "ko-KR",
            Lang::De => "de-DE",
        }
    }

    /// A size on disk, in the largest unit that keeps it a short number: `322 KB`, `3,0 МБ`.
    pub fn size(self, bytes: u64) -> String {
        let cyrillic = matches!(self, Lang::Ru | Lang::Uk | Lang::Kk);
        let units = if cyrillic { ["Б", "КБ", "МБ", "ГБ", "ТБ"] } else { ["B", "KB", "MB", "GB", "TB"] };
        let mut value = bytes as f64;
        let mut unit = 0;
        while value >= 1024.0 && unit + 1 < units.len() {
            value /= 1024.0;
            unit += 1;
        }
        // Whole bytes; one figure after the point while the number is a single figure.
        let number = if unit == 0 || value >= 9.95 { format!("{value:.0}") } else { format!("{value:.1}") };
        let number = if cyrillic || self == Lang::De { number.replace('.', ",") } else { number };
        format!("{number} {}", units[unit])
    }

    /// A month of a year, the way the language writes the two in figures.
    pub fn month(self, year: i64, month: i64) -> String {
        match self {
            Lang::Ru | Lang::Uk | Lang::Kk | Lang::De => format!("{month:02}.{year}"),
            Lang::Ja | Lang::Zh | Lang::Ko => format!("{year}/{month:02}"),
            Lang::En => format!("{year}-{month:02}"),
        }
    }

    /// A day and a time of day, the way the language writes them. `seconds` are counted
    /// from 1970 on the clock of the place: local time, not universal.
    pub fn date(self, seconds: i64) -> String {
        let of_day = seconds.rem_euclid(86_400);
        let (year, month, day) = day_of(seconds);
        let (hour, minute) = (of_day / 3_600, of_day % 3_600 / 60);
        match self {
            Lang::Ru | Lang::Uk | Lang::Kk | Lang::De => format!("{day:02}.{month:02}.{year} {hour:02}:{minute:02}"),
            Lang::Ja | Lang::Zh | Lang::Ko => format!("{year}/{month:02}/{day:02} {hour:02}:{minute:02}"),
            Lang::En => format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}"),
        }
    }

    /// `3 objects`, `3 объекта`, `3 個の項目`: the count with its noun in the right form.
    pub fn objects(self, n: usize) -> String {
        let t = self.strings();
        let noun = match self {
            Lang::En | Lang::De => {
                if n == 1 {
                    t.object_one
                } else {
                    t.object_many
                }
            }
            Lang::Ru | Lang::Uk => match (n % 100, n % 10) {
                (11..=14, _) => t.object_many,
                (_, 1) => t.object_one,
                (_, 2..=4) => t.object_few,
                _ => t.object_many,
            },
            // No grammatical number.
            Lang::Kk | Lang::Ja | Lang::Zh | Lang::Ko => t.object_many,
        };
        fill(noun, &[&n.to_string()])
    }
}

/// The year, the month and the day of the month that `seconds` counted from 1970 fall on.
pub fn day_of(seconds: i64) -> (i64, i64, i64) {
    let days = seconds.div_euclid(86_400);
    // Days to a date of the calendar in use, by eras of four hundred years.
    let z = days + 719_468;
    let (era, day_of_era) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let turned = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * turned + 2) / 5 + 1;
    let month = if turned < 10 { turned + 3 } else { turned - 9 };
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// Puts `args` into the `{}` places of `template`, in order. Places without an argument
/// stay empty; arguments without a place are dropped.
pub fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len() + args.iter().map(|a| a.len()).sum::<usize>());
    let mut args = args.iter();
    let mut rest = template;
    while let Some(at) = rest.find("{}") {
        out.push_str(&rest[..at]);
        out.push_str(args.next().copied().unwrap_or_default());
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

/// Everything the interface says. Templates use `{}` for the parts filled in at run time.
#[derive(Debug, PartialEq, Eq)]
pub struct Strings {
    // Counting. Each holds `{}` for the number.
    pub object_one: &'static str,
    pub object_few: &'static str,
    pub object_many: &'static str,

    // Shared buttons
    pub cancel: &'static str,
    pub undo: &'static str,

    // Settings window
    pub settings_title: &'static str,
    pub tab_look: &'static str,
    pub tab_behavior: &'static str,
    pub tab_window: &'static str,
    pub tab_folders: &'static str,
    pub tab_about: &'static str,

    // Headings inside the tabs
    pub section_colors: &'static str,
    pub section_panel: &'static str,
    pub section_windows: &'static str,
    pub section_navigation: &'static str,
    pub section_auto_hide: &'static str,
    pub section_files: &'static str,
    pub back: &'static str,
    pub close: &'static str,
    pub section_buttons: &'static str,
    pub search_button: &'static str,
    pub sort_button: &'static str,
    pub new_folder_button: &'static str,
    pub section_general: &'static str,

    // Look
    pub theme: &'static str,
    pub theme_system: &'static str,
    pub theme_dark: &'static str,
    pub material: &'static str,
    pub material_glass: &'static str,
    pub material_frosted: &'static str,
    pub material_light: &'static str,
    pub material_solid: &'static str,
    pub material_custom: &'static str,
    pub position: &'static str,
    pub position_top: &'static str,
    pub position_left: &'static str,
    pub position_right: &'static str,
    pub mind_monitors: &'static str,
    pub mind_monitors_hint: &'static str,
    pub edge_shared: &'static str,
    pub shape: &'static str,
    pub shape_bar: &'static str,
    pub shape_island: &'static str,
    pub gap: &'static str,
    pub tint: &'static str,
    pub accent: &'static str,
    pub set_by_windows: &'static str,
    pub icon_color: &'static str,
    pub icon_color_auto: &'static str,
    pub icon_color_custom: &'static str,
    pub icon_color_hint: &'static str,
    pub font: &'static str,
    pub font_default: &'static str,
    pub font_fetch: &'static str,
    pub font_fetch_note: &'static str,
    pub fonts_fetched: &'static str,
    pub font_none: &'static str,
    pub font_none_hint: &'static str,
    pub font_reset: &'static str,
    pub font_size: &'static str,
    pub font_fetch_add: &'static str,
    pub font_fetch_hint: &'static str,
    pub toast_font: &'static str,
    pub err_not_a_font: &'static str,
    pub err_font: &'static str,
    pub bar_opacity: &'static str,
    pub win_opacity: &'static str,
    pub blur: &'static str,
    pub radius: &'static str,
    pub language: &'static str,
    pub language_system: &'static str,
    pub reset: &'static str,
    pub reset_button: &'static str,

    // Behaviour
    pub folder_size: &'static str,
    pub size_compact: &'static str,
    pub size_stretch: &'static str,
    pub show_names: &'static str,
    pub counts: &'static str,
    pub counts_hint: &'static str,
    pub tooltips: &'static str,
    pub tooltips_hint: &'static str,
    pub shorten: &'static str,
    pub name_limit: &'static str,
    pub wheel: &'static str,
    pub arrows: &'static str,
    pub list: &'static str,
    pub align: &'static str,
    pub align_left: &'static str,
    pub align_center: &'static str,
    pub align_right: &'static str,
    pub bar_height: &'static str,
    pub auto_hide: &'static str,
    pub auto_hide_hint: &'static str,
    pub desktop_only: &'static str,
    pub desktop_only_hint: &'static str,
    pub reveal_delay: &'static str,
    pub reveal_delay_hint: &'static str,
    pub taskbar_auto_hide: &'static str,
    pub windows_setting: &'static str,
    pub hover_open: &'static str,
    pub motion: &'static str,
    pub gear: &'static str,
    pub gear_hint: &'static str,
    pub confirm_delete: &'static str,
    pub drag_reorder: &'static str,
    pub autostart: &'static str,
    pub toasts: &'static str,
    pub toasts_hint: &'static str,
    /// The keys that call the panel from any program.
    pub hotkey: &'static str,
    pub hotkey_hint: &'static str,
    pub hotkey_off: &'static str,
    pub err_hotkey: &'static str,
    pub export: &'static str,
    pub import: &'static str,
    pub quit: &'static str,
    pub quit_button: &'static str,

    // Folders
    pub not_on_panel: &'static str,
    pub folder_missing: &'static str,
    pub pick_folder: &'static str,
    pub pick_folder_hint: &'static str,
    pub new_folder: &'static str,
    pub new_folder_hint: &'static str,

    // About and updates
    pub version: &'static str,
    pub license: &'static str,
    pub license_text: &'static str,
    pub updates: &'static str,
    pub update_never: &'static str,
    pub update_checking: &'static str,
    pub update_current: &'static str,
    pub update_available: &'static str,
    pub update_downloading: &'static str,
    pub update_failed: &'static str,
    pub check_daily: &'static str,
    pub check_daily_hint: &'static str,
    pub auto_update: &'static str,
    pub auto_update_hint: &'static str,
    pub website: &'static str,

    // Menus
    pub open: &'static str,
    pub rename: &'static str,
    pub shift_left: &'static str,
    pub shift_right: &'static str,
    pub shift_up: &'static str,
    pub shift_down: &'static str,
    pub unpin: &'static str,
    pub add_folder: &'static str,
    pub panel_settings: &'static str,
    pub stretch_item: &'static str,
    pub auto_hide_item: &'static str,
    pub manage_folders: &'static str,
    pub all_folders: &'static str,
    pub add_to_panel: &'static str,
    pub all_on_panel: &'static str,
    pub choose_folder: &'static str,
    pub move_item: &'static str,
    pub delete: &'static str,
    pub icon_item: &'static str,
    pub choose_icon: &'static str,
    pub show_in_explorer: &'static str,
    pub copy_path: &'static str,
    /// A look at a file without opening it.
    pub preview: &'static str,
    pub copy: &'static str,
    pub cut: &'static str,
    pub paste: &'static str,
    pub properties: &'static str,
    pub drop_to_add: &'static str,
    pub open_in_explorer: &'static str,

    // Folder window
    pub folder_empty: &'static str,
    pub thumbnails: &'static str,
    pub thumbnails_hint: &'static str,
    pub show_hidden: &'static str,
    pub show_hidden_hint: &'static str,
    pub show_extensions: &'static str,
    pub search: &'static str,
    pub searching: &'static str,
    /// What the search field says while it is empty: which folder is searched.
    pub search_in: &'static str,
    /// Keeps a search on the panel as a folder that opens already searched.
    pub pin_search: &'static str,
    pub found_none: &'static str,
    pub view: &'static str,
    pub view_icons: &'static str,
    pub view_details: &'static str,
    pub view_list: &'static str,
    pub view_mosaic: &'static str,
    pub view_columns: &'static str,
    pub density: &'static str,
    pub density_compact: &'static str,
    pub density_standard: &'static str,
    pub density_comfortable: &'static str,
    pub icon_size: &'static str,
    pub picture_size: &'static str,
    pub view_button: &'static str,
    pub sort_by: &'static str,
    pub sort_name: &'static str,
    pub sort_modified: &'static str,
    pub sort_created: &'static str,
    pub sort_size: &'static str,
    pub sort_kind: &'static str,
    pub sort_ext: &'static str,
    pub sort_attributes: &'static str,
    pub sort_dimensions: &'static str,
    pub sort_asc: &'static str,
    pub sort_desc: &'static str,
    /// Where folders stand among the files of a folder window.
    pub folders_before: &'static str,
    pub folders_first: &'static str,
    pub folders_mixed: &'static str,
    /// What the entries of a folder window are gathered into groups by.
    pub group_by: &'static str,
    pub group_none: &'static str,
    pub group_same: &'static str,
    pub group_folders: &'static str,
    /// Followed by the list of forbidden characters.
    pub bad_name: &'static str,
    pub move_question: &'static str,
    pub move_here: &'static str,
    pub move_already: &'static str,
    pub move_into_itself: &'static str,
    pub delete_question: &'static str,
    pub delete_file_text: &'static str,
    pub delete_folder_text: &'static str,
    pub dont_ask: &'static str,
    pub to_trash: &'static str,

    // Panel
    pub no_folders: &'static str,
    pub add_folder_short: &'static str,

    // Toasts
    pub toast_unpinned: &'static str,
    pub toast_trashed: &'static str,
    pub toast_moved: &'static str,
    pub toast_trashed_many: &'static str,
    pub toast_moved_many: &'static str,
    pub selected_count: &'static str,
    pub delete_many_question: &'static str,
    pub delete_many_text: &'static str,
    pub move_many_question: &'static str,
    pub toast_reset: &'static str,
    pub toast_too_many: &'static str,
    pub toast_imported: &'static str,
    pub toast_exported: &'static str,
    pub toast_search_pinned: &'static str,
    pub toast_path_copied: &'static str,
    pub toast_copied: &'static str,
    pub toast_cut: &'static str,
    pub toast_nothing_to_paste: &'static str,
    pub toast_import_failed: &'static str,

    // Questions before something that cannot be taken back lightly
    pub confirm_reset_title: &'static str,
    pub confirm_reset_text: &'static str,
    pub confirm_quit_title: &'static str,
    pub confirm_quit_text: &'static str,

    // Names given to things on disk and on the panel
    pub documents: &'static str,
    pub downloads: &'static str,
    pub pictures: &'static str,
    pub music: &'static str,
    pub forget_folder: &'static str,
    pub delete_folder: &'static str,
    pub toast_forgotten: &'static str,
    pub toast_gone: &'static str,
    pub confirm_delete_dir_title: &'static str,
    pub confirm_delete_dir_text: &'static str,
    pub videos: &'static str,
    pub new_folder_name: &'static str,

    // What went wrong
    pub err_not_found: &'static str,
    pub err_denied: &'static str,
    pub err_exists: &'static str,
    pub err_refused: &'static str,
    pub own_picture: &'static str,
    pub icon_reset: &'static str,
    pub picture_delete: &'static str,
    pub confirm_delete_picture_title: &'static str,
    pub confirm_delete_picture_text: &'static str,
    pub pictures_kind: &'static str,
    pub err_picture: &'static str,
    pub err_system_folder: &'static str,
    pub err_not_recycled: &'static str,
    pub err_failed: &'static str,
    pub err_open: &'static str,
    pub err_autostart: &'static str,
    pub err_no_write_access: &'static str,
    pub err_signature: &'static str,
    pub err_network: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_dates_are_written_the_way_the_language_writes_them() {
        assert_eq!((Lang::En.size(0), Lang::En.size(1023), Lang::En.size(1024)), ("0 B".into(), "1023 B".into(), "1.0 KB".into()));
        assert_eq!(
            (Lang::En.size(329_728), Lang::Ru.size(3_145_728), Lang::De.size(1_610_612_736)),
            ("322 KB".into(), "3,0 МБ".into(), "1,5 GB".into())
        );
        // 7 September 2025, 14:05 on the clock of the place.
        let moment = 1_757_253_900;
        assert_eq!(Lang::Ru.date(moment), "07.09.2025 14:05");
        assert_eq!(Lang::En.date(moment), "2025-09-07 14:05");
        assert_eq!(Lang::Ja.date(moment), "2025/09/07 14:05");
        assert_eq!(Lang::En.date(0), "1970-01-01 00:00");
        assert_eq!(Lang::En.date(951_782_400), "2000-02-29 00:00", "a leap day");
        assert_eq!(Lang::En.date(-1), "1969-12-31 23:59");
    }

    /// The templates of a table, for checks that hold across languages.
    fn templates(t: &Strings) -> Vec<(&'static str, &'static str)> {
        vec![
            ("object_one", t.object_one),
            ("object_few", t.object_few),
            ("object_many", t.object_many),
            ("update_available", t.update_available),
            ("update_downloading", t.update_downloading),
            ("update_failed", t.update_failed),
            ("version", t.version),
            ("move_question", t.move_question),
            ("delete_question", t.delete_question),
            ("toast_unpinned", t.toast_unpinned),
            ("toast_trashed", t.toast_trashed),
            ("toast_moved", t.toast_moved),
            ("err_failed", t.err_failed),
            ("err_open", t.err_open),
            ("err_autostart", t.err_autostart),
        ]
    }

    #[test]
    fn every_language_keeps_the_placeholders_of_the_english_original() {
        let places = |text: &str| text.matches("{}").count();
        let english = templates(Lang::En.strings());
        for lang in Lang::ALL {
            for ((name, text), (_, original)) in templates(lang.strings()).into_iter().zip(&english) {
                assert_eq!(places(text), places(original), "{lang:?}.{name}: {text:?}");
            }
        }
    }

    #[test]
    fn no_language_leaves_a_string_blank() {
        for lang in Lang::ALL {
            let table = format!("{:?}", lang.strings());
            assert!(!table.contains(": \"\""), "{lang:?} has an empty string");
        }
    }

    #[test]
    fn placeholders_are_filled_in_order() {
        assert_eq!(fill("«{}» → «{}»", &["a.txt", "Игры"]), "«a.txt» → «Игры»");
        assert_eq!(fill("no places", &["x"]), "no places");
        assert_eq!(fill("{} and {}", &["one"]), "one and ");
    }

    #[test]
    fn russian_and_ukrainian_counts_agree_with_the_number() {
        let ru = |n| Lang::Ru.objects(n);
        assert_eq!(
            [ru(1), ru(3), ru(5), ru(11), ru(21), ru(112)],
            ["1 объект", "3 объекта", "5 объектов", "11 объектов", "21 объект", "112 объектов"]
        );
        assert_eq!(Lang::Uk.objects(2), fill(Lang::Uk.strings().object_few, &["2"]));
    }

    #[test]
    fn english_and_german_tell_one_from_many() {
        assert_eq!(Lang::En.objects(1), "1 item");
        assert_eq!(Lang::En.objects(0), "0 items");
        assert_ne!(Lang::De.objects(1), Lang::De.objects(2).replace('2', "1"));
    }

    #[test]
    fn the_system_language_is_recognised_from_its_locale_name() {
        assert_eq!(Lang::from_locale("ru-RU"), Lang::Ru);
        assert_eq!(Lang::from_locale("zh-Hans-CN"), Lang::Zh);
        assert_eq!(Lang::from_locale("de_AT"), Lang::De);
        assert_eq!(Lang::from_locale("fr-FR"), Lang::En);
        assert_eq!(Lang::from_locale(""), Lang::En);
    }

    #[test]
    fn a_fixed_language_wins_over_the_system_one() {
        assert_eq!(Language::System.resolve(Lang::Ja), Lang::Ja);
        assert_eq!(Language::De.resolve(Lang::Ja), Lang::De);
    }
}
