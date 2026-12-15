//! The pop-up menu, and the two pickers that open in its place: icons and colours.

use crate::color::{Hsv, Rgba, parse_color};
use crate::config::{Density, MosaicColumns, ViewMode};
use crate::geom::{Point, Rect, Size};
use crate::icons::Icon;
use crate::menu::{MenuItem, menu_items, menu_title};
use crate::scene::{BODY, Builder, EditSlot, Enter, HAlign, HoverKind, Paint, SMALL, ScrollInfo, TextMeasure};
use crate::state::{Anchor, AppState, IconFor, MenuKind, Surface, same_path};
use crate::target::{RangeKey, SegKey, SwitchKey, Target};
use crate::view::{Frame, SCROLL_STRIP, Segments, flyout, scroll_bar, segmented, slider, toggle};

const WIDTH: f32 = 236.0;
const PAD: f32 = 6.0;
const ITEM_H: f32 = 36.0;
const RULE_H: f32 = 13.0;
const TITLE_H: f32 = 30.0;
/// Tall enough for the longest menu there is, the orders of a folder, to show whole.
const MAX_H: f32 = 460.0;
/// Menus stay this far from the screen edges.
const EDGE: f32 = 4.0;

const ICON_COLUMNS: usize = 10;
const ICON_CELL: f32 = 36.0;
/// Across the round mark in the corner of one of the user's own pictures that takes the
/// picture away.
const BADGE: f32 = 16.0;
/// About eleven rows; the rest of the set is a turn of the wheel away.
const ICONS_MAX_H: f32 = 440.0;

/// The colour picker: the square, the row with the line of hues under it.
const PICKER_W: f32 = 232.0;
/// The field for a link to a font.
const LINK_W: f32 = 300.0;
const SPOT_H: f32 = 148.0;
const HUE_ROW: f32 = 28.0;
const HUE_LINE: f32 = 12.0;
const KNOB: f32 = 16.0;
const FIELD_H: f32 = 36.0;
const HINT_H: f32 = 22.0;

/// A menu in parts that have names: how wide a column of it is, the room between two
/// columns, an item, and the name over a part.
const PART_W: f32 = 252.0;
const PART_GAP: f32 = 13.0;
const PART_ITEM_H: f32 = 30.0;
const PART_NAME_H: f32 = 26.0;

/// The choice of a view: how wide it is, the strip the views stand in side by side,
/// the room under it, the words over the control that sizes what the view shows, and
/// the control itself.
const VIEW_W: f32 = 340.0;
const VIEW_STRIP: f32 = 58.0;
const VIEW_GAP: f32 = 8.0;
const VIEW_WORDS: f32 = 26.0;
const VIEW_CONTROL: f32 = 36.0;
/// What the choice of a view holds under its title, from top to bottom: the views, the
/// size of what they show, and the two switches for what is shown of the files.
const VIEW_CONTENT: f32 = VIEW_STRIP + VIEW_GAP + VIEW_WORDS + VIEW_CONTROL + RULE_H + 2.0 * ITEM_H;

/// Every hue in turn, for the line the hue is chosen on.
fn hues() -> Vec<(f32, Rgba)> {
    (0..=6).map(|step| (step as f32 / 6.0, Hsv { h: step as f32 * 60.0, s: 1.0, v: 1.0 }.color())).collect()
}

enum Body {
    Items(Vec<MenuItem>),
    /// What the thing wears now, to mark it in the grid: an icon, or one of the user's
    /// own pictures.
    Icons(Icon, Option<String>),
    Colors,
    Link,
    /// The views of a folder window side by side, with what belongs to the one chosen.
    View(Vec<MenuItem>),
    /// Items in parts that have names, in one column or in several side by side.
    Parts(Vec<MenuItem>),
}

/// How many columns a menu in parts has, and how tall the column at `column` stands.
fn part_columns(items: &[MenuItem]) -> u8 {
    items.iter().map(|item| item.column).max().map_or(1, |last| last + 1)
}

fn part_height(items: &[MenuItem], column: u8) -> f32 {
    let room =
        |item: &MenuItem| PART_ITEM_H + if item.separated { RULE_H } else { 0.0 } + if item.heading.is_some() { PART_NAME_H } else { 0.0 };
    items.iter().filter(|item| item.column == column).map(room).sum()
}

struct MenuLayout {
    rect: Rect,
    body: Body,
    title: Option<&'static str>,
    scroll: ScrollInfo,
    /// The scrolled part: rows or the icon grid.
    list: Rect,
}

fn current_icon(s: &AppState, what: &IconFor) -> Icon {
    match what {
        IconFor::Tab(id) => s.folder(*id).map_or(Icon::Dir, |f| f.icon),
        IconFor::Path(path) => s.icon_choices.iter().find(|c| same_path(&c.path, path)).map_or(Icon::Dir, |c| c.icon),
    }
}

