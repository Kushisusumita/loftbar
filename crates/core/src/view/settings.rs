//! The settings window. Rows are data; one piece of layout code places every kind of row.

use crate::color::Rgba;
use crate::config::{Accent, Hex, IconColor, Position, Shape, Theme, Tint};
use crate::geom::{Rect, Size};
use crate::i18n::fill;
use crate::icons::Icon;
use crate::model::{Folder, TabId};
use crate::scene::{BODY, BODY_MEDIUM, Builder, Enter, HAlign, HoverKind, Paint, SMALL, ScrollInfo, TITLE, TextMeasure, TextStyle, Weight};
use crate::state::{AppState, Surface, UpdateState};
use crate::target::{ButtonKey, RangeKey, SegKey, SettingsTab, SwatchKey, SwitchKey, Target};
use crate::update::MATERIALS;
use crate::view::{Frame, SCREEN_MARGIN, Slot, panel, scroll_bar};

const WIDTH: f32 = 440.0;
const PAD_X: f32 = 16.0;
const HEADER_H: f32 = 52.0;
const TABS_H: f32 = 40.0;
const TOP: f32 = HEADER_H + TABS_H + 2.0;
const BOTTOM_PAD: f32 = 14.0;
const ROW_MIN: f32 = 48.0;
/// Kept free below the window for the toast and the taskbar.
const BOTTOM_ROOM: f32 = 76.0;
const MIN_LABEL: f32 = 96.0;
const SWITCH: Size = Size::new(40.0, 22.0);
const TRACK_W: f32 = 150.0;
const VALUE_W: f32 = 56.0;
/// Side of the square an icon button reacts in.
const ICON_BUTTON: f32 = 36.0;
const SWATCH: f32 = 26.0;
/// Where the text of a folder row starts: after the grip and the icon.
const FOLDER_LABEL_X: f32 = 52.0;

/// Height of a heading between groups of rows, and the style of its words.
const HEADING_H: f32 = 40.0;
const HEADING: TextStyle = TextStyle::new(13.0, Weight::Semibold);
/// Where a row's words start when an icon stands before them.
const ICON_LABEL_X: f32 = 32.0;
/// The least width of the box a choice from a list is shown in.
const CHOICE_MIN_W: f32 = 148.0;
/// The button without words that may stand before a choice.
const EXTRA: f32 = 36.0;
/// Space, with a line through it, between the list and the rows that stay under it.
const FOOTER_GAP: f32 = 9.0;
/// How much quieter than its title a row's explanation is.
const HINT_FADE: f32 = 0.72;

/// Where the project lives; shown on the About tab and opened from there.
pub const WEBSITE: &str = "github.com/Kushisusumita/loftbar";

enum Control {
    /// A row that only says something.
    None,
    /// Not a setting: the name of the group of settings under it.
    Heading,
    Switch {
        key: SwitchKey,
        on: bool,
    },
    Range {
        key: RangeKey,
        fraction: f32,
        text: String,
    },
    Seg {
        key: SegKey,
        options: Vec<&'static str>,
        selected: Option<usize>,
        /// Options that cannot be chosen now, one bit for each, the first lowest.
        closed: u8,
    },
    Swatches {
        key: SwatchKey,
        colors: Vec<Rgba>,
        selected: usize,
        /// A colour of the user's own, which then is the one chosen.
        own: Option<Rgba>,
    },
    /// A button that is just its icon: no frame, a highlight under the pointer. While
    /// what it started is under way it turns into a spinning ring and cannot be pressed.
    Button {
        key: ButtonKey,
        icon: Icon,
        danger: bool,
        busy: bool,
    },
    /// The value of a setting chosen from a list that opens under it.
    Choice {
        key: ButtonKey,
        label: String,
        /// A button without words that stands before the choice: what it does, its
        /// icon, and whether what it started is still under way.
        extra: Option<(ButtonKey, Icon, bool)>,
    },
    Folder {
        id: TabId,
        /// What the folder wears: its icon, or a picture of the user's own.
        glyph: Paint,
        pinned: bool,
        /// Its directory is not there: it cannot be dragged to another place on a panel
        /// that does not show it.
        missing: bool,
    },
}

struct Row {
    icon: Option<Icon>,
    title: String,
    hint: String,
    control: Control,
    enabled: bool,
    /// Stays at the bottom of the window while the rows above it scroll.
    fixed: bool,
}

impl Row {
    fn new(title: &str, hint: &str, control: Control) -> Self {
        Self { icon: None, title: title.to_owned(), hint: hint.to_owned(), control, enabled: true, fixed: false }
    }

    fn fixed(mut self) -> Self {
        self.fixed = true;
        self
    }

    fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
}

fn switch(title: &str, hint: &str, key: SwitchKey, on: bool) -> Row {
    Row::new(title, hint, Control::Switch { key, on })
}

