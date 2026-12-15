//! The panel: a strip of folders along one screen edge.

use crate::color::Rgba;
use crate::config::{Align, Position, Shape};
use crate::geom::Rect;
use crate::i18n::Lang;
use crate::icons::Icon;
use crate::model::{Folder, TabId};
use crate::scene::{Builder, DropInto, EditSlot, Enter, HAlign, HoverKind, Paint, SMALL, ScrollInfo, TextMeasure, TextStyle, Weight};
use crate::state::{AppState, Surface};
use crate::target::Target;
use crate::view::{Frame, Slot};

/// Padding at both ends of the bar, along its length.
/// How strongly the accent lies on a folder that files are held over.
const DROP_FILL: f32 = 0.3;
const END_PAD: f32 = 8.0;
/// Space between the strip and the buttons beside it.
const ITEM_GAP: f32 = 8.0;
const TAB_GAP: f32 = 4.0;
const TAB_PAD: f32 = 12.0;
/// The least room the name of a folder being renamed is given.
const RENAME_FIELD: f32 = 150.0;
const BUTTON: f32 = 44.0;
const ARROW: f32 = 28.0;
/// A separator rule and the gap after it, in stretched mode.
const SEPARATOR: f32 = 5.0;
const SIDE_WIDTH_WITH_NAMES: f32 = 176.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabBox {
    pub id: TabId,
    /// Offset along the strip, before scrolling.
    pub start: f32,
    pub len: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelLayout {
    /// The panel window on screen: from the screen edge through the bar.
    pub window: Rect,
    /// The bar inside the window.
    pub bar: Rect,
    pub vertical: bool,
    /// Viewport of the folder strip inside the window.
    pub strip: Rect,
    pub tabs: Vec<TabBox>,
    pub scroll: ScrollInfo,
    pub prev: Option<Rect>,
    pub next: Option<Rect>,
    pub list: Option<Rect>,
    pub gear: Option<Rect>,
    pub show_names: bool,
    pub show_counts: bool,
    pub icon: f32,
    pub text: TextStyle,
    /// Margin between a tab button and the bar edges across its length.
    inset: f32,
    stretch: bool,
}

impl PanelLayout {
    fn along(&self, start: f32, len: f32, inset: f32) -> Rect {
        if self.vertical {
            Rect::new(self.bar.x + inset, start, self.bar.w - 2.0 * inset, len)
        } else {
            Rect::new(start, self.bar.y + inset, len, self.bar.h - 2.0 * inset)
        }
    }

    fn strip_start(&self) -> f32 {
        if self.vertical { self.strip.y } else { self.strip.x }
    }

    /// The tab's button inside the window, at the given scroll offset.
    pub fn tab_rect(&self, id: TabId, scroll: f32) -> Option<Rect> {
        let (index, tab) = self.tabs.iter().enumerate().find(|(_, t)| t.id == id)?;
        let lead = if self.stretch && index > 0 { SEPARATOR } else { 0.0 };
        Some(self.along(self.strip_start() + tab.start - scroll + lead, tab.len - lead, self.inset))
    }

    pub fn clamped_scroll(&self, scroll: f32) -> f32 {
        scroll.clamp(0.0, self.scroll.max)
    }
}

fn count_label(folder: &Folder, lang: Lang) -> Option<String> {
    // What a kept search will find is not known before it is opened.
    folder.count.filter(|_| folder.query.is_none()).map(|n| lang.objects(n))
}

/// The folder's name as the panel writes it: whole, or cut to the length the user
/// allows, with an ellipsis for the rest.
pub fn shown_title(s: &AppState, folder: &Folder) -> String {
    let limit = usize::from(s.behavior.name_limit.get());
    if !s.behavior.shorten || folder.title.chars().count() <= limit {
        return folder.title.clone();
    }
    let kept: String = folder.title.chars().take(limit).collect();
    format!("{}…", kept.trim_end())
}

pub fn is_shortened(s: &AppState, folder: &Folder) -> bool {
    s.behavior.shorten && folder.title.chars().count() > usize::from(s.behavior.name_limit.get())
}

/// Whether the folder's whole name can be read on the panel: names are on, this one
/// is not cut to the length the user allows, and its tab is wide enough for it. A
/// crowded panel that cannot scroll gives each tab less room than its name needs.
pub fn shows_whole_name(s: &AppState, measure: &dyn TextMeasure, folder: &Folder) -> bool {
    let l = layout(s, measure);
    if !l.show_names || is_shortened(s, folder) {
        return false;
    }
    let Some(rect) = l.tab_rect(folder.id, 0.0) else { return true };
    let count = count_label(folder, s.lang()).filter(|_| l.show_counts);
    let count_w = count.map_or(0.0, |label| ITEM_GAP + measure.measure(&label, SMALL, None).w.ceil());
    let needed = l.icon + ITEM_GAP + measure.measure(&folder.title, l.text, None).w.ceil() + count_w;
    needed <= (rect.w - 2.0 * TAB_PAD).max(l.icon) + 0.5
}

/// The stretch of the panel's window, along the axis folders are dragged on, that
/// the folders lie in.
pub fn strip_span(s: &AppState, measure: &dyn TextMeasure) -> (f32, f32) {
    let l = layout(s, measure);
    if l.vertical { (l.strip.y, l.strip.bottom()) } else { (l.strip.x, l.strip.right()) }
}

/// Where each folder sits along the panel, in the panel window's coordinates.
pub fn slots(s: &AppState, measure: &dyn TextMeasure) -> Vec<Slot> {
    let l = layout(s, measure);
    let scroll = l.clamped_scroll(s.strip_scroll);
    let slot = |tab: &TabBox| {
        let rect = l.tab_rect(tab.id, scroll)?;
        Some(if l.vertical { Slot { id: tab.id, start: rect.y, len: rect.h } } else { Slot { id: tab.id, start: rect.x, len: rect.w } })
    };
    l.tabs.iter().filter_map(slot).collect()
}

pub fn layout(s: &AppState, measure: &dyn TextMeasure) -> PanelLayout {
    let (look, behavior) = (&s.look, &s.behavior);
    let lang = s.lang();
    let vertical = look.position.is_vertical();
    let bar_h = look.bar_height.as_f32();
    let gap = if look.shape == Shape::Island { look.gap.as_f32() } else { 0.0 };
    let pinned: Vec<&Folder> = s.on_panel().collect();
    let n = pinned.len();
    let scrollable = behavior.wheel || behavior.arrows;

    let thickness = if vertical && behavior.names { bar_h.max(SIDE_WIDTH_WITH_NAMES) } else { bar_h };
    let (window, bar) = match look.position {
        Position::Top => (Rect::new(0.0, 0.0, s.screen.w, gap + bar_h), Rect::new(gap, gap, s.screen.w - 2.0 * gap, bar_h)),
        Position::Left | Position::Right => {
            // A side panel stops above the Windows taskbar when that one is always visible.
            let height = s.screen.h - s.taskbar;
            let x = if look.position == Position::Left { 0.0 } else { s.screen.w - gap - thickness };
            let bar_x = if look.position == Position::Left { gap } else { 0.0 };
            (Rect::new(x, 0.0, gap + thickness, height), Rect::new(bar_x, gap, thickness, height - 2.0 * gap))
        }
    };

    let text = TextStyle::new((11.0 + bar_h / 24.0).round(), Weight::Medium);
    let icon = (bar_h * 0.42).round();
    let show_names = behavior.names && (vertical || scrollable || n <= 10);

    // Natural size of each tab along the strip, with the room its count takes or without.
    let natural_for = |counts: bool| -> Vec<f32> {
        let size = |(index, folder): (usize, &&Folder)| {
            if vertical {
                return if behavior.stretch { 36.0 } else { BUTTON };
            }
            let name = if show_names { ITEM_GAP + measure.measure(&shown_title(s, folder), text, None).w.ceil() } else { 0.0 };
            // A folder being renamed makes room for the field its name is typed into.
            let name = match s.tab_rename.as_ref().filter(|rename| rename.tab == folder.id) {
                Some(rename) => (ITEM_GAP + measure.measure(&rename.value, text, None).w.ceil() + 24.0).max(RENAME_FIELD),
                None => name,
            };
            let count = match count_label(folder, lang) {
                Some(label) if counts => ITEM_GAP + measure.measure(&label, SMALL, None).w.ceil(),
                _ => 0.0,
            };
            let lead = if behavior.stretch && index > 0 { SEPARATOR } else { 0.0 };
            lead + 2.0 * TAB_PAD + icon + name + count
        };
        pinned.iter().enumerate().map(size).collect()
    };
    let gaps = TAB_GAP * n.saturating_sub(1) as f32;
    // Counts are said only where every folder has room for its own beside its name:
    // nothing is cut short and nothing begins to scroll on their account. The room is
    // what the buttons at the ends leave; the list of all folders is there for a crowd.
    let show_counts = behavior.counts && !vertical && show_names && {
        let buttons = u8::from(behavior.gear) + u8::from(behavior.list && n > 8);
        let ends = 2.0 * END_PAD + f32::from(buttons) * (BUTTON + ITEM_GAP);
        let with = natural_for(true);
        let widest = with.iter().copied().fold(0.0, f32::max);
        let needed = if behavior.stretch { widest * n as f32 } else { with.iter().sum() };
        needed + gaps <= bar.w - ends + 0.5
    };
    let mut out = PanelLayout {
        window,
        bar,
        vertical,
        strip: Rect::default(),
        tabs: Vec::new(),
        scroll: ScrollInfo::default(),
        prev: None,
        next: None,
        list: None,
        gear: None,
        show_names,
        show_counts,
        icon,
        text,
        inset: if vertical { 4.0 } else { 2.0 },
        stretch: behavior.stretch,
    };

    let natural = natural_for(show_counts);
    // On a panel that scrolls, folders of one size are as wide as the widest of them
    // needs: every name gets the room the user allowed it, and none is cut by its tab.
    let basis = natural.iter().copied().fold(if vertical { 44.0 } else { 52.0 }, f32::max);
    let lens_for = |avail: f32| -> Vec<f32> {
        if n == 0 {
            Vec::new()
        } else if behavior.stretch {
            let share = (avail - gaps) / n as f32;
            vec![if scrollable { share.max(basis) } else { share.max(0.0) }; n]
        } else {
            let total: f32 = natural.iter().sum::<f32>() + gaps;
            let squeeze = if !scrollable && total > avail { ((avail - gaps) / (total - gaps)).max(0.0) } else { 1.0 };
            natural.iter().map(|len| len * squeeze).collect()
        }
    };
    let content = |avail: f32| lens_for(avail).iter().sum::<f32>() + gaps;

    // Fixed buttons claim their places from the ends inwards; what is left is the strip.
    let (mut start, mut end) = if vertical { (bar.y + END_PAD, bar.bottom() - END_PAD) } else { (bar.x + END_PAD, bar.right() - END_PAD) };
    let inset = out.inset;
    if behavior.gear {
        end -= BUTTON;
        out.gear = Some(out.along(end, BUTTON, inset));
        end -= ITEM_GAP;
    }
    let overflows = |avail: f32| n > 0 && content(avail) > avail + 0.5;
    if behavior.list && n > 1 && (overflows(end - start) || n > 8) {
        end -= BUTTON;
        out.list = Some(out.along(end, BUTTON, inset));
        end -= ITEM_GAP;
    }
    if behavior.arrows && overflows(end - start) {
        out.prev = Some(out.along(start, ARROW, inset));
        start += ARROW + ITEM_GAP;
        end -= ARROW;
        out.next = Some(out.along(end, ARROW, inset));
        end -= ITEM_GAP;
    }

    let avail = (end - start).max(0.0);
    let lens = lens_for(avail);
    let total = lens.iter().sum::<f32>() + gaps;
    // Folders that do not fill the panel gather at its start, its middle or its end.
    let spare = if behavior.stretch { 0.0 } else { (avail - total).max(0.0) };
    let mut at = match behavior.align {
        Align::Left => 0.0,
        Align::Center => (spare / 2.0).floor(),
        Align::Right => spare.floor(),
    };
    for (folder, len) in pinned.iter().zip(lens) {
        out.tabs.push(TabBox { id: folder.id, start: at, len });
        at += len + TAB_GAP;
    }
    out.strip = out.along(start, avail, 0.0);
    out.scroll = ScrollInfo { max: (total - avail).max(0.0), page: avail };
    out
}

pub fn build(s: &AppState, measure: &dyn TextMeasure) -> Frame {
    let pal = s.palette();
    let l = layout(s, measure);
    let mut b = Builder::new(l.window.size(), &pal, measure);
    let island = s.look.shape == Shape::Island;

    let radius = if island { pal.radius + 2.0 } else { 0.0 };
    b.deco(l.bar, Paint::Glass { tint: pal.tint.alpha(pal.bar_alpha), blur: pal.blur, radius, light: pal.light });
    let edge = Rgba::WHITE.alpha(0.1);
    if island {
        b.deco(l.bar, Paint::Stroke { color: edge, radius, width: 1.0 });
    } else {
        // A hairline on the side facing the desktop, where the bar ends.
        let line = match s.look.position {
            Position::Top => Rect::new(l.bar.x, l.bar.bottom() - 1.0, l.bar.w, 1.0),
            Position::Left => Rect::new(l.bar.right() - 1.0, l.bar.y, 1.0, l.bar.h),
            Position::Right => Rect::new(l.bar.x, l.bar.y, 1.0, l.bar.h),
        };
        b.deco(line, Paint::Fill { color: edge, radius: 0.0 });
    }
    b.hit(Target::Panel, l.bar, None);
    // Files let go on the panel's own ground are put on the panel; over a folder they
    // go into it instead. A panel that is out of view takes nothing in: what is held
    // at the edge of the screen brings it out first.
    let takes_files = s.panel_shown() && s.takes_drops();
    if takes_files {
        b.drop_spot(&Target::Panel, l.bar, None, DropInto::Panel);
    }
    if s.dropping_on(Surface::Panel) == Some(&Target::Panel) {
        // The bar lights up along its edge: this is where they would land.
        let lit = Paint::Stroke { color: pal.accent_fill, radius: (radius - 1.0).max(0.0), width: 2.0 };
        b.begin_group(&Target::Panel, l.bar, None).enter = Some(Enter::Fade);
        b.part(&Target::Panel, l.bar.inset(1.0, 1.0), lit);
        b.end_group();
    }

    let scroll = l.clamped_scroll(s.strip_scroll);
    let (back, forward) = if l.vertical { (Icon::Up, Icon::DownArrow) } else { (Icon::Left, Icon::Right) };
    if let (Some(prev), Some(next)) = (l.prev, l.next) {
        side_button(&mut b, Target::StripPrev, prev, back, 16.0, scroll > 1.0);
        side_button(&mut b, Target::StripNext, next, forward, 16.0, scroll < l.scroll.max - 1.0);
    }
    if let Some(rect) = l.list {
        side_button(&mut b, Target::ListAll, rect, Icon::List, 18.0, true);
    }
    if let Some(rect) = l.gear {
        side_button(&mut b, Target::Gear, rect, Icon::Tune, 18.0, true);
    }

    if l.tabs.is_empty() {
        empty_state(&mut b, s, &l);
    } else {
        let clip = b.clip(l.strip);
        let carried = s.drag.filter(|d| d.place == Surface::Panel);
        // The folder in hand is drawn last, so that it passes over the others.
        let in_hand = |folder: &&Folder| carried.is_some_and(|d| d.id == folder.id);
        let resting = s.on_panel().enumerate().filter(|(_, folder)| !in_hand(folder));
        let lifted = s.on_panel().enumerate().filter(|(_, folder)| in_hand(folder));
        for (index, folder) in resting.chain(lifted) {
            let Some(slot) = l.tab_rect(folder.id, scroll) else { continue };
            // The folder in hand follows the pointer; the others keep to their slots.
            let rect = match carried.filter(|d| d.id == folder.id) {
                Some(drag) if l.vertical => Rect { y: (drag.at - drag.grab).clamp(l.strip.y, l.strip.bottom() - slot.h), ..slot },
                Some(drag) => Rect { x: (drag.at - drag.grab).clamp(l.strip.x, l.strip.right() - slot.w), ..slot },
                None => slot,
            };
            if !rect.intersects(&l.strip) {
                continue;
            }
            if s.behavior.stretch && index > 0 && carried.is_none() {
                let rule = if l.vertical {
                    Rect::new(rect.x + (rect.w - 20.0) / 2.0, rect.y - SEPARATOR, 20.0, 1.0)
                } else {
                    Rect::new(rect.x - SEPARATOR, rect.y + (rect.h - 20.0) / 2.0, 1.0, 20.0)
                };
                // In a group of its own, so that it clips to the strip like the tabs do.
                b.begin_group(&Target::Tab(folder.id), rule, Some(clip));
                b.part(&Target::Tab(folder.id), rule, Paint::Fill { color: pal.line, radius: 0.0 });
                b.end_group();
            }
            tab(&mut b, s, &l, folder, rect, clip);
        }
    }
    Frame { rect: l.window, scene: b.finish() }
}

fn side_button(b: &mut Builder, target: Target, rect: Rect, icon: Icon, size: f32, enabled: bool) {
    let (fg, radius) = (b.pal.fg, b.pal.control_radius);
    let glyph = Rect::new(rect.x + (rect.w - size) / 2.0, rect.y + (rect.h - size) / 2.0, size, size);
    if enabled {
        b.button(&target, rect, radius, false, None);
        b.lifting_icon(&target, glyph, icon, fg, 1.8);
    } else {
        b.part(&target, glyph, Paint::Icon { icon, color: fg, stroke: 1.8 }).opacity = 0.4;
    }
}

/// What a folder wears: a picture of the user's own, or its icon.
pub fn folder_glyph(s: &AppState, folder: &Folder, color: Rgba) -> Paint {
    match &folder.picture {
        Some(name) => Paint::FileIcon { path: s.picture_path(name), fallback: folder.icon, color, thumb: true },
        None => Paint::Icon { icon: folder.icon, color, stroke: 1.6 },
    }
}

fn tab(b: &mut Builder, s: &AppState, l: &PanelLayout, folder: &Folder, rect: Rect, clip: usize) {
    let pal = b.pal;
    let target = Target::Tab(folder.id);
    let open = s.open.as_ref().is_some_and(|o| o.tab == folder.id);
    let editing = s.tab_rename.as_ref().filter(|r| r.tab == folder.id);
    let count = count_label(folder, s.lang()).filter(|_| l.show_counts);
    let in_hand = s.drag.is_some_and(|d| d.place == Surface::Panel && d.id == folder.id);

    // Icon, name and count sit as one centred run; a side panel with names starts at the left.
    let title = shown_title(s, folder);
    let name_w = if l.show_names { ITEM_GAP + b.width(&title, l.text) } else { 0.0 };
    let count_w = count.as_ref().map_or(0.0, |c| ITEM_GAP + b.width(c, SMALL));
    let room = (rect.w - 2.0 * TAB_PAD).max(l.icon);
    let run = (l.icon + name_w + count_w).min(room);
    // The field a name is typed into starts right after the icon, at the tab's own edge.
    let left = if editing.is_some() || (l.vertical && l.show_names) { rect.x + TAB_PAD } else { rect.x + ((rect.w - run) / 2.0).round() };
    let glyph = Rect::new(left, rect.y + ((rect.h - l.icon) / 2.0).round(), l.icon, l.icon);
    let name = Rect::new(left + l.icon + ITEM_GAP, rect.y, (run - l.icon - ITEM_GAP - count_w).max(0.0), rect.h);

    // A folder that changes its place glides there; the one in hand moves with the hand.
    b.begin_group(&target, rect, Some(clip)).glide = !in_hand;
    if let Some(rename) = editing {
        b.part(&target, rect, Paint::Fill { color: pal.well, radius: 6.0 });
        b.part(&target, glyph, folder_glyph(s, folder, pal.icon));
        let field_w = (rect.right() - TAB_PAD - name.x).max(RENAME_FIELD - 16.0);
        let field = Rect::new(name.x - 8.0, rect.y + ((rect.h - 28.0) / 2.0).round(), field_w + 8.0, 28.0);
        let slot = EditSlot {
            rect: field,
            text: rename.value.clone(),
            style: l.text,
            centered: false,
            fg: pal.fg,
            bg: pal.field(),
            border: pal.accent_fill,
            select: pal.accent_fill,
            on_select: pal.on_accent,
        };
        b.set_edit(slot);
        b.end_group();
        return;
    }

    if in_hand {
        // Lifted off the panel: a chip of the panel's own colour with a lit edge.
        b.part(&target, rect, Paint::Fill { color: pal.solid.alpha(0.96), radius: pal.control_radius });
        b.part(&target, rect, Paint::Stroke { color: pal.accent_fill, radius: pal.control_radius, width: 1.5 });
    }
    if s.panel_shown() && s.takes_drops() && !folder.missing && s.takes(&folder.path) {
        b.drop_spot(&target, rect, Some(clip), DropInto::Dir(folder.path.clone()));
    }
    if s.dropping_on(Surface::Panel) == Some(&target) {
        // Files are held over it: letting go puts them in this folder.
        b.part(&target, rect, Paint::Fill { color: pal.accent_fill.alpha(DROP_FILL), radius: pal.control_radius });
        b.part(&target, rect.inset(1.0, 1.0), Paint::Stroke { color: pal.accent_fill, radius: pal.control_radius, width: 1.5 });
    }
    b.button(&target, rect, pal.control_radius, open && !in_hand, Some(clip));
    if let Some(hit) = b.last_hit() {
        hit.grab = s.behavior.drag_reorder && l.tabs.len() > 1;
    }
    // What a folder is made of glides to its new place inside it when the folder
    // changes size: going from compact to the whole panel is a movement, not a jump.
    let icon = b.part(&target, glyph, folder_glyph(s, folder, pal.icon));
    (icon.hover, icon.glide) = (Some((target.clone(), HoverKind::Lift)), true);
    if l.show_names {
        b.label(&target, name, &title, l.text, pal.fg, HAlign::Start).glide = true;
    }
    if let Some(count) = count {
        let at = Rect::new(name.right() + ITEM_GAP, rect.y, count_w - ITEM_GAP, rect.h);
        b.label(&target, at, &count, SMALL, pal.fg.alpha(0.75), HAlign::Start);
    }
    b.end_group();

    if open {
        let mark = if l.vertical {
            let x = if s.look.position == Position::Right { rect.right() - 5.0 } else { rect.x + 2.0 };
            Rect::new(x, rect.y + (rect.h - 16.0) / 2.0, 3.0, 16.0)
        } else {
            Rect::new(rect.x + (rect.w - 16.0) / 2.0, rect.bottom() - 5.0, 16.0, 3.0)
        };
        // One mark for whichever folder is open: it glides from the last one to this.
        let group = b.begin_group(&Target::OpenMark, mark, Some(clip));
        group.enter = Some(if l.vertical { Enter::GrowY } else { Enter::GrowX });
        group.glide = true;
        b.part(&Target::OpenMark, mark, Paint::Fill { color: pal.accent_fill, radius: 2.0 });
        b.end_group();
    }
}

fn empty_state(b: &mut Builder, s: &AppState, l: &PanelLayout) {
    let pal = b.pal;
    let wide = !l.vertical || l.show_names;
    let (hint, action) = (s.t().no_folders, s.t().add_folder_short);
    let strong = TextStyle::new(13.0, Weight::Semibold);
    let (hint_w, action_w) = (b.width(hint, l.text), b.width(action, strong));
    let add = Target::AddFolder;
    if l.vertical {
        let x = l.strip.x + 4.0;
        let w = l.strip.w - 8.0;
        let mut y = l.strip.y + ((l.strip.h - 110.0) / 2.0).max(0.0);
        b.deco(Rect::new(x + (w - 20.0) / 2.0, y, 20.0, 20.0), Paint::Icon { icon: Icon::Dir, color: pal.fg2, stroke: 1.6 });
        y += 30.0;
        if wide {
            b.deco(
                Rect::new(x, y, w, 20.0),
                Paint::Text { text: hint.into(), style: l.text, color: pal.fg2, align: HAlign::Center, wrap: false },
            );
            y += 30.0;
        }
        let button = Rect::new(x, y, w, 40.0);
        b.button(&add, button, pal.control_radius, false, None);
        if wide {
            b.label(&add, button, action, strong, pal.accent, HAlign::Center);
        } else {
            b.lifting_icon(&add, Rect::new(x + (w - 16.0) / 2.0, y + 12.0, 16.0, 16.0), Icon::Plus, pal.accent, 2.0);
        }
        return;
    }
    let button_w = 10.0 + 16.0 + 6.0 + action_w + 10.0;
    let run = 20.0 + 10.0 + hint_w + 10.0 + button_w;
    let mut x = l.strip.x + ((l.strip.w - run) / 2.0).max(0.0);
    let mid = |h: f32| l.strip.y + ((l.strip.h - h) / 2.0).round();
    b.deco(Rect::new(x, mid(20.0), 20.0, 20.0), Paint::Icon { icon: Icon::Dir, color: pal.fg2, stroke: 1.6 });
    x += 30.0;
    b.deco(
        Rect::new(x, mid(20.0), hint_w, 20.0),
        Paint::Text { text: hint.into(), style: l.text, color: pal.fg2, align: HAlign::Start, wrap: false },
    );
    x += hint_w + 10.0;
    let button = Rect::new(x, mid(40.0), button_w, 40.0);
    b.button(&add, button, pal.control_radius, false, None);
    b.lifting_icon(&add, Rect::new(x + 10.0, mid(16.0), 16.0, 16.0), Icon::Plus, pal.accent, 2.0);
    b.label(&add, Rect::new(x + 32.0, button.y, action_w, button.h), action, strong, pal.accent, HAlign::Start);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, FolderConfig};
    use crate::geom::Size;
    use crate::scene::testing::MonoMeasure;

    fn state(folders: usize) -> AppState {
        let cfg = Config {
            folders: (0..folders)
                .map(|n| FolderConfig {
                    path: format!("C:\\f{n}").into(),
                    title: format!("Папка {n}"),
                    icon: None,
                    pinned: true,
                    id: None,
                    picture: None,
                    query: None,
                })
                .collect(),
            ..Config::default()
        };
        AppState::new(cfg, Size::new(1440.0, 810.0), Lang::Ru)
    }

    #[test]
    fn a_top_bar_spans_the_screen_at_the_configured_height() {
        let l = layout(&state(3), &MonoMeasure);
        assert_eq!(l.window, Rect::new(0.0, 0.0, 1440.0, 48.0));
        assert_eq!(l.bar, l.window);
        assert!(!l.vertical);
    }

    #[test]
    fn an_island_floats_inset_by_the_gap() {
        let mut s = state(3);
        s.look.shape = Shape::Island;
        let l = layout(&s, &MonoMeasure);
        assert_eq!(l.bar, Rect::new(12.0, 12.0, 1416.0, 48.0));
        assert_eq!(l.window.h, 60.0, "the window reaches the screen edge so the pointer cannot fall through the gap");
    }

    #[test]
    fn compact_tabs_take_their_natural_width_in_order() {
        let l = layout(&state(3), &MonoMeasure);
        assert_eq!(l.tabs.len(), 3);
        assert_eq!(l.tabs[0].start, 0.0);
        assert!(l.tabs[1].start > l.tabs[0].start + l.tabs[0].len);
        assert_eq!(l.scroll.max, 0.0);
        assert!(l.prev.is_none() && l.list.is_none() && l.gear.is_some());
    }

    #[test]
    fn how_many_items_a_folder_holds_is_said_on_a_roomy_panel_unless_that_is_switched_off() {
        let mut s = state(3);
        s.behavior.stretch = true;
        s.folders[0].count = Some(25);
        assert!(build(&s, &MonoMeasure).scene.has_text(&Lang::Ru.objects(25)));
        s.behavior.counts = false;
        assert!(!build(&s, &MonoMeasure).scene.has_text(&Lang::Ru.objects(25)));
    }

    #[test]
    fn counts_are_said_wherever_every_folder_has_room_for_its_own_stretched_or_not() {
        let counted = |folders: usize, stretch: bool, counts: bool| {
            let mut s = state(folders);
            (s.behavior.stretch, s.behavior.counts) = (stretch, counts);
            for (n, folder) in s.folders.iter_mut().enumerate() {
                folder.count = Some(10 + n);
            }
            s
        };
        // Folders that keep their own width say it as stretched ones do.
        let s = counted(4, false, true);
        let scene = build(&s, &MonoMeasure).scene;
        assert!(scene.has_text(&Lang::Ru.objects(10)) && scene.has_text(&Lang::Ru.objects(13)));

        for stretch in [false, true] {
            let mut said = Vec::new();
            for folders in 1..=30 {
                let s = counted(folders, stretch, true);
                let l = layout(&s, &MonoMeasure);
                said.push(l.show_counts);
                if l.show_counts {
                    // Nothing scrolls and no name is cut short on their account.
                    assert!(l.scroll.max == 0.0 && l.prev.is_none(), "{folders} folders, stretched: {stretch}");
                    assert!(s.folders.iter().all(|folder| shows_whole_name(&s, &MonoMeasure, folder)), "{folders}, {stretch}");
                } else {
                    // Counts that are not said take no room either.
                    let without = layout(&counted(folders, stretch, false), &MonoMeasure);
                    assert_eq!(l.tabs, without.tabs, "{folders} folders, stretched: {stretch}");
                }
            }
            assert!(said[..4].iter().all(|said| *said), "a few folders have the room, stretched: {stretch}");
            assert!(!said[29], "a crowd of them has not, stretched: {stretch}");
        }

        // A panel at the side has no room for them at all.
        let mut side = counted(3, false, true);
        side.look.position = Position::Left;
        assert!(!layout(&side, &MonoMeasure).show_counts);
    }

    #[test]
    fn stretched_tabs_share_the_whole_strip_equally() {
        let mut s = state(4);
        s.behavior.stretch = true;
        let l = layout(&s, &MonoMeasure);
        let first = l.tabs[0].len;
        assert!(l.tabs.iter().all(|t| (t.len - first).abs() < 0.01));
        let last = l.tabs[3];
        assert!((last.start + last.len - l.strip.w).abs() < 0.01, "the last tab ends where the strip ends");
    }

    #[test]
    fn too_many_folders_bring_arrows_the_list_and_a_scroll_range() {
        let l = layout(&state(30), &MonoMeasure);
        assert!(l.prev.is_some() && l.next.is_some() && l.list.is_some());
        assert!(l.scroll.max > 0.0);
        assert!(l.strip.w < 1440.0 - 2.0 * (ARROW + BUTTON));
    }

    #[test]
    fn the_list_button_appears_past_eight_folders_even_without_overflow() {
        let mut s = state(9);
        s.behavior.names = false;
        let l = layout(&s, &MonoMeasure);
        assert_eq!(l.scroll.max, 0.0);
        assert!(l.list.is_some());
        s.behavior.list = false;
        assert!(layout(&s, &MonoMeasure).list.is_none());
    }

    #[test]
    fn centred_tabs_leave_equal_space_on_both_sides() {
        let mut s = state(2);
        s.behavior.align = Align::Center;
        let l = layout(&s, &MonoMeasure);
        let left = l.tabs[0].start;
        let right = l.strip.w - (l.tabs[1].start + l.tabs[1].len);
        assert!(left > 100.0 && (left - right).abs() <= 1.0);
    }

    #[test]
    fn a_side_panel_is_a_column_wide_enough_for_names() {
        let mut s = state(3);
        s.look.position = Position::Right;
        let l = layout(&s, &MonoMeasure);
        assert!(l.vertical);
        assert_eq!(l.window, Rect::new(1440.0 - 176.0, 0.0, 176.0, 810.0));
        assert_eq!(l.tabs[1].start - l.tabs[0].start, 48.0);
        s.behavior.names = false;
        assert_eq!(layout(&s, &MonoMeasure).window.w, 48.0);
    }

    #[test]
    fn the_open_folder_is_marked_and_every_folder_is_clickable() {
        let mut s = state(3);
        let scene = build(&s, &MonoMeasure).scene;
        let marks = |scene: &crate::scene::Scene| scene.groups.iter().filter(|g| g.enter == Some(Enter::GrowX)).count();
        assert_eq!(marks(&scene), 0);
        for folder in s.pinned() {
            assert!(scene.has_hit(&Target::Tab(folder.id)));
        }
        assert!(scene.has_text("Папка 1"));

        s.open = Some(crate::state::OpenFolder {
            total: 0,
            tab: TabId(1),
            rel: vec![],
            listing: crate::state::Listing::Loading,
            scroll: 0.0,
            rename: None,
            ask: None,
            dying: Vec::new(),
            selected: Vec::new(),
            anchor: None,
            sizing: Default::default(),
            panes: Vec::new(),
            over_pane: None,
            groups: Vec::new(),
            flash: None,
            search: None,
            expected: 0,
            cursor: None,
            pending_cursor: None,
            pending_rename: None,
            generation: 1,
        });
        assert_eq!(marks(&build(&s, &MonoMeasure).scene), 1);
    }

    #[test]
    fn an_empty_panel_offers_to_add_a_folder() {
        let scene = build(&state(0), &MonoMeasure).scene;
        assert!(scene.has_text("Папок пока нет"));
        assert!(scene.has_hit(&Target::AddFolder));
    }

    #[test]
    fn names_can_be_hidden() {
        let mut s = state(3);
        s.behavior.names = false;
        let scene = build(&s, &MonoMeasure).scene;
        assert!(!scene.has_text("Папка 1"));
        assert_eq!(layout(&s, &MonoMeasure).tabs[0].len, 2.0 * TAB_PAD + 20.0);
    }

    #[test]
    fn a_folder_being_renamed_shows_a_text_field_instead_of_a_button() {
        let mut s = state(2);
        s.tab_rename = Some(crate::state::TabRename { tab: TabId(0), value: "Игры".into() });
        let scene = build(&s, &MonoMeasure).scene;
        assert_eq!(scene.edit.as_ref().map(|e| e.text.as_str()), Some("Игры"));
        assert!(!scene.has_hit(&Target::Tab(TabId(0))));
        assert!(scene.has_hit(&Target::Tab(TabId(1))));
    }
}