fn current_picture(s: &AppState, what: &IconFor) -> Option<String> {
    match what {
        IconFor::Tab(id) => s.folder(*id).and_then(|f| f.picture.clone()),
        IconFor::Path(path) => s.icon_choices.iter().find(|c| same_path(&c.path, path)).and_then(|c| c.picture.clone()),
    }
}

/// How tall the user's own pictures stand in the picker, with the row that adds one
/// and the rule under them.
fn own_pictures_height(s: &AppState) -> f32 {
    ITEM_H + s.pictures.len().div_ceil(ICON_COLUMNS) as f32 * ICON_CELL + RULE_H
}

fn layout(s: &AppState) -> Option<MenuLayout> {
    let menu = s.menu.as_ref()?;
    let title = menu_title(&menu.kind, s.t());
    let head = if title.is_some() { TITLE_H } else { 0.0 };
    // Width, height of the scrolled content, the most the menu may be tall, and what follows the content.
    let (body, width, content, max_h, tail) = match &menu.kind {
        MenuKind::Icons(what) => {
            let rows = Icon::FOLDER.len().div_ceil(ICON_COLUMNS) as f32;
            let width = ICON_COLUMNS as f32 * ICON_CELL + 2.0 * PAD + SCROLL_STRIP;
            let body = Body::Icons(current_icon(s, what), current_picture(s, what));
            (body, width, own_pictures_height(s) + rows * ICON_CELL, ICONS_MAX_H, 0.0)
        }
        MenuKind::FontLink { .. } => (Body::Link, LINK_W + 2.0 * (PAD + 6.0), FIELD_H, f32::MAX, 2.0 * HINT_H),
        MenuKind::Colors { .. } => {
            let width = PICKER_W + 2.0 * (PAD + 6.0);
            (Body::Colors, width, SPOT_H + 12.0 + HUE_ROW, f32::MAX, 10.0 + FIELD_H + HINT_H)
        }
        MenuKind::View => (Body::View(menu_items(s)), VIEW_W, VIEW_CONTENT, f32::MAX, 0.0),
        MenuKind::Sort => {
            let items = menu_items(s);
            let columns = part_columns(&items);
            let width = f32::from(columns) * PART_W + f32::from(columns - 1) * PART_GAP + 2.0 * PAD;
            let tallest = (0..columns).map(|column| part_height(&items, column)).fold(0.0, f32::max);
            (Body::Parts(items), width, tallest, f32::MAX, 0.0)
        }
        _ => {
            let items = menu_items(s);
            if items.is_empty() {
                return None;
            }
            let content = items.iter().map(|i| ITEM_H + if i.separated { RULE_H } else { 0.0 }).sum();
            (Body::Items(items), WIDTH, content, MAX_H, 0.0)
        }
    };
    let chrome = 2.0 * PAD + head + tail;
    let height = (chrome + content).min(max_h).min(s.screen.h - 2.0 * EDGE);
    let viewport = (height - chrome).max(0.0);

    let (x, y) = match menu.anchor {
        Anchor::At(point) => (point.x, point.y),
        Anchor::Under(rect) => (rect.x, rect.bottom() + EDGE),
    };
    let x = x.clamp(EDGE, (s.screen.w - width - EDGE).max(EDGE));
    let y = y.clamp(EDGE, (s.screen.h - height - EDGE).max(EDGE));
    Some(MenuLayout {
        rect: Rect::new(x, y, width, height),
        body,
        title,
        scroll: ScrollInfo { max: (content - viewport).max(0.0), page: viewport },
        list: Rect::new(PAD, PAD + head, width - 2.0 * PAD, viewport),
    })
}

/// The scroll nearest to the menu's own at which the item at `index` is wholly in view.
pub fn scroll_showing(s: &AppState, index: usize) -> Option<f32> {
    let l = layout(s)?;
    let Body::Items(items) = &l.body else { return None };
    let scroll = s.menu.as_ref().map_or(0.0, |m| m.scroll);
    let mut top = 0.0;
    for (at, item) in items.iter().enumerate() {
        if item.separated {
            top += RULE_H;
        }
        if at == index {
            let wanted = if top < scroll { top } else { scroll.max(top + ITEM_H - l.list.h) };
            return Some(wanted.clamp(0.0, l.scroll.max));
        }
        top += ITEM_H;
    }
    None
}

pub fn scroll_info(s: &AppState, _measure: &dyn TextMeasure) -> ScrollInfo {
    layout(s).map(|l| l.scroll).unwrap_or_default()
}