fn seg<const N: usize>(title: &str, hint: &str, key: SegKey, options: [&'static str; N], selected: Option<usize>) -> Row {
    Row::new(title, hint, Control::Seg { key, options: options.to_vec(), selected, closed: 0 })
}

fn range(title: &str, key: RangeKey, fraction: f32, text: String) -> Row {
    Row::new(title, "", Control::Range { key, fraction, text })
}

fn button(title: &str, hint: &str, key: ButtonKey, icon: Icon) -> Row {
    Row::new(title, hint, Control::Button { key, icon, danger: false, busy: false })
}

fn heading(title: &str) -> Row {
    Row::new(title, "", Control::Heading)
}

fn look_rows(s: &AppState) -> Vec<Row> {
    let (look, b, t) = (&s.look, &s.behavior, s.t());
    let own_colors = look.theme == Theme::Dark;
    let set_by = if own_colors { "" } else { t.set_by_windows };
    let material = (look.bar_opacity.get(), look.win_opacity.get(), look.blur.get());
    let preset = MATERIALS.iter().position(|m| *m == material);
    let island = look.shape == Shape::Island;
    let tints = Tint::ALL.iter().map(|tint| tint.colors().1).collect();
    let accents = Accent::ALL.iter().map(|a| a.color()).collect();
    let (own_icons, icon_hex) = match look.icon_color {
        IconColor::Auto => (false, String::new()),
        IconColor::Custom(color) => (true, color.to_hex()),
    };
    let (height, limit) = (look.bar_height, b.name_limit);
    let swatches = |key, colors, selected, own: Option<Hex>| Control::Swatches { key, colors, selected, own: own.map(|own| own.0) };
    vec![
        heading(t.section_colors),
        seg(t.theme, "", SegKey::Theme, [t.theme_system, t.theme_dark], Some(look.theme as usize)).icon(Icon::Moon),
        // The last option is not chosen but arrived at: it marks sliders that have been
        // moved away from every preset.
        Row::new(
            t.material,
            "",
            Control::Seg {
                key: SegKey::Material,
                options: vec![t.material_glass, t.material_frosted, t.material_light, t.material_solid, t.material_custom],
                selected: Some(preset.unwrap_or(MATERIALS.len())),
                closed: if preset.is_some() { 1 << MATERIALS.len() } else { 0 },
            },
        )
        .icon(Icon::Layers),
        Row::new(t.tint, set_by, swatches(SwatchKey::Tint, tints, look.tint as usize, look.tint_own))
            .enabled(own_colors)
            .icon(Icon::Palette),
        Row::new(t.accent, set_by, swatches(SwatchKey::Accent, accents, look.accent as usize, look.accent_own))
            .enabled(own_colors)
            .icon(Icon::Drop),
        seg(t.icon_color, &icon_hex, SegKey::IconColor, [t.icon_color_auto, t.icon_color_custom], Some(usize::from(own_icons)))
            .icon(Icon::Wand),
        Row::new(
            t.font,
            "",
            Control::Choice {
                key: ButtonKey::Font,
                label: look.font.clone().unwrap_or_else(|| t.font_default.to_owned()),
                // The way back to the standard font, while another is in use.
                extra: (!look.has_usual_font()).then_some((ButtonKey::FontReset, Icon::Undo, false)),
            },
        )
        .icon(Icon::Text),
        switch(t.font_fetch, if look.google_font.is_some() { "" } else { t.font_none_hint }, SwitchKey::GoogleFonts, look.google_fonts)
            .enabled(look.google_font.is_some())
            .icon(Icon::Globe),
        Row::new(
            t.fonts_fetched,
            t.font_fetch_note,
            Control::Choice {
                key: ButtonKey::GoogleFont,
                label: look.google_font.clone().unwrap_or_else(|| t.font_none.to_owned()),
                extra: Some((ButtonKey::FetchFont, Icon::CloudDown, s.font_busy)),
            },
        )
        .icon(Icon::Archive),
        range(t.font_size, RangeKey::FontSize, look.font_size.fraction(), format!("{}%", look.font_size.get())).icon(Icon::Ruler),
        range(t.blur, RangeKey::Blur, look.blur.fraction(), format!("{} px", look.blur.get())).icon(Icon::Cloud),
        switch(t.motion, "", SwitchKey::Motion, b.motion).icon(Icon::Zap),
        heading(t.section_panel),
        seg(t.shape, "", SegKey::Shape, [t.shape_bar, t.shape_island], Some(look.shape as usize)).icon(Icon::Pill),
        range(t.gap, RangeKey::Gap, look.gap.fraction(), format!("{} px", look.gap.get())).enabled(island).icon(Icon::Wide),
        range(t.bar_height, RangeKey::BarHeight, height.fraction(), format!("{} px", height.get())).icon(Icon::Ruler),
        range(t.bar_opacity, RangeKey::BarOpacity, look.bar_opacity.fraction(), format!("{}%", look.bar_opacity.get())).icon(Icon::Opacity),
        switch(t.gear, t.gear_hint, SwitchKey::Gear, b.gear).icon(Icon::Tune),
        // How the folders stand on the panel and what is written beside them.
        heading(t.tab_folders),
        seg(t.folder_size, "", SegKey::FolderSize, [t.size_compact, t.size_stretch], Some(usize::from(b.stretch))).icon(Icon::Grid),
        seg(t.align, "", SegKey::Align, [t.align_left, t.align_center, t.align_right], Some(b.align as usize))
            .enabled(!b.stretch)
            .icon(Icon::Ruler),
        switch(t.show_names, "", SwitchKey::Names, b.names).icon(Icon::Text),
        switch(t.shorten, "", SwitchKey::Shorten, b.shorten).icon(Icon::Scissors),
        range(t.name_limit, RangeKey::NameLimit, limit.fraction(), limit.get().to_string()).enabled(b.shorten).icon(Icon::Hash),
        // A count stands beside a name: without names there is nothing to switch.
        switch(t.counts, t.counts_hint, SwitchKey::Counts, b.counts).enabled(b.names).icon(Icon::List),
        heading(t.section_windows),
        range(t.win_opacity, RangeKey::WinOpacity, look.win_opacity.fraction(), format!("{}%", look.win_opacity.get())).icon(Icon::Opacity),
        range(t.radius, RangeKey::Radius, look.radius.fraction(), format!("{} px", look.radius.get())).icon(Icon::Circle),
    ]
}

fn behavior_rows(s: &AppState) -> Vec<Row> {
    let (b, t) = (&s.behavior, s.t());
    let delay = Control::Range { key: RangeKey::RevealDelay, fraction: b.reveal_delay.fraction(), text: format!("{} ms", b.reveal_ms()) };
    let closed = s.closed_edges();
    let closed_edges = Position::ALL.iter().enumerate().fold(0u8, |bits, (at, edge)| bits | (u8::from(closed.has(*edge)) << at));
    vec![
        // Where the panel stands, beside the switch that closes edges to it.
        heading(t.section_panel),
        Row::new(
            t.position,
            if closed_edges == 0 { "" } else { t.edge_shared },
            Control::Seg {
                key: SegKey::Position,
                options: vec![t.position_top, t.position_left, t.position_right],
                selected: Some(s.look.position as usize),
                closed: closed_edges,
            },
        )
        .icon(Icon::Dock),
        switch(t.mind_monitors, t.mind_monitors_hint, SwitchKey::MindMonitors, b.mind_monitors).icon(Icon::Monitor),
        heading(t.section_auto_hide),
        switch(t.auto_hide, t.auto_hide_hint, SwitchKey::AutoHide, b.auto_hide).icon(Icon::Hide),
        Row::new(t.reveal_delay, t.reveal_delay_hint, delay).enabled(b.auto_hide).icon(Icon::Timer),
        // A panel that never hides has no edge to keep closed.
        switch(t.desktop_only, t.desktop_only_hint, SwitchKey::DesktopOnly, b.desktop_only).enabled(b.auto_hide).icon(Icon::Home),
        switch(t.taskbar_auto_hide, t.windows_setting, SwitchKey::TaskbarAutoHide, s.toggles.taskbar_auto_hide).icon(Icon::Monitor),
        heading(t.section_navigation),
        switch(t.drag_reorder, "", SwitchKey::DragReorder, b.drag_reorder).icon(Icon::Move),
        switch(t.hover_open, "", SwitchKey::HoverOpen, b.hover_open).icon(Icon::Navigate),
        switch(t.wheel, "", SwitchKey::Wheel, b.wheel).icon(Icon::Mouse),
        switch(t.arrows, "", SwitchKey::Arrows, b.arrows).icon(Icon::Wide),
        switch(t.list, "", SwitchKey::List, b.list).icon(Icon::List),
        switch(t.tooltips, t.tooltips_hint, SwitchKey::Tooltips, b.tooltips).icon(Icon::Chat),
    ]
}

fn window_rows(s: &AppState) -> Vec<Row> {
    let (b, t) = (&s.behavior, s.t());
    vec![
        heading(t.section_files),
        switch(t.thumbnails, t.thumbnails_hint, SwitchKey::Thumbnails, b.thumbnails).icon(Icon::Img),
        switch(t.show_hidden, t.show_hidden_hint, SwitchKey::Hidden, b.show_hidden).icon(Icon::Eye),
        switch(t.show_extensions, "", SwitchKey::Extensions, b.extensions).icon(Icon::Text),
        switch(t.confirm_delete, "", SwitchKey::ConfirmDelete, b.confirm_delete).icon(Icon::Shield),
        heading(t.section_buttons),
        switch(t.search_button, "", SwitchKey::SearchButton, b.search_button).icon(Icon::Search),
        switch(t.view_button, "", SwitchKey::ViewButton, b.view_button).icon(Icon::Grid),
        switch(t.sort_button, "", SwitchKey::SortButton, b.sort_button).icon(Icon::Sort),
        switch(t.new_folder_button, "", SwitchKey::NewFolderButton, b.new_folder_button).icon(Icon::NewDir),
    ]
}

fn general_rows(s: &AppState) -> Vec<Row> {
    let (b, t) = (&s.behavior, s.t());
    vec![
        Row::new(t.language, "", Control::Choice { key: ButtonKey::Language, label: s.language.label(t).to_owned(), extra: None })
            .icon(Icon::Lang),
        switch(t.autostart, "", SwitchKey::Autostart, s.toggles.autostart).icon(Icon::Power),
        switch(t.toasts, t.toasts_hint, SwitchKey::Toasts, b.toasts).icon(Icon::Bell),
    ]
}

fn folder_rows(s: &AppState) -> Vec<Row> {
    let (t, lang, pal) = (s.t(), s.lang(), s.palette());
    let row = |f: &Folder| {
        // A folder whose directory is gone says so in place of a count that no longer holds.
        let count = if f.missing { Some(t.folder_missing.to_owned()) } else { f.count.map(|n| lang.objects(n)) };
        let off_panel = (!f.pinned).then(|| t.not_on_panel.to_owned());
        let hint = count.into_iter().chain(off_panel).collect::<Vec<_>>().join(" · ");
        let ink = if f.pinned && !f.missing { pal.icon } else { pal.fg2 };
        Row::new(&f.title, &hint, Control::Folder { id: f.id, glyph: panel::folder_glyph(s, f, ink), pinned: f.pinned, missing: f.missing })
    };
    // In the order of the panel; then those the panel cannot show; then those taken off it.
    let lost = s.pinned().filter(|f| f.missing);
    let mut rows: Vec<Row> = s.on_panel().chain(lost).chain(s.folders.iter().filter(|f| !f.pinned)).map(row).collect();
    // Adding a folder is always at hand, however long the list above it grows.
    rows.push(button(t.pick_folder, t.pick_folder_hint, ButtonKey::PickFolder, Icon::Plus).icon(Icon::FolderOpen).fixed());
    rows.push(button(t.new_folder, t.new_folder_hint, ButtonKey::NewPanelFolder, Icon::NewDir).icon(Icon::Dir).fixed());
    rows
}

fn about_rows(s: &AppState) -> Vec<Row> {
    let (b, t) = (&s.behavior, s.t());
    // Looking again is a turning arrow; taking what was found, an arrow down.
    let (status, icon, busy) = match &s.update {
        UpdateState::Unknown => (t.update_never.to_owned(), Icon::Refresh, false),
        UpdateState::Checking => (t.update_checking.to_owned(), Icon::Refresh, true),
        UpdateState::Current => (t.update_current.to_owned(), Icon::Refresh, false),
        UpdateState::Available(version) => (fill(t.update_available, &[version]), Icon::Down, false),
        UpdateState::Downloading(version) => (fill(t.update_downloading, &[version]), Icon::Down, true),
        UpdateState::Failed(reason) => (fill(t.update_failed, &[reason]), Icon::Refresh, false),
    };
    vec![
        Row::new("Loftbar", &fill(t.version, &[crate::VERSION]), Control::None).icon(Icon::Info),
        Row::new(t.license, t.license_text, Control::None).icon(Icon::Scales),
        Row::new(t.updates, &status, Control::Button { key: ButtonKey::Update, icon, danger: false, busy }).icon(Icon::CloudDown),
        switch(t.check_daily, t.check_daily_hint, SwitchKey::CheckUpdates, b.check_updates).icon(Icon::Calendar),
        switch(t.auto_update, t.auto_update_hint, SwitchKey::AutoUpdate, b.auto_update).enabled(b.check_updates).icon(Icon::Package),
        button(t.website, WEBSITE, ButtonKey::Website, Icon::External).icon(Icon::GitHub),
    ]
}

fn rows(s: &AppState, tab: SettingsTab) -> Vec<Row> {
    match tab {
        SettingsTab::Look => look_rows(s),
        SettingsTab::Behavior => behavior_rows(s),
        SettingsTab::Window => window_rows(s),
        SettingsTab::Folders => folder_rows(s),
        SettingsTab::General => general_rows(s),
        SettingsTab::About => about_rows(s),
    }
}

fn control_size(control: &Control, measure: &dyn TextMeasure) -> Size {
    let text_w = |t: &str| measure.measure(t, BODY, None).w.ceil();
    match control {
        Control::None | Control::Heading => Size::new(0.0, 0.0),
        Control::Switch { .. } | Control::Folder { .. } => SWITCH,
        Control::Range { .. } => Size::new(TRACK_W + 8.0 + VALUE_W, 24.0),
        Control::Seg { options, .. } => {
            let buttons: f32 = options.iter().map(|o| text_w(o) + 22.0).sum();
            Size::new(buttons + 2.0 * options.len().saturating_sub(1) as f32 + 4.0, 36.0)
        }
        // The colours on offer, and after them the way to one of one's own.
        Control::Swatches { colors, .. } => Size::new((colors.len() + 1) as f32 * (SWATCH + 10.0) - 10.0 + 8.0, SWATCH + 8.0),
        Control::Button { .. } => Size::new(ICON_BUTTON, ICON_BUTTON),
        // The name of the choice, and a chevron that says there are others.
        Control::Choice { label, extra, .. } => {
            let before = if extra.is_some() { EXTRA + 6.0 } else { 0.0 };
            Size::new(before + (text_w(label) + 50.0).max(CHOICE_MIN_W), 36.0)
        }
    }
}

struct Placed {
    row: Row,
    /// Offset from the top of the scrolled content; for a row that stays at the bottom,
    /// from the top of the footer.
    y: f32,
    h: f32,
    label_x: f32,
    label_w: f32,
    hint_h: f32,
    /// Control box, relative to the row.
    control: Rect,
    /// The control did not fit beside the words and stands under them.
    wrapped: bool,
}

struct SettingsLayout {
    rect: Rect,
    viewport: Rect,
    /// Where the rows that do not scroll stand; empty on tabs that have none.
    footer: Rect,
    scroll: ScrollInfo,
    placed: Vec<Placed>,
    tab: SettingsTab,
}

fn layout(s: &AppState, measure: &dyn TextMeasure) -> Option<SettingsLayout> {
    let tab = s.settings?;
    let pl = panel::layout(s, measure);
    let inner = WIDTH - 2.0 * PAD_X;
    let (mut y, mut footer_h) = (0.0, 0.0);
    let placed: Vec<Placed> = rows(s, tab)
        .into_iter()
        .map(|row| {
            let size = control_size(&row.control, measure);
            let label_x = match (&row.control, row.icon) {
                (Control::Folder { .. }, _) => FOLDER_LABEL_X,
                (_, Some(_)) => ICON_LABEL_X,
                (_, None) => 0.0,
            };
            let beside = inner - label_x - 12.0 - size.w;
            let wraps = beside < MIN_LABEL;
            let label_w = if wraps { inner - label_x } else { beside };
            let hint_h = if row.hint.is_empty() { 0.0 } else { measure.measure(&row.hint, SMALL, Some(label_w)).h.ceil() + 2.0 };
            let text_h = BODY.line() + hint_h;
            let (h, control) = if matches!(row.control, Control::Heading) {
                (HEADING_H, Rect::default())
            } else if wraps {
                let h = 8.0 + text_h + 6.0 + size.h + 6.0;
                // Under its words. A row of options takes the whole width there, and
                // shares it out; anything else stands at the right edge like the rest.
                let w = if matches!(row.control, Control::Seg { .. }) { inner } else { size.w };
                (h, Rect::new((inner - w).max(0.0), 8.0 + text_h + 6.0, w, size.h))
            } else {
                let h = (text_h + 12.0).max(ROW_MIN);
                (h, Rect::new(inner - size.w, ((h - size.h) / 2.0).round(), size.w, size.h))
            };
            let along = if row.fixed { &mut footer_h } else { &mut y };
            let at = *along;
            *along += h;
            Placed { row, y: at, h, label_x, label_w, hint_h, control, wrapped: wraps }
        })
        .collect();
    let footer_room = if footer_h > 0.0 { FOOTER_GAP + footer_h } else { 0.0 };

    let top = if pl.vertical { 0.0 } else { pl.window.bottom() } + SCREEN_MARGIN;
    let beside_panel = if s.look.position == Position::Right { pl.window.w } else { 0.0 };
    let x = (s.screen.w - SCREEN_MARGIN - WIDTH - beside_panel).max(SCREEN_MARGIN);
    let max_h = (s.screen.h - top - BOTTOM_ROOM).max(TOP + ROW_MIN + footer_room + BOTTOM_PAD);
    let height = (TOP + y + footer_room + BOTTOM_PAD).min(max_h);
    let viewport = Rect::new(PAD_X, TOP, inner, height - TOP - footer_room - BOTTOM_PAD);
    Some(SettingsLayout {
        rect: Rect::new(x, top, WIDTH, height),
        viewport,
        footer: Rect::new(PAD_X, viewport.bottom() + footer_room - footer_h, inner, footer_h),
        scroll: ScrollInfo { max: (y - viewport.h).max(0.0), page: viewport.h },
        placed,
        tab,
    })
}

impl SettingsLayout {
    /// The row inside the window, at the given scroll offset.
    fn row_rect(&self, placed: &Placed, scroll: f32) -> Rect {
        if placed.row.fixed {
            return Rect::new(self.footer.x, self.footer.y + placed.y, self.footer.w, placed.h);
        }
        Rect::new(self.viewport.x, self.viewport.y + placed.y - scroll, self.viewport.w, placed.h)
    }
}

pub fn scroll_info(s: &AppState, measure: &dyn TextMeasure) -> ScrollInfo {
    layout(s, measure).map(|l| l.scroll).unwrap_or_default()
}

/// From where to where, down the window, the list of the open tab scrolls.
pub fn list_span(s: &AppState, measure: &dyn TextMeasure) -> (f32, f32) {
    layout(s, measure).map_or((0.0, 0.0), |l| (l.viewport.y, l.viewport.bottom()))
}

/// Where each folder that is on the panel sits in the list, in the window's coordinates.
pub fn folder_slots(s: &AppState, measure: &dyn TextMeasure) -> Vec<Slot> {
    let Some(l) = layout(s, measure).filter(|l| l.tab == SettingsTab::Folders) else { return Vec::new() };
    let scroll = s.settings_scroll.clamp(0.0, l.scroll.max);
    let slot = |placed: &Placed| match placed.row.control {
        Control::Folder { id, pinned: true, missing: false, .. } => Some(Slot { id, start: l.row_rect(placed, scroll).y, len: placed.h }),
        _ => None,
    };
    l.placed.iter().filter_map(slot).collect()
}

pub fn build(s: &AppState, measure: &dyn TextMeasure) -> Option<Frame> {
    let pal = s.palette();
    let l = layout(s, measure)?;
    let t = s.t();
    let size = Size::new(l.rect.w, l.rect.h);
    let mut b = Builder::new(size, &pal, measure);
    b.set_scroll(l.scroll);
    let whole = Rect::new(0.0, 0.0, size.w, size.h);

    b.set_enter(Enter::Up);
    // The ground grows and shrinks with the tab instead of jumping to its size.
    let glass = Paint::Glass { tint: pal.tint.alpha(pal.win_alpha), blur: pal.blur, radius: pal.radius, light: pal.light };
    b.part(&Target::Settings, whole, glass).glide = true;
    b.part(&Target::Settings, whole, Paint::Stroke { color: Rgba::WHITE.alpha(0.06), radius: pal.radius, width: 1.0 }).glide = true;
    b.label(&Target::Settings, Rect::new(PAD_X, 10.0, size.w - 80.0, 36.0), t.settings_title, TITLE, pal.fg, HAlign::Start);
    b.hit(Target::Settings, whole, None);

    let close = Rect::new(size.w - 8.0 - 36.0, 10.0, 36.0, 36.0);
    b.button(&Target::SettingsClose, close, pal.control_radius, false, None);
    b.lifting_icon(&Target::SettingsClose, close.inset(9.0, 9.0), Icon::Close, pal.fg, 1.8);
    // Export, import, reset, quit: things done to the settings, not settings themselves.
    let more = Rect::new(close.x - 38.0, close.y, 36.0, 36.0);
    b.button(&Target::SettingsMore, more, pal.control_radius, false, None);
    b.lifting_icon(&Target::SettingsMore, more.inset(8.0, 8.0), Icon::More, pal.fg, 2.4);

    // Tabs give up some of their padding when a language's words are long.
    let words: f32 = SettingsTab::ALL.iter().map(|tab| b.width(tab.title(t), BODY_MEDIUM)).sum();
    let tabs = SettingsTab::ALL.len() as f32;
    let pad = ((size.w - 24.0 - words - 2.0 * (tabs - 1.0)) / tabs).clamp(8.0, 20.0);
    let mut x = 12.0;
    for tab in SettingsTab::ALL {
        let target = Target::SettingsTab(tab);
        let w = b.width(tab.title(t), BODY_MEDIUM) + pad;
        let rect = Rect::new(x, HEADER_H, w, 32.0);
        let selected = tab == l.tab;
        b.button(&target, rect, pal.control_radius, selected, None);
        b.label(&target, rect, tab.title(t), BODY_MEDIUM, if selected { pal.selected_fg } else { pal.fg }, HAlign::Center);
        x += w + 2.0;
    }

    let clip = b.clip(l.viewport);
    let below = b.clip(l.footer);
    if l.footer.h > 0.0 {
        let line = Rect::new(l.footer.x, l.footer.y - (FOOTER_GAP / 2.0).ceil(), l.footer.w, 1.0);
        b.deco(line, Paint::Fill { color: pal.line, radius: 0.0 });
    }
    let scroll = s.settings_scroll.clamp(0.0, l.scroll.max);
    let carried = s.drag.filter(|d| d.place == Surface::Settings);
    for (index, placed) in l.placed.iter().enumerate() {
        let slot = l.row_rect(placed, scroll);
        // The folder in hand follows the pointer; the others keep to their slots.
        let in_hand = matches!(placed.row.control, Control::Folder { id, .. } if carried.is_some_and(|d| d.id == id));
        let rect = match carried.filter(|_| in_hand) {
            Some(drag) => Rect { y: (drag.at - drag.grab).clamp(l.viewport.y, l.viewport.bottom() - slot.h), ..slot },
            None => slot,
        };
        if placed.row.fixed {
            row(&mut b, index, placed, rect, below, false);
        } else if rect.intersects(&l.viewport) {
            row(&mut b, index, placed, rect, clip, in_hand);
        }
    }
    scroll_bar(&mut b, Surface::Settings, l.viewport, scroll, l.scroll);
    Some(Frame { rect: l.rect, scene: b.finish() })
}

fn row(b: &mut Builder, index: usize, placed: &Placed, rect: Rect, clip: usize, in_hand: bool) {
    let pal = b.pal;
    let r = &placed.row;
    let fade = if r.enabled { 1.0 } else { 0.45 };
    // Folders keep their identity as they change places, so they can glide; other rows
    // are keyed by position: one that changes kind is rebuilt, one that stays is reused.
    let key = match r.control {
        Control::Folder { id, .. } => Target::FolderRow(id),
        _ => Target::Deco(20_000 + index as u16),
    };
    b.begin_group(&key, rect, Some(clip)).glide = matches!(r.control, Control::Folder { .. }) && !in_hand;
    if in_hand {
        b.part(&key, rect.inset(-6.0, 1.0), Paint::Fill { color: pal.well, radius: pal.control_radius });
    }

    if matches!(r.control, Control::Heading) {
        // Set low in its strip: it belongs to the rows under it, not to those above.
        let line = Rect::new(rect.x, rect.bottom() - HEADING.line() - 4.0, rect.w, HEADING.line());
        b.part(&key, line, Paint::Text { text: r.title.clone(), style: HEADING, color: pal.accent, align: HAlign::Start, wrap: false });
        b.end_group();
        return;
    }

    let text_h = BODY.line() + placed.hint_h;
    let text_top = if placed.wrapped { rect.y + 8.0 } else { rect.y + ((rect.h - text_h) / 2.0).round() };
    if let Some(icon) = r.icon {
        let at = Rect::new(rect.x, text_top + ((text_h - 20.0) / 2.0).round(), 20.0, 20.0);
        b.part(&key, at, Paint::Icon { icon, color: pal.fg2, stroke: 1.6 }).opacity = fade;
    }
    let label = Rect::new(rect.x + placed.label_x, text_top, placed.label_w, BODY.line());
    b.part(&key, label, Paint::Text { text: r.title.clone(), style: BODY_MEDIUM, color: pal.fg, align: HAlign::Start, wrap: false })
        .opacity = fade;
    if !r.hint.is_empty() {
        let hint = Rect::new(label.x, label.bottom() + 2.0, placed.label_w, placed.hint_h - 2.0);
        b.part(&key, hint, Paint::Text { text: r.hint.clone(), style: SMALL, color: pal.fg2, align: HAlign::Start, wrap: true }).opacity =
            fade * HINT_FADE;
    }

    let at = placed.control.shifted(rect.x, rect.y);
    let live = r.enabled.then_some(clip);
    match &r.control {
        Control::None | Control::Heading => {}
        Control::Switch { key, on } => toggle(b, Target::Switch(*key), at, *on, fade, live),
        Control::Range { key, fraction, text } => {
            let track = Rect::new(at.x, at.y, TRACK_W, at.h);
            let target = Target::Range(*key);
            let line = Rect::new(track.x, track.y + 10.0, track.w, 4.0);
            let thumb_x = (track.x + (track.w - 14.0) * fraction).round();
            b.part(&target, line, Paint::Fill { color: pal.well, radius: 2.0 }).opacity = fade;
            b.part(&target, Rect::new(line.x, line.y, thumb_x + 7.0 - line.x, 4.0), Paint::Fill { color: pal.accent, radius: 2.0 })
                .opacity = fade;
            b.part(&target, Rect::new(thumb_x, track.y + 5.0, 14.0, 14.0), Paint::Fill { color: pal.accent_fill, radius: 7.0 }).opacity =
                fade;
            if let Some(clip) = live {
                b.hit(target.clone(), track, Some(clip)).drag = true;
            }
            let value = Rect::new(track.right() + 8.0, at.y + ((at.h - BODY.line()) / 2.0).round(), VALUE_W, BODY.line());
            b.part(&target, value, Paint::Text { text: text.clone(), style: BODY, color: pal.fg2, align: HAlign::End, wrap: false })
                .opacity = fade;
        }
        Control::Seg { key, options, selected, closed } => {
            b.part(&Target::Seg(*key, u8::MAX), at, Paint::Fill { color: pal.well, radius: 8.0 }).opacity = fade;
            // Options share out whatever room the row has beyond what their words need.
            let natural: Vec<f32> = options.iter().map(|option| b.width(option, BODY) + 22.0).collect();
            let gaps = 2.0 * options.len().saturating_sub(1) as f32;
            let spare = ((at.w - 4.0 - gaps - natural.iter().sum::<f32>()) / options.len().max(1) as f32).max(0.0);
            let mut x = at.x + 2.0;
            let rects: Vec<Rect> = natural
                .iter()
                .map(|w| {
                    let rect = Rect::new(x.round(), at.y + 2.0, (w + spare).round(), 32.0);
                    x += w + spare + 2.0;
                    rect
                })
                .collect();
            // One mark for whichever option is on: it glides from the last to this.
            if let Some(on) = selected.and_then(|i| rects.get(i)) {
                let mark = b.part(&Target::Seg(*key, u8::MAX), *on, Paint::Fill { color: pal.selected, radius: pal.control_radius });
                (mark.opacity, mark.glide) = (fade, true);
            }
            for (i, (option, rect)) in options.iter().zip(&rects).enumerate() {
                let target = Target::Seg(*key, i as u8);
                let on = *selected == Some(i);
                // An option that cannot be chosen is still named, but does not answer.
                let shut = closed & (1 << i) != 0 && !on;
                let fade = if shut { fade * 0.35 } else { fade };
                if let Some(clip) = live.filter(|_| !shut) {
                    b.button(&target, *rect, pal.control_radius, false, Some(clip));
                }
                let ink = if on { pal.selected_fg } else { pal.fg };
                b.part(
                    &target,
                    Rect::new(rect.x, rect.y + ((rect.h - BODY.line()) / 2.0).round(), rect.w, BODY.line()),
                    Paint::Text { text: (*option).to_owned(), style: BODY, color: ink, align: HAlign::Center, wrap: false },
                )
                .opacity = fade;
            }
        }
        Control::Swatches { key, colors, selected, own } => {
            // Past the colours on offer stands every colour there is: the way to one's own.
            let every: Vec<(f32, Rgba)> = (0..=6).map(|step| (step as f32 / 6.0, Rgba::hsl(step as f32 * 60.0, 0.9, 0.62))).collect();
            let selected = if own.is_some() { colors.len() } else { *selected };
            for i in 0..=colors.len() {
                let target = Target::Swatch(*key, i as u8);
                let dot = Rect::new(at.x + 4.0 + i as f32 * (SWATCH + 10.0), at.y + 4.0, SWATCH, SWATCH);
                let paint = match (colors.get(i), own) {
                    (Some(color), _) => Paint::Fill { color: *color, radius: SWATCH / 2.0 },
                    (None, Some(own)) => Paint::Fill { color: *own, radius: SWATCH / 2.0 },
                    (None, None) => Paint::Gradient { stops: every.clone(), down: false, radius: SWATCH / 2.0 },
                };
                b.part(&target, dot, paint).opacity = fade;
                b.part(&target, dot, Paint::Stroke { color: pal.line, radius: SWATCH / 2.0, width: 1.0 }).opacity = fade;
                if selected == i && r.enabled {
                    b.part(&target, dot.inset(-4.0, -4.0), Paint::Stroke { color: pal.fg, radius: SWATCH / 2.0 + 4.0, width: 2.0 });
                }
                if let Some(clip) = live {
                    b.hit(target, dot.inset(-4.0, -4.0), Some(clip));
                }
            }
        }
        Control::Button { key, icon, danger, busy } => {
            let target = Target::Button(*key);
            let ink = if *danger { pal.danger } else { pal.fg };
            let glyph = at.inset((at.w - 20.0) / 2.0, (at.h - 20.0) / 2.0);
            match live.filter(|_| !*busy) {
                Some(clip) => {
                    b.button(&target, at, pal.control_radius, false, Some(clip));
                    b.lifting_icon(&target, glyph, *icon, ink, 1.7);
                }
                None if *busy => b.part(&target, glyph, Paint::Icon { icon: Icon::Loader, color: pal.accent, stroke: 2.0 }).spin = true,
                None => b.part(&target, glyph, Paint::Icon { icon: *icon, color: ink, stroke: 1.7 }).opacity = fade,
            }
        }
        Control::Choice { key, label, extra } => {
            // The button that stands before the choice, then the choice in what is left.
            let mut at = at;
            if let Some((extra, icon, busy)) = extra {
                let target = Target::Button(*extra);
                let spot = Rect::new(at.x, at.y, EXTRA, at.h);
                let glyph = spot.inset((spot.w - 20.0) / 2.0, (spot.h - 20.0) / 2.0);
                match live.filter(|_| !*busy) {
                    Some(clip) => {
                        b.button(&target, spot, pal.control_radius, false, Some(clip));
                        b.lifting_icon(&target, glyph, *icon, pal.fg2, 1.7);
                    }
                    None if *busy => b.part(&target, glyph, Paint::Icon { icon: Icon::Loader, color: pal.accent, stroke: 2.0 }).spin = true,
                    None => b.part(&target, glyph, Paint::Icon { icon: *icon, color: pal.fg2, stroke: 1.7 }).opacity = fade,
                }
                at = Rect::new(at.x + EXTRA + 6.0, at.y, at.w - EXTRA - 6.0, at.h);
            }
            let target = Target::Button(*key);
            b.part(&target, at, Paint::Fill { color: pal.well, radius: 8.0 }).opacity = fade;
            if let Some(clip) = live {
                b.button(&target, at.inset(2.0, 2.0), pal.control_radius, false, Some(clip));
            }
            let text = Rect::new(at.x + 14.0, at.y + ((at.h - BODY.line()) / 2.0).round(), at.w - 46.0, BODY.line());
            b.part(
                &target,
                text,
                Paint::Text { text: (*label).to_owned(), style: BODY, color: pal.fg, align: HAlign::Start, wrap: false },
            )
            .opacity = fade;
            let chevron = Rect::new(at.right() - 28.0, at.y + ((at.h - 16.0) / 2.0).round(), 16.0, 16.0);
            b.part(&target, chevron, Paint::Icon { icon: Icon::DownArrow, color: pal.fg2, stroke: 1.8 }).opacity = fade;
        }
        Control::Folder { id, glyph, pinned, missing } => {
            let mid = rect.y + (rect.h / 2.0).round();
            // The whole label answers to the pointer on every row, so that each has its
            // menu; a folder that is on the panel is also dragged by it.
            let handle = Rect::new(rect.x, rect.y, placed.label_x + placed.label_w, rect.h);
            let on_panel = *pinned && !*missing;
            if on_panel {
                b.part(&key, Rect::new(rect.x, mid - 8.0, 16.0, 16.0), Paint::Icon { icon: Icon::Grip, color: pal.fg2, stroke: 2.2 })
                    .opacity = 0.7;
            }
            b.hit(key.clone(), handle, Some(clip)).grab = on_panel;
            let spot = Rect::new(rect.x + 18.0, mid - 14.0, 28.0, 28.0);
            let choose = Target::FolderIcon(*id);
            b.button(&choose, spot, pal.control_radius, false, Some(clip));
            b.part(&choose, spot.inset(4.0, 4.0), glyph.clone()).hover = Some((choose.clone(), HoverKind::Lift));
            toggle(b, Target::FolderPin(*id), at, *pinned, 1.0, Some(clip));
        }
    }
    b.end_group();
}

fn toggle(b: &mut Builder, target: Target, at: Rect, on: bool, fade: f32, live: Option<usize>) {
    let pal = b.pal;
    let track = if on { pal.switch_on } else { pal.switch_off };
    b.part(&target, at, Paint::Fill { color: track, radius: at.h / 2.0 }).opacity = fade;
    let x = if on { at.right() - 19.0 } else { at.x + 3.0 };
    let knob = b.part(&target, Rect::new(x, at.y + 3.0, 16.0, 16.0), Paint::Fill { color: Rgba::WHITE, radius: 8.0 });
    knob.opacity = fade;
    knob.glide = true;
    if let Some(clip) = live {
        b.hit(target, at.inset(-4.0, -8.0), Some(clip));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, FolderConfig};
    use crate::i18n::{Lang, Language};
    use crate::scene::testing::MonoMeasure;
    use crate::state::Drag;

    fn state(tab: SettingsTab) -> AppState {
        let folders = ["Игры", "Работа", "Медиа"]
            .iter()
            .enumerate()
            .map(|(n, t)| FolderConfig {
                path: format!("C:\\{t}").into(),
                title: (*t).into(),
                icon: None,
                pinned: n != 2,
                id: None,
                picture: None,
            })
            .collect();
        let mut s = AppState::new(Config { folders, ..Config::default() }, Size::new(1440.0, 810.0), Lang::Ru);
        s.settings = Some(tab);
        s
    }

    fn scene(s: &AppState) -> crate::scene::Scene {
        build(s, &MonoMeasure).expect("settings are open").scene
    }

    /// The icon a button of the scene is drawn as.
    fn icon_of(scene: &crate::scene::Scene, key: ButtonKey) -> Option<Icon> {
        scene.nodes.iter().find_map(|node| match &node.paint {
            Paint::Icon { icon, .. } if node.key.target == Target::Button(key) => Some(*icon),
            _ => None,
        })
    }

    #[test]
    fn buttons_are_bare_icons_that_light_up_under_the_pointer() {
        let sc = scene(&state(SettingsTab::Folders));
        for (key, icon) in [(ButtonKey::PickFolder, Icon::Plus), (ButtonKey::NewPanelFolder, Icon::NewDir)] {
            assert_eq!(icon_of(&sc, key), Some(icon), "{key:?}");
            let hit = sc.hit_rect(&Target::Button(key));
            assert_eq!((hit.w, hit.h), (ICON_BUTTON, ICON_BUTTON), "{key:?}");
            let parts: Vec<_> = sc.nodes.iter().filter(|node| node.key.target == Target::Button(key)).collect();
            let resting_fills =
                parts.iter().filter(|node| matches!(node.paint, Paint::Fill { .. } | Paint::Stroke { .. }) && node.hover.is_none());
            assert_eq!(resting_fills.count(), 0, "{key:?}: no frame and no fill until the pointer is on it");
            assert!(!parts.iter().any(|node| matches!(node.paint, Paint::Text { .. })), "{key:?}: the row says what the button does");
        }
    }

    #[test]
    fn the_tabs_hold_settings_only_and_what_is_done_with_them_opens_from_the_header() {
        for tab in SettingsTab::ALL {
            let mut s = state(tab);
            s.screen = Size::new(1440.0, 4000.0);
            let sc = scene(&s);
            assert!(sc.has_hit(&Target::SettingsMore), "{tab:?}");
            for words in ["Сбросить настройки", "Закрыть Loftbar", "Экспорт настроек", "Импорт настроек"]
            {
                assert!(!sc.has_text(words), "{tab:?} still lists {words:?}");
            }
        }
    }

    #[test]
    fn rows_are_gathered_under_headings_that_are_not_rows_themselves() {
        let mut s = state(SettingsTab::Behavior);
        s.screen = Size::new(1440.0, 4000.0);
        let sc = scene(&s);
        let headings = ["Панель", "Автоскрытие", "Навигация"];
        let tops: Vec<f32> = headings
            .iter()
            .map(|words| {
                let found =
                    sc.nodes.iter().find(|n| matches!(&n.paint, Paint::Text { text, style, .. } if text == words && *style == HEADING));
                found.unwrap_or_else(|| panic!("no heading {words:?}")).rect.y
            })
            .collect();
        assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "in order, top to bottom");
        let below =
            |words: &str| sc.nodes.iter().find(|n| matches!(&n.paint, Paint::Text { text, .. } if text == words)).expect("row").rect.y;
        assert!(below("Задержка появления") > tops[1] && below("Задержка появления") < tops[2]);
        assert!(below("Прокрутка колёсиком") > tops[2]);
    }

    #[test]
    fn an_explanation_is_quieter_than_the_name_it_explains() {
        let sc = scene(&state(SettingsTab::About));
        let node = |words: &str| sc.nodes.iter().find(|n| matches!(&n.paint, Paint::Text { text, .. } if text == words)).expect("text");
        assert!(node("Loftbar сам проверяет, не вышла ли новая версия").opacity < node("Проверять обновления раз в сутки").opacity);
    }

    #[test]
    fn a_look_for_updates_under_way_shows_a_spinning_ring_that_cannot_be_pressed() {
        let mut s = state(SettingsTab::About);
        let resting = scene(&s);
        assert!(!resting.nodes.iter().any(|n| n.spin));
        for busy in [UpdateState::Checking, UpdateState::Downloading("9.9.9".into())] {
            s.update = busy;
            let sc = scene(&s);
            let ring = sc.nodes.iter().find(|n| n.spin).expect("something turns");
            assert!(matches!(ring.paint, Paint::Icon { icon: Icon::Loader, .. }));
            assert!(!sc.has_hit(&Target::Button(ButtonKey::Update)));
        }
    }

    #[test]
    fn the_project_page_wears_the_mark_of_where_it_lives() {
        let sc = scene(&state(SettingsTab::About));
        assert!(sc.nodes.iter().any(|n| matches!(n.paint, Paint::Icon { icon: Icon::GitHub, .. })));
        assert_eq!(icon_of(&sc, ButtonKey::Website), Some(Icon::External));
    }

    #[test]
    fn the_chosen_language_is_named_in_full_beside_a_chevron() {
        let mut s = state(SettingsTab::General);
        s.settings_scroll = f32::MAX;
        let sc = scene(&s);
        let hit = sc.hit_rect(&Target::Button(ButtonKey::Language));
        let name = sc.nodes.iter().find(|n| n.key.target == Target::Button(ButtonKey::Language) && matches!(n.paint, Paint::Text { .. }));
        let name = name.expect("the language is named");
        let needed = MonoMeasure.measure("Как в Windows", BODY_MEDIUM, None).w;
        assert!(name.rect.w >= needed, "room for the whole name in the weight it is drawn in");
        assert!(name.rect.right() <= hit.right() - 24.0, "and for the chevron after it");
        assert_eq!(icon_of(&sc, ButtonKey::Language), Some(Icon::DownArrow));
    }

    #[test]
    fn the_wait_at_the_edge_has_a_slider_that_needs_a_hiding_panel() {
        let mut s = state(SettingsTab::Behavior);
        s.screen = Size::new(1440.0, 4000.0);
        assert!(scene(&s).has_hit(&Target::Range(RangeKey::RevealDelay)) && scene(&s).has_text("560 ms"));
        s.behavior.auto_hide = false;
        assert!(!scene(&s).has_hit(&Target::Range(RangeKey::RevealDelay)), "a panel that is always there has nothing to wait for");
    }

    #[test]
    fn every_setting_has_an_icon_before_its_name() {
        for tab in [SettingsTab::Look, SettingsTab::Behavior, SettingsTab::About] {
            let mut s = state(tab);
            s.screen = Size::new(1440.0, 4000.0);
            let l = layout(&s, &MonoMeasure).expect("open");
            for placed in &l.placed {
                let heading = matches!(placed.row.control, Control::Heading);
                assert_eq!(placed.row.icon.is_some(), !heading, "{tab:?}: {}", placed.row.title);
            }
        }
    }

    #[test]
    fn adding_a_folder_stays_in_reach_under_a_list_too_long_for_the_window() {
        let folders = (0..30).map(|n| FolderConfig {
            path: format!("C:\\f{n}").into(),
            title: format!("Папка {n}"),
            icon: None,
            pinned: true,
            id: None,
            picture: None,
        });
        let mut s = AppState::new(Config { folders: folders.collect(), ..Config::default() }, Size::new(1440.0, 420.0), Lang::Ru);
        s.settings = Some(SettingsTab::Folders);
        let l = layout(&s, &MonoMeasure).expect("open");
        assert!(l.scroll.max > 0.0, "the list scrolls");
        let window = Rect::new(0.0, 0.0, l.rect.w, l.rect.h);
        for scroll in [0.0, l.scroll.max] {
            s.settings_scroll = scroll;
            let sc = scene(&s);
            for key in [ButtonKey::PickFolder, ButtonKey::NewPanelFolder] {
                let hit = sc.hit_rect(&Target::Button(key));
                assert!(hit.y >= l.viewport.bottom() && hit.bottom() <= window.bottom(), "{key:?} at scroll {scroll}: {hit:?}");
            }
        }
        // The list itself ends above them.
        assert!(l.footer.y > l.viewport.bottom() && l.footer.h > 0.0);
        assert_eq!(layout(&state(SettingsTab::Look), &MonoMeasure).expect("open").footer.h, 0.0, "other tabs have no such rows");
    }

    #[test]
    fn what_is_about_the_program_as_a_whole_has_a_tab_of_its_own_and_about_names_the_licence() {
        let general = scene(&state(SettingsTab::General));
        assert!(general.has_hit(&Target::Button(ButtonKey::Language)));
        assert!(general.has_hit(&Target::Switch(SwitchKey::Autostart)) && general.has_hit(&Target::Switch(SwitchKey::Toasts)));
        let mut s = state(SettingsTab::Behavior);
        s.screen = Size::new(1440.0, 4000.0);
        assert!(!scene(&s).has_hit(&Target::Button(ButtonKey::Language)), "and is not repeated under Behavior");
        let about = scene(&state(SettingsTab::About));
        assert!(about.has_text("Лицензия") && about.has_text("Открытый исходный код, лицензия MIT"));
    }

    /// Every control a tab holds when nothing of it is cut off by the screen.
    fn held(tab: SettingsTab) -> Vec<Target> {
        let mut s = state(tab);
        s.screen = Size::new(1440.0, 4000.0);
        let is_a_setting = |target: &Target| matches!(target, Target::Switch(_) | Target::Seg(..) | Target::Range(_) | Target::Button(_));
        scene(&s).hits.into_iter().map(|hit| hit.target).filter(is_a_setting).collect()
    }

    #[test]
    fn how_things_look_is_on_one_tab_and_what_the_panel_does_on_another() {
        let look = held(SettingsTab::Look);
        for key in [SwitchKey::Motion, SwitchKey::Gear, SwitchKey::Names, SwitchKey::Shorten, SwitchKey::Counts] {
            assert!(look.contains(&Target::Switch(key)), "{key:?} is about the look");
        }
        assert!(look.contains(&Target::Seg(SegKey::FolderSize, 0)) && look.contains(&Target::Seg(SegKey::Shape, 0)));

        let behavior = held(SettingsTab::Behavior);
        for key in [SwitchKey::MindMonitors, SwitchKey::AutoHide, SwitchKey::DesktopOnly, SwitchKey::Wheel, SwitchKey::Tooltips] {
            assert!(behavior.contains(&Target::Switch(key)), "{key:?} is about what the panel does");
        }
        assert!(behavior.contains(&Target::Seg(SegKey::Position, 0)), "where the panel stands is beside the edges closed to it");
    }

    #[test]
    fn what_a_folder_window_shows_has_a_tab_of_its_own() {
        let window = held(SettingsTab::Window);
        let files = [SwitchKey::Thumbnails, SwitchKey::Hidden, SwitchKey::Extensions, SwitchKey::ConfirmDelete];
        let buttons = [SwitchKey::SearchButton, SwitchKey::ViewButton, SwitchKey::SortButton, SwitchKey::NewFolderButton];
        let expected: Vec<Target> = files.into_iter().chain(buttons).map(Target::Switch).collect();
        assert_eq!(window, expected, "the files first, then the buttons, and nothing else");
        let mut s = state(SettingsTab::Window);
        s.screen = Size::new(1440.0, 4000.0);
        let sc = scene(&s);
        assert!(sc.has_text("Файлы") && sc.has_text("Кнопки"));
        assert_eq!(sc.scroll.max, 0.0, "short enough to be seen whole");
    }

    #[test]
    fn no_setting_is_on_two_tabs() {
        let mut seen: Vec<(Target, SettingsTab)> = Vec::new();
        for tab in SettingsTab::ALL {
            for target in held(tab) {
                if let Some((_, other)) = seen.iter().find(|(known, _)| *known == target) {
                    panic!("{target:?} is on {other:?} and on {tab:?}");
                }
                seen.push((target, tab));
            }
        }
        assert!(seen.len() > 50, "and they were all looked at: {}", seen.len());
    }

    #[test]
    fn six_tabs_stand_side_by_side_inside_the_window_in_every_language() {
        for lang in Lang::ALL {
            let mut s = state(SettingsTab::General);
            s.system_lang = lang;
            let frame = build(&s, &MonoMeasure).expect("open");
            let tabs: Vec<Rect> = SettingsTab::ALL.iter().map(|tab| frame.scene.hit_rect(&Target::SettingsTab(*tab))).collect();
            assert!(tabs.windows(2).all(|pair| pair[0].right() <= pair[1].x), "{lang:?}: none over another");
            assert!(tabs[tabs.len() - 1].right() <= frame.rect.w - 12.0, "{lang:?}: the last one ends inside the window");
        }
    }

    #[test]
    fn sliders_moved_away_from_every_preset_are_marked_as_the_users_own() {
        let on = |s: &AppState| {
            let l = layout(s, &MonoMeasure).expect("open");
            l.placed.iter().find_map(|placed| match &placed.row.control {
                Control::Seg { key: SegKey::Material, options, selected, closed } => Some((options.len(), *selected, *closed)),
                _ => None,
            })
        };
        let mut s = state(SettingsTab::Look);
        assert_eq!(on(&s), Some((5, Some(1), 1 << 4)), "a preset is on; the user's own cannot be chosen, only arrived at");
        s.look.blur = crate::config::Blur::new(7);
        assert_eq!(on(&s), Some((5, Some(4), 0)), "no preset has this blur");
        assert!(scene(&s).has_text("Своё"));
    }

    #[test]
    fn a_row_of_options_under_its_words_takes_the_whole_width_and_marks_the_chosen_one_once() {
        let s = state(SettingsTab::Look);
        let l = layout(&s, &MonoMeasure).expect("open");
        let presets = l.placed.iter().find(|p| matches!(p.row.control, Control::Seg { key: SegKey::Material, .. })).expect("presets");
        assert!(presets.wrapped, "five options do not fit beside their name");
        assert_eq!((presets.control.x, presets.control.w), (0.0, l.viewport.w), "so they take the whole row");

        let sc = scene(&s);
        let marks: Vec<_> = sc.nodes.iter().filter(|n| n.key.target == Target::Seg(SegKey::Material, u8::MAX) && n.glide).collect();
        assert_eq!(marks.len(), 1, "one mark, which glides from option to option");
        let first = sc.hit_rect(&Target::Seg(SegKey::Material, 0));
        let fourth = sc.hit_rect(&Target::Seg(SegKey::Material, 3));
        assert!(first.x < fourth.x && fourth.right() <= PAD_X + l.viewport.w + 0.5);
    }

    #[test]
    fn the_window_is_absent_until_opened() {
        let mut s = state(SettingsTab::Look);
        s.settings = None;
        assert!(build(&s, &MonoMeasure).is_none());
    }

    #[test]
    fn the_window_sits_at_the_right_below_the_panel() {
        let frame = build(&state(SettingsTab::Look), &MonoMeasure).expect("open");
        assert_eq!(frame.rect.x, 1440.0 - SCREEN_MARGIN - WIDTH);
        assert_eq!(frame.rect.y, 48.0 + SCREEN_MARGIN);
        assert!(frame.rect.bottom() <= 810.0 - BOTTOM_ROOM);
    }

    #[test]
    fn a_panel_on_the_right_pushes_the_window_aside() {
        let mut s = state(SettingsTab::Look);
        s.look.position = Position::Right;
        let frame = build(&s, &MonoMeasure).expect("open");
        assert_eq!(frame.rect.right(), 1440.0 - 176.0 - SCREEN_MARGIN);
        assert_eq!(frame.rect.y, SCREEN_MARGIN);
    }

    #[test]
    fn on_a_small_screen_the_window_shrinks_and_its_rows_scroll() {
        let mut s = state(SettingsTab::Behavior);
        s.screen = Size::new(1024.0, 600.0);
        let frame = build(&s, &MonoMeasure).expect("open");
        assert!(frame.rect.bottom() <= 600.0 - BOTTOM_ROOM && frame.rect.x >= SCREEN_MARGIN);
        assert!(frame.scene.scroll.max > 0.0);
        assert!(frame.scene.has_hit(&Target::SettingsClose) && frame.scene.has_hit(&Target::SettingsTab(SettingsTab::About)));
    }

    #[test]
    fn every_tab_can_be_reached_and_the_window_can_be_closed() {
        let sc = scene(&state(SettingsTab::Look));
        for tab in SettingsTab::ALL {
            assert!(sc.has_hit(&Target::SettingsTab(tab)), "{tab:?}");
        }
        assert!(sc.has_hit(&Target::SettingsClose));
    }

    #[test]
    fn in_every_language_the_tabs_and_the_controls_fit_the_window() {
        for language in Language::ALL {
            for tab in SettingsTab::ALL {
                let mut s = state(tab);
                s.language = language;
                s.look.theme = Theme::Dark;
                s.look.shape = Shape::Island;
                let l = layout(&s, &MonoMeasure).expect("open");
                for placed in &l.placed {
                    assert!(placed.control.right() <= l.viewport.w + 0.5, "{language:?} {tab:?}: {}", placed.row.title);
                }
                let last_tab = build(&s, &MonoMeasure).expect("open").scene.hit_rect(&Target::SettingsTab(SettingsTab::About));
                assert!(last_tab.right() <= WIDTH - 12.0, "{language:?}: the tabs run out of the window");
            }
        }
    }

    #[test]
    fn colours_are_fixed_unless_the_dark_theme_is_chosen() {
        let mut s = state(SettingsTab::Look);
        assert!(!scene(&s).has_hit(&Target::Swatch(SwatchKey::Tint, 0)));
        assert!(scene(&s).has_text("Задаёт Windows"));
        s.look.theme = Theme::Dark;
        let dark = scene(&s);
        assert!(dark.has_hit(&Target::Swatch(SwatchKey::Tint, 0)) && dark.has_hit(&Target::Swatch(SwatchKey::Accent, 5)));
    }

    #[test]
    fn there_are_two_themes() {
        let top = scene(&state(SettingsTab::Look));
        assert!(top.has_hit(&Target::Seg(SegKey::Theme, 1)) && !top.has_hit(&Target::Seg(SegKey::Theme, 2)));
    }

    #[test]
    fn a_chosen_icon_colour_is_named_beside_its_switch() {
        let mut s = state(SettingsTab::Look);
        assert!(!scene(&s).texts().iter().any(|t| t.starts_with('#')));
        s.look.icon_color = IconColor::Custom(Rgba::rgb(255, 128, 0));
        assert!(scene(&s).has_text("#FF8000"));
    }

    #[test]
    fn the_gap_slider_needs_a_floating_panel() {
        let mut s = state(SettingsTab::Look);
        s.screen = Size::new(1440.0, 4000.0);
        assert!(!scene(&s).has_hit(&Target::Range(RangeKey::Gap)));
        s.look.shape = Shape::Island;
        let hit = scene(&s).hits.into_iter().find(|h| h.target == Target::Range(RangeKey::Gap)).expect("slider");
        assert!(hit.drag);
        assert_eq!(hit.rect.w, TRACK_W);
    }

    #[test]
    fn the_behaviour_tab_scrolls_and_lists_its_switches() {
        let s = state(SettingsTab::Behavior);
        let frame = build(&s, &MonoMeasure).expect("open");
        assert!(frame.scene.scroll.max > 0.0, "more rows than fit");
        assert!(frame.scene.has_text("Учитывать соседние мониторы"));
        assert!(frame.scene.has_hit(&Target::Switch(SwitchKey::MindMonitors)));
    }

    #[test]
    fn the_folders_tab_lists_shown_and_hidden_folders() {
        let sc = scene(&state(SettingsTab::Folders));
        assert!(sc.has_text("Игры") && sc.has_text("Медиа"));
        assert!(sc.has_text("не на панели"));
        assert!(sc.has_hit(&Target::FolderPin(TabId(2))) && sc.has_hit(&Target::FolderIcon(TabId(2))));
        assert!(sc.has_hit(&Target::Button(ButtonKey::PickFolder)));
    }

    #[test]
    fn folders_on_the_panel_are_dragged_by_their_names_and_hidden_ones_stay_put() {
        let sc = scene(&state(SettingsTab::Folders));
        let handle = sc.hits.iter().find(|h| h.target == Target::FolderRow(TabId(0))).expect("handle");
        assert!(handle.grab);
        let hidden =
            sc.hits.iter().find(|h| h.target == Target::FolderRow(TabId(2))).expect("every row answers to the pointer, for its menu");
        assert!(!hidden.grab, "a folder that is not on the panel has no place to change");
        let slots = folder_slots(&state(SettingsTab::Folders), &MonoMeasure);
        assert_eq!(slots.iter().map(|slot| slot.id).collect::<Vec<_>>(), [TabId(0), TabId(1)]);
        assert_eq!(slots[1].start, slots[0].start + slots[0].len);
        assert_eq!(handle.rect.y, slots[0].start);
    }

    #[test]
    fn the_folder_in_hand_follows_the_pointer_and_the_rest_glide() {
        let mut s = state(SettingsTab::Folders);
        let slots = folder_slots(&s, &MonoMeasure);
        s.drag = Some(Drag { id: TabId(0), place: Surface::Settings, at: slots[0].start + 30.0, grab: 10.0 });
        let sc = scene(&s);
        let group = |id| sc.groups.iter().find(|g| g.key.target == Target::FolderRow(TabId(id))).expect("row");
        assert_eq!(group(0).rect.y, slots[0].start + 20.0);
        assert!(!group(0).glide && group(1).glide);
    }

    #[test]
    fn the_about_tab_names_the_version_and_follows_the_update() {
        let mut s = state(SettingsTab::About);
        let fresh = scene(&s);
        assert!(fresh.has_text(&format!("Версия {}", crate::VERSION)));
        assert!(fresh.has_text("Обновления ещё не проверялись"));
        assert_eq!(icon_of(&fresh, ButtonKey::Update), Some(Icon::Refresh));
        assert!(fresh.has_hit(&Target::Button(ButtonKey::Update)) && fresh.has_hit(&Target::Button(ButtonKey::Website)));

        s.update = UpdateState::Available("9.9.9".into());
        let found = scene(&s);
        assert!(found.has_text("Доступна версия 9.9.9"));
        assert_eq!(icon_of(&found, ButtonKey::Update), Some(Icon::Down), "an arrow down: take it");
    }

    #[test]
    fn updating_by_itself_needs_the_daily_check() {
        let mut s = state(SettingsTab::About);
        assert!(scene(&s).has_hit(&Target::Switch(SwitchKey::AutoUpdate)));
        s.behavior.check_updates = false;
        assert!(!scene(&s).has_hit(&Target::Switch(SwitchKey::AutoUpdate)));
    }

    #[test]
    fn keeping_to_the_desktop_is_for_a_panel_that_hides() {
        let mut s = state(SettingsTab::Behavior);
        s.screen = Size::new(1440.0, 4000.0);
        let key = Target::Switch(SwitchKey::DesktopOnly);
        assert!(!s.behavior.desktop_only, "off unless asked for");
        assert!(scene(&s).has_hit(&key) && scene(&s).has_text("Только на рабочем столе"));
        s.behavior.auto_hide = false;
        assert!(!scene(&s).has_hit(&key), "a panel that never hides has no edge to keep closed");
    }

    #[test]
    fn counts_cannot_be_switched_while_the_names_they_stand_beside_are_off() {
        let mut s = state(SettingsTab::Look);
        s.screen = Size::new(1440.0, 4000.0);
        let tab = SettingsTab::ALL.into_iter().find(|tab| {
            s.settings = Some(*tab);
            scene(&s).has_hit(&Target::Switch(SwitchKey::Names))
        });
        assert!(tab.is_some() && scene(&s).has_hit(&Target::Switch(SwitchKey::Counts)), "both are on one tab");
        s.behavior.names = false;
        let off = scene(&s);
        assert!(off.has_hit(&Target::Switch(SwitchKey::Names)) && !off.has_hit(&Target::Switch(SwitchKey::Counts)));
    }

    #[test]
    fn a_switch_knob_slides_between_its_two_ends() {
        let mut s = state(SettingsTab::Look);
        s.screen = Size::new(1440.0, 4000.0);
        let knob_x = |s: &AppState| {
            scene(s)
                .nodes
                .into_iter()
                .find(|n| n.glide && n.key.target == Target::Switch(SwitchKey::Names))
                .map(|n| n.rect.x)
                .expect("knob")
        };
        let on = knob_x(&s);
        s.behavior.names = false;
        assert_eq!(on - knob_x(&s), 18.0);
    }
}