pub fn build(s: &AppState, measure: &dyn TextMeasure) -> Option<Frame> {
    let l = layout(s)?;
    let pal = s.palette();
    let size = Size::new(l.rect.w, l.rect.h);
    let mut b = Builder::new(size, &pal, measure);
    b.set_scroll(l.scroll);
    let whole = Rect::new(0.0, 0.0, size.w, size.h);
    let radius = (pal.radius - 2.0).max(0.0);

    b.set_enter(Enter::Pop);
    // The same glass as the windows: whatever the user made of those, menus follow.
    let glass = Paint::Glass { tint: pal.tint.alpha(pal.win_alpha), blur: pal.blur, radius, light: pal.light };
    b.part(&Target::Menu, whole, glass).glide = true;
    b.part(&Target::Menu, whole, Paint::Stroke { color: Rgba::WHITE.alpha(0.08), radius, width: 1.0 }).glide = true;
    if let Some(title) = l.title {
        b.label(&Target::Menu, Rect::new(PAD + 10.0, PAD, size.w - 2.0 * PAD - 20.0, TITLE_H), title, SMALL, pal.fg2, HAlign::Start);
    }
    b.hit(Target::Menu, whole, None);
    // Beside the title of the icons: the way back to the icon there was, when another
    // has been chosen.
    if matches!(s.menu.as_ref().map(|m| &m.kind), Some(MenuKind::Icons(what)) if s.has_own_icon(what)) {
        let spot = Rect::new(size.w - PAD - SCROLL_STRIP - 28.0, PAD + 1.0, 28.0, 28.0);
        b.button(&Target::IconReset, spot, pal.control_radius, false, None);
        b.lifting_icon(&Target::IconReset, spot.inset(6.0, 6.0), Icon::Undo, pal.fg2, 1.8);
    }

    let scroll = s.menu.as_ref().map_or(0.0, |m| m.scroll).clamp(0.0, l.scroll.max);
    match &l.body {
        Body::Items(items) => rows(&mut b, items, l.list, scroll, s.menu.as_ref().and_then(|m| m.cursor)),
        Body::Icons(icon, picture) => icon_grid(&mut b, s, *icon, picture.as_deref(), l.list, scroll),
        Body::Colors => color_picker(&mut b, s, l.list),
        Body::Link => font_link(&mut b, s, l.list),
        Body::View(views) => view_choice(&mut b, s, views, l.list, s.menu.as_ref().and_then(|m| m.cursor)),
        Body::Parts(items) => parts(&mut b, items, l.list, s.menu.as_ref().and_then(|m| m.cursor)),
    }
    // The bar lies over the right edge of the list, where rows keep clear of it.
    let lane = Rect { w: l.list.w - SCROLL_STRIP, ..l.list };
    scroll_bar(&mut b, Surface::Menu, lane, scroll, l.scroll);
    Some(Frame { rect: l.rect, scene: b.finish() })
}

fn rows(b: &mut Builder, items: &[MenuItem], list: Rect, scroll: f32, cursor: Option<usize>) {
    let pal = b.pal;
    let clip = b.clip(list);
    let mut y = list.y - scroll;
    for (index, item) in items.iter().enumerate() {
        if item.separated {
            let rule = Rect::new(list.x + 8.0, y + 6.0, list.w - 16.0, 1.0);
            b.begin_group(&Target::Deco(u16::MAX), rule, Some(clip));
            b.deco(rule, Paint::Fill { color: pal.line, radius: 0.0 });
            b.end_group();
            y += RULE_H;
        }
        let rect = Rect::new(list.x, y, list.w, ITEM_H);
        y += ITEM_H;
        if rect.intersects(&list) {
            row(b, index, item, rect, Some(clip), cursor == Some(index));
        }
    }
}

/// One item of a menu: its icon, its words, and a mark when it is the one chosen.
fn row(b: &mut Builder, index: usize, item: &MenuItem, rect: Rect, clip: Option<usize>, under_keys: bool) {
    let pal = b.pal;
    let target = Target::MenuItem(index);
    let ink = if item.danger { pal.danger } else { pal.fg };
    let fade = if item.enabled { 1.0 } else { 0.4 };
    b.begin_group(&target, rect, clip);
    if item.enabled {
        b.button(&target, rect, pal.control_radius, under_keys, clip);
    }
    let glyph = Rect::new(rect.x + 10.0, rect.y + ((rect.h - 18.0) / 2.0).round(), 18.0, 18.0);
    b.part(&target, glyph, Paint::Icon { icon: item.icon, color: ink, stroke: 1.6 }).opacity = fade;
    let label_w = rect.w - 48.0 - if item.checked { 26.0 } else { 0.0 };
    b.part(
        &target,
        Rect::new(rect.x + 38.0, rect.y + ((rect.h - BODY.line()) / 2.0).round(), label_w, BODY.line()),
        Paint::Text { text: item.label.clone(), style: BODY, color: ink, align: HAlign::Start, wrap: false },
    )
    .opacity = fade;
    if item.checked {
        let mark = Rect::new(rect.right() - 26.0, rect.y + ((rect.h - 16.0) / 2.0).round(), 16.0, 16.0);
        b.part(&target, mark, Paint::Icon { icon: Icon::Check, color: ink, stroke: 2.0 });
    }
    b.end_group();
}

/// A menu in parts that have names. Each column is laid from the top down: a rule
/// where a part is set off, the name of a part, then its items.
fn parts(b: &mut Builder, items: &[MenuItem], list: Rect, cursor: Option<usize>) {
    let pal = b.pal;
    for column in 0..part_columns(items) {
        let x = list.x + f32::from(column) * (PART_W + PART_GAP);
        if column > 0 {
            b.deco(Rect::new(x - (PART_GAP / 2.0).ceil(), list.y + 4.0, 1.0, list.h - 8.0), Paint::Fill { color: pal.line, radius: 0.0 });
        }
        let mut y = list.y;
        for (index, item) in items.iter().enumerate().filter(|(_, item)| item.column == column) {
            if item.separated {
                b.deco(Rect::new(x + 8.0, y + 6.0, PART_W - 16.0, 1.0), Paint::Fill { color: pal.line, radius: 0.0 });
                y += RULE_H;
            }
            if let Some(name) = item.heading {
                b.label(&Target::Menu, Rect::new(x + 10.0, y, PART_W - 20.0, PART_NAME_H), name, SMALL, pal.fg2, HAlign::Start);
                y += PART_NAME_H;
            }
            row(b, index, item, Rect::new(x, y, PART_W, PART_ITEM_H), None, cursor == Some(index));
            y += PART_ITEM_H;
        }
    }
}

fn icon_grid(b: &mut Builder, s: &AppState, current: Icon, worn: Option<&str>, list: Rect, scroll: f32) {
    let pal = b.pal;
    let clip = b.clip(list);
    let lane = list.w - SCROLL_STRIP;

    // First what is the user's own: the way to add a picture, and those already added.
    let add = Rect::new(list.x, list.y - scroll, lane, ITEM_H);
    if add.intersects(&list) {
        let target = Target::PickPicture;
        b.begin_group(&target, add, Some(clip));
        b.button(&target, add, pal.control_radius, false, Some(clip));
        b.part(&target, Rect::new(add.x + 10.0, add.y + 9.0, 18.0, 18.0), Paint::Icon { icon: Icon::Plus, color: pal.accent, stroke: 1.8 });
        b.label(&target, Rect::new(add.x + 38.0, add.y, add.w - 48.0, add.h), s.t().own_picture, BODY, pal.fg, HAlign::Start);
        b.end_group();
    }
    let cell_at = |index: usize, top: f32| {
        let (row, column) = (index / ICON_COLUMNS, index % ICON_COLUMNS);
        Rect::new(list.x + column as f32 * ICON_CELL, top + row as f32 * ICON_CELL, ICON_CELL, ICON_CELL)
    };
    let own_top = add.bottom();
    for (index, name) in s.pictures.iter().enumerate() {
        let cell = cell_at(index, own_top);
        if !cell.intersects(&list) {
            continue;
        }
        let target = Target::PictureChoice(index);
        b.begin_group(&target, cell, Some(clip));
        b.button(&target, cell.inset(1.0, 1.0), pal.control_radius, worn == Some(name.as_str()), Some(clip));
        let picture = Paint::FileIcon { path: s.picture_path(name), fallback: Icon::Img, color: pal.fg2, thumb: true };
        b.part(&target, cell.inset(6.0, 6.0), picture).hover = Some((target.clone(), HoverKind::Lift));
        // On its corner, the mark that takes the picture away: a cross on a ground of its
        // own, so that it reads on any picture. It pops up when the pointer comes onto the
        // picture, and lights up under the pointer as any button does.
        let delete = Target::PictureDelete(index);
        let spot = Rect::new(cell.right() - BADGE, cell.y, BADGE, BADGE);
        let pops = Some((target.clone(), HoverKind::Pop));
        b.part(&delete, spot, Paint::Fill { color: pal.field(), radius: BADGE / 2.0 }).hover = pops.clone();
        b.button(&delete, spot, BADGE / 2.0, false, Some(clip));
        if let Some(hit) = b.last_hit() {
            hit.parent = Some(target.clone());
        }
        // The cross takes the middle half of an icon's box.
        b.part(&delete, spot, Paint::Icon { icon: Icon::Close, color: pal.fg, stroke: 2.6 }).hover = pops;
        b.end_group();
    }
    let rule = Rect::new(list.x + 8.0, list.y - scroll + own_pictures_height(s) - RULE_H + 4.0, lane - 16.0, 1.0);
    if rule.intersects(&list) {
        b.begin_group(&Target::Deco(u16::MAX), rule, Some(clip));
        b.deco(rule, Paint::Fill { color: pal.line, radius: 0.0 });
        b.end_group();
    }

    let top = list.y - scroll + own_pictures_height(s);
    for (index, icon) in Icon::FOLDER.iter().enumerate() {
        let cell = cell_at(index, top);
        if !cell.intersects(&list) {
            continue;
        }
        let target = Target::IconChoice(index);
        b.begin_group(&target, cell, Some(clip));
        b.button(&target, cell.inset(1.0, 1.0), pal.control_radius, worn.is_none() && *icon == current, Some(clip));
        b.lifting_icon(&target, cell.inset(8.0, 8.0), *icon, pal.icon, 1.6);
        b.end_group();
    }
}

/// The choice of a view. The views stand side by side, the one on show marked. Under
/// them is what sizes the entries in that view: how close its lines stand, how large
/// its icons are, how large its pictures. Last come the two things every view shows or
/// leaves out: hidden entries, and the extensions of names.
fn view_choice(b: &mut Builder, s: &AppState, views: &[MenuItem], list: Rect, cursor: Option<usize>) {
    let (pal, t) = (b.pal, s.t());
    let strip = Rect::new(list.x + 4.0, list.y, list.w - 8.0, VIEW_STRIP);
    b.part(&Target::Menu, strip, Paint::Fill { color: pal.well, radius: 8.0 });
    let cell_w = (strip.w - 4.0) / views.len().max(1) as f32;
    let cell = |index: usize| Rect::new((strip.x + 2.0 + index as f32 * cell_w).round(), strip.y + 2.0, cell_w.round(), strip.h - 4.0);
    // One mark for the view on show: it glides to the next one chosen.
    if let Some(on) = views.iter().position(|view| view.checked) {
        b.part(&Target::Menu, cell(on), Paint::Fill { color: pal.selected, radius: pal.control_radius }).glide = true;
    }
    for (index, view) in views.iter().enumerate() {
        let (target, rect) = (Target::MenuItem(index), cell(index));
        let ink = if view.checked { pal.selected_fg } else { pal.fg };
        b.button(&target, rect, pal.control_radius, cursor == Some(index), None);
        let glyph = Rect::new(rect.x + ((rect.w - 18.0) / 2.0).round(), rect.y + 8.0, 18.0, 18.0);
        b.lifting_icon(&target, glyph, view.icon, ink, 1.6);
        let name = Rect::new(rect.x + 2.0, rect.y + 30.0, rect.w - 4.0, SMALL.line());
        b.part(&target, name, Paint::Text { text: view.label.clone(), style: SMALL, color: ink, align: HAlign::Center, wrap: false });
    }

    let words = Rect::new(list.x + 10.0, strip.bottom() + VIEW_GAP, list.w - 20.0, VIEW_WORDS);
    let control = Rect::new(list.x + 4.0, words.bottom(), list.w - 8.0, VIEW_CONTROL);
    let live = Some(None);
    // What a slider is at is said beside its name, in the pixels a tile is wide.
    let sized = |b: &mut Builder, name: &str, key: RangeKey, fraction: f32, px: f32| {
        b.label(&Target::Menu, words, name, BODY, pal.fg, HAlign::Start);
        b.label(&Target::Menu, words, &format!("{px:.0} px"), SMALL, pal.fg2, HAlign::End);
        slider(b, key, fraction, control.inset(8.0, 0.0), 1.0, live);
    };
    match s.behavior.view {
        ViewMode::Icons => sized(b, t.icon_size, RangeKey::IconSize, s.behavior.icon_size.fraction(), s.behavior.icon_size.as_f32()),
        ViewMode::Mosaic => {
            // The wall is sized by its columns: the fewer there are, the larger a picture.
            let wide = flyout::layout(s, b.measure).map_or(0.0, |l| l.column_w);
            sized(b, t.picture_size, RangeKey::PictureSize, 1.0 - s.behavior.mosaic_columns.fraction(), wide);
        }
        ViewMode::List | ViewMode::Details | ViewMode::Columns => {
            b.label(&Target::Menu, words, t.density, BODY, pal.fg, HAlign::Start);
            let options = [t.density_compact, t.density_standard, t.density_comfortable];
            let selected = Density::ALL.iter().position(|density| *density == s.behavior.density);
            segmented(b, Segments { key: SegKey::Density, options: &options, selected, closed: 0 }, control, 1.0, live);
        }
    }

    let rule = Rect::new(list.x + 8.0, control.bottom() + 6.0, list.w - 16.0, 1.0);
    b.deco(rule, Paint::Fill { color: pal.line, radius: 0.0 });
    // The keys that do the same from the keyboard are written beside the words.
    let switches = [
        (SwitchKey::Hidden, t.show_hidden, s.behavior.show_hidden, Some("Ctrl+H")),
        (SwitchKey::Extensions, t.show_extensions, s.behavior.extensions, None),
    ];
    let mut y = control.bottom() + RULE_H;
    for (key, name, on, keys) in switches {
        let (target, row) = (Target::Switch(key), Rect::new(list.x, y, list.w, ITEM_H));
        y += ITEM_H;
        b.button(&target, row, pal.control_radius, false, None);
        let knob = Rect::new(row.right() - 10.0 - 40.0, row.y + ((row.h - 22.0) / 2.0).round(), 40.0, 22.0);
        let mut words_end = knob.x - 10.0;
        if let Some(keys) = keys {
            let chip = Rect::new(words_end - b.width(keys, SMALL) - 12.0, row.y + 8.0, b.width(keys, SMALL) + 12.0, row.h - 16.0);
            b.part(&target, chip, Paint::Fill { color: pal.well, radius: 5.0 });
            b.label(&target, chip, keys, SMALL, pal.fg2, HAlign::Center);
            words_end = chip.x - 8.0;
        }
        b.label(&target, Rect::new(row.x + 10.0, row.y, (words_end - row.x - 10.0).max(0.0), row.h), name, BODY, pal.fg, HAlign::Start);
        toggle(b, target, knob, on, 1.0, live);
    }
}

/// The columns the wall of pictures has with its slider `fraction` of the way along:
/// the further along, the fewer the columns and the larger the pictures.
pub fn mosaic_columns_at(fraction: f32) -> MosaicColumns {
    let span = f32::from(MosaicColumns::MAX - MosaicColumns::MIN);
    MosaicColumns::new(i64::from(MosaicColumns::MAX) - (fraction.clamp(0.0, 1.0) * span).round() as i64)
}

/// The field a Google Fonts link is put into, and a line saying what it takes.
fn font_link(b: &mut Builder, s: &AppState, list: Rect) {
    let Some(MenuKind::FontLink { typing }) = s.menu.as_ref().map(|m| &m.kind) else { return };
    let pal = b.pal;
    let field = Rect::new(list.x + 6.0, list.y + 4.0, list.w - 12.0, 28.0);
    b.set_edit(EditSlot {
        rect: field,
        text: typing.clone(),
        style: BODY,
        centered: false,
        fg: pal.fg,
        bg: pal.field(),
        border: pal.accent_fill,
        select: pal.accent_fill,
        on_select: pal.on_accent,
    });
    let hint = Rect::new(field.x + 2.0, list.y + FIELD_H + 2.0, field.w - 4.0, 2.0 * HINT_H - 4.0);
    b.part(
        &Target::Menu,
        hint,
        Paint::Text { text: s.t().font_fetch_hint.to_owned(), style: SMALL, color: pal.fg2, align: HAlign::Start, wrap: true },
    );
}

/// A round mark on a place of the picker, filled with the colour of that place.
fn knob(b: &mut Builder, target: &Target, at: Point, color: Rgba) {
    let mark = Rect::new(at.x - KNOB / 2.0, at.y - KNOB / 2.0, KNOB, KNOB);
    b.part(target, mark.inset(-1.0, -1.0), Paint::Fill { color: Rgba::BLACK.alpha(0.35), radius: KNOB / 2.0 + 1.0 });
    b.part(target, mark, Paint::Fill { color: Rgba::WHITE, radius: KNOB / 2.0 });
    b.part(target, mark.inset(2.0, 2.0), Paint::Fill { color, radius: KNOB / 2.0 - 2.0 });
}

fn color_picker(b: &mut Builder, s: &AppState, list: Rect) {
    let Some(MenuKind::Colors { hsv, typing, .. }) = s.menu.as_ref().map(|m| &m.kind) else { return };
    let pal = b.pal;
    let color = hsv.color();
    let list = list.inset(6.0, 0.0);

    // The square: from white to the hue at its fullest across, and down into black.
    let spot = Rect::new(list.x, list.y, list.w, SPOT_H);
    let full = Hsv { s: 1.0, v: 1.0, ..*hsv }.color();
    let radius = pal.control_radius;
    b.part(&Target::ColorSpot, spot, Paint::Gradient { stops: vec![(0.0, Rgba::WHITE), (1.0, full)], down: false, radius });
    b.part(
        &Target::ColorSpot,
        spot,
        Paint::Gradient { stops: vec![(0.0, Rgba::BLACK.alpha(0.0)), (1.0, Rgba::BLACK)], down: true, radius },
    );
    b.hit(Target::ColorSpot, spot, None).drag = true;
    // The mark keeps inside the square, so that at an edge it is still whole.
    let half = KNOB / 2.0 - 2.0;
    let x = (spot.x + hsv.s * spot.w).clamp(spot.x + half, spot.right() - half);
    let y = (spot.y + (1.0 - hsv.v) * spot.h).clamp(spot.y + half, spot.bottom() - half);
    knob(b, &Target::ColorSpot, Point::new(x, y), color);

    // Under it: the colour chosen, and the line of hues.
    let row = Rect::new(list.x, spot.bottom() + 12.0, list.w, HUE_ROW);
    let chosen = Rect::new(row.x, row.y, HUE_ROW, HUE_ROW);
    b.part(&Target::Menu, chosen, Paint::Fill { color, radius: HUE_ROW / 2.0 });
    b.part(&Target::Menu, chosen, Paint::Stroke { color: pal.line, radius: HUE_ROW / 2.0, width: 1.0 });
    let line = Rect::new(chosen.right() + 14.0, row.y + (HUE_ROW - HUE_LINE) / 2.0, row.right() - chosen.right() - 14.0 - half, HUE_LINE);
    b.part(&Target::ColorHue, line, Paint::Gradient { stops: hues(), down: false, radius: HUE_LINE / 2.0 });
    b.hit(Target::ColorHue, Rect { y: row.y, h: HUE_ROW, ..line }, None).drag = true;
    knob(b, &Target::ColorHue, Point::new(line.x + hsv.h / 360.0 * line.w, row.y + HUE_ROW / 2.0), full);

    // The colour in letters and figures, and the place to type one of one's own.
    let field = Rect::new(list.x, row.bottom() + 10.0, list.w, FIELD_H);
    let target = Target::ColorField;
    b.part(&target, field, Paint::Fill { color: pal.well, radius: pal.control_radius });
    b.label(&Target::Menu, Rect::new(field.x + 10.0, field.y, 34.0, field.h), "HEX", SMALL, pal.fg2, HAlign::Start);
    let text = Rect::new(field.x + 48.0, field.y, field.w - 56.0, field.h);
    match typing.as_deref() {
        Some(typed) => {
            let line = Rect::new(text.x - 6.0, text.y + 4.0, text.w + 6.0, 28.0);
            let border = if parse_color(typed).is_some() { pal.accent_fill } else { pal.danger };
            b.set_edit(EditSlot {
                rect: line,
                text: typed.to_owned(),
                style: BODY,
                centered: false,
                fg: pal.fg,
                bg: pal.field(),
                border,
                select: pal.accent_fill,
                on_select: pal.on_accent,
            });
        }
        None => {
            b.button(&target, field, pal.control_radius, false, None);
            b.label(&target, text, &color.to_hex(), BODY, pal.fg, HAlign::Start);
        }
    }
    let hint = Rect::new(field.x + 4.0, field.bottom(), field.w - 8.0, HINT_H);
    b.label(&Target::Menu, hint, s.t().icon_color_hint, SMALL, pal.fg2, HAlign::Start);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, FolderConfig};
    use crate::geom::Point;
    use crate::i18n::Lang;
    use crate::model::TabId;
    use crate::scene::Node;
    use crate::scene::testing::MonoMeasure;
    use crate::state::{Menu, MenuKind};

    fn state(folders: usize) -> AppState {
        let folders = (0..folders)
            .map(|n| FolderConfig {
                path: format!("C:\\f{n}").into(),
                title: format!("Папка {n}"),
                icon: None,
                pinned: true,
                id: None,
                picture: None,
                query: None,
            })
            .collect();
        AppState::new(Config { folders, ..Config::default() }, Size::new(1440.0, 810.0), Lang::Ru)
    }

    fn with_menu(mut s: AppState, kind: MenuKind, anchor: Anchor) -> AppState {
        s.menu = Some(Menu { kind, anchor, scroll: 0.0, cursor: None });
        s
    }

    #[test]
    fn a_picture_of_ones_own_has_a_cross_that_pops_up_under_the_pointer() {
        let mut s = state(1);
        s.pictures = vec!["0123456789abcdef.png".into()];
        let s = with_menu(s, MenuKind::Icons(IconFor::Tab(TabId(0))), Anchor::At(Point::new(300.0, 200.0)));
        let scene = build(&s, &MonoMeasure).expect("the icons").scene;
        let (picture, cross) = (Target::PictureChoice(0), Target::PictureDelete(0));

        // On the upper right corner of the picture, and on it the pointer is still on the
        // picture.
        let (cell, spot) = (scene.hit_rect(&picture), scene.hit_rect(&cross));
        let (right, top) = (spot.right() - cell.right(), spot.y - cell.y);
        assert!(right.abs() <= 1.0 && top.abs() <= 1.0 && spot.x > cell.x + cell.w / 2.0 && spot.bottom() < cell.y + cell.h / 2.0);
        assert_eq!(scene.hits.iter().find(|hit| hit.target == cross).and_then(|hit| hit.parent.clone()), Some(picture.clone()));
        assert_eq!(scene.hit_at(Point::new(spot.x + spot.w / 2.0, spot.y + spot.h / 2.0)).map(|hit| &hit.target), Some(&cross));

        // The cross and its ground come with the pointer and go with it: nothing of them is
        // painted before, and neither changes its colour under the pointer.
        let parts: Vec<_> = scene.nodes.iter().filter(|node| node.key.target == cross).collect();
        let pops = |node: &Node| node.hover == Some((picture.clone(), HoverKind::Pop));
        let crosses: Vec<_> = parts.iter().filter(|node| matches!(node.paint, Paint::Icon { icon: Icon::Close, .. })).collect();
        assert!(crosses.len() == 1 && pops(crosses[0]), "one cross, of one colour");
        assert!(parts.iter().any(|node| matches!(node.paint, Paint::Fill { .. }) && pops(node)), "on a ground of its own");
        assert!(parts.iter().all(|node| node.hover.is_some()), "no fill and no frame until the pointer is there");
        assert!(!parts.iter().any(|node| matches!(node.paint, Paint::Stroke { .. })), "an icon is never put in a frame");
    }

    #[test]
    fn the_colour_picker_is_a_square_a_line_of_hues_and_the_colour_in_letters() {
        let orange = Hsv::of(Rgba::rgb(255, 128, 0));
        let kind = MenuKind::Colors { what: crate::state::ColorFor::Accent, hsv: orange, typing: None };
        let frame = build(&with_menu(state(1), kind, Anchor::At(Point::new(300.0, 200.0))), &MonoMeasure).expect("a picker");
        let scene = frame.scene;
        assert!(scene.has_text("#FF8000") && scene.has_text("HEX") && scene.has_text("Акцент"));
        let (spot, hue) = (scene.hit_rect(&Target::ColorSpot), scene.hit_rect(&Target::ColorHue));
        assert!(scene.hits.iter().filter(|hit| hit.drag).count() == 2, "both answer to being held");
        assert!(spot.h > 100.0 && hue.w > hue.h && hue.y >= spot.bottom(), "the line of hues lies under the square");
        // The square runs from white to the hue at its fullest.
        let across = scene.nodes.iter().find_map(|n| match &n.paint {
            Paint::Gradient { stops, down: false, .. } if stops.len() == 2 => Some((stops[0].1, stops[1].1)),
            _ => None,
        });
        assert_eq!(across, Some((Rgba::WHITE, Hsv { s: 1.0, v: 1.0, ..orange }.color())));
        assert!(spot.right() <= frame.rect.w && scene.hit_rect(&Target::ColorField).bottom() <= frame.rect.h);
    }

    #[test]
    fn no_menu_no_window() {
        assert!(build(&state(2), &MonoMeasure).is_none());
    }

    #[test]
    fn a_menu_opens_at_the_pointer() {
        let s = with_menu(state(2), MenuKind::Panel, Anchor::At(Point::new(300.0, 20.0)));
        let frame = build(&s, &MonoMeasure).expect("menu");
        assert_eq!((frame.rect.x, frame.rect.y, frame.rect.w), (300.0, 20.0, WIDTH));
        assert!(frame.scene.has_text("Автоскрытие панели"));
        assert!(frame.scene.has_hit(&Target::MenuItem(0)));
    }

    #[test]
    fn a_menu_never_leaves_the_screen() {
        let s = with_menu(state(2), MenuKind::Panel, Anchor::At(Point::new(1435.0, 805.0)));
        let rect = build(&s, &MonoMeasure).expect("menu").rect;
        assert!(rect.right() <= 1440.0 - EDGE && rect.bottom() <= 810.0 - EDGE);
    }

    #[test]
    fn a_menu_opened_from_a_button_hangs_under_it() {
        let button = Rect::new(1300.0, 2.0, 44.0, 44.0);
        let s = with_menu(state(3), MenuKind::AllFolders, Anchor::Under(button));
        let frame = build(&s, &MonoMeasure).expect("menu");
        assert_eq!(frame.rect.y, button.bottom() + EDGE);
        assert!(frame.rect.right() <= 1440.0 - EDGE, "pulled back from the right edge");
        assert!(frame.scene.has_text("Все папки") && frame.scene.has_text("Папка 2"));
    }

    #[test]
    fn unavailable_items_are_shown_but_cannot_be_clicked() {
        let s = with_menu(state(2), MenuKind::Tab(TabId(0)), Anchor::At(Point::new(10.0, 10.0)));
        let scene = build(&s, &MonoMeasure).expect("menu").scene;
        assert!(scene.has_text("Сдвинуть влево"));
        let index = |label: &str| menu_items(&s).iter().position(|item| item.label == label).expect("in the menu");
        assert!(!scene.has_hit(&Target::MenuItem(index("Сдвинуть влево"))), "the first folder cannot move further left");
        assert!(scene.has_hit(&Target::MenuItem(index("Сдвинуть вправо"))));
    }

    #[test]
    fn a_long_menu_scrolls_instead_of_growing() {
        let s = with_menu(state(40), MenuKind::AllFolders, Anchor::At(Point::new(10.0, 10.0)));
        let frame = build(&s, &MonoMeasure).expect("menu");
        assert_eq!(frame.rect.h, MAX_H);
        assert!(frame.scene.scroll.max > 0.0);
        assert!(!frame.scene.has_hit(&Target::MenuItem(39)), "items outside the viewport are not built");
    }
}
