//! Views: pure functions from the state to what each window shows and where it sits.

pub mod confirm;
pub mod flyout;
pub mod menu;
pub mod panel;
pub mod preview;
pub mod settings;
pub mod tip;
pub mod toast;

use crate::color::Rgba;
use crate::geom::Rect;
use crate::model::TabId;
use crate::scene::{BODY, Builder, HAlign, HoverKind, Paint, Scene, ScrollInfo, TextStyle};
use crate::state::Surface;
use crate::target::{RangeKey, SegKey, Target};

/// One window: its place on the monitor (DIPs from the monitor's top-left) and content.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub rect: Rect,
    pub scene: Scene,
}

/// Distance kept between floating windows and the screen edges.
pub const SCREEN_MARGIN: f32 = 16.0;
/// Space between the panel and a window that opens from it.
pub const PANEL_GAP: f32 = 8.0;

/// Where a folder sits along the axis it can be dragged on, in its window's coordinates.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_follows_the_pointer_from_one_end_of_the_track_to_the_other() {
        let info = ScrollInfo { max: 600.0, page: 300.0 };
        assert_eq!(scroll_at(0.0, info), 0.0);
        assert_eq!(scroll_at(1.0, info), 600.0);
        let middle = scroll_at(0.5, info);
        assert!((middle - 300.0).abs() < 1.0, "{middle}");
        assert_eq!(scroll_at(0.5, ScrollInfo { max: 0.0, page: 300.0 }), 0.0, "nothing to scroll");
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub id: TabId,
    pub start: f32,
    pub len: f32,
}

/// Width of the strip a scroll bar answers the pointer in.
pub(crate) const SCROLL_STRIP: f32 = 12.0;
const SCROLL_THUMB_MIN: f32 = 28.0;

/// Length of the thumb of a scroll bar whose track is as long as the viewport.
fn thumb_len(info: ScrollInfo) -> f32 {
    (info.page * info.page / (info.page + info.max)).clamp(SCROLL_THUMB_MIN.min(info.page), info.page)
}

/// The scroll offset that puts the middle of the thumb at `fraction` of the track.
pub fn scroll_at(fraction: f32, info: ScrollInfo) -> f32 {
    let thumb = thumb_len(info);
    let travel = (info.page - thumb).max(1.0);
    ((fraction * info.page - thumb / 2.0) / travel).clamp(0.0, 1.0) * info.max
}

/// Draws the scroll bar of `surface` in a strip along the right of `viewport`: a thin
/// thumb that thickens under the pointer, and a track that takes presses and drags.
/// Nothing is drawn when everything fits.
pub(crate) fn scroll_bar(b: &mut Builder, surface: Surface, viewport: Rect, scroll: f32, info: ScrollInfo) {
    if info.max <= 0.0 {
        return;
    }
    let target = Target::ScrollBar(surface);
    let track = Rect::new(viewport.right() + 2.0, viewport.y, SCROLL_STRIP, viewport.h);
    let thumb = thumb_len(info);
    let at = track.y + (track.h - thumb) * (scroll / info.max).clamp(0.0, 1.0);
    let (ink, strong) = (b.pal.active, b.pal.fg2);
    b.part(&target, Rect::new(track.x + 4.0, at, 4.0, thumb), Paint::Fill { color: ink, radius: 2.0 });
    b.part(&target, Rect::new(track.x + 3.0, at, 6.0, thumb), Paint::Fill { color: strong, radius: 3.0 }).hover =
        Some((target.clone(), HoverKind::Highlight));
    b.hit(target, track, None).drag = true;
}

/// The scroll bar of what scrolls sideways: the same thumb and track, laid in a strip
/// along the bottom of `viewport`.
pub(crate) fn scroll_bar_under(b: &mut Builder, surface: Surface, viewport: Rect, scroll: f32, info: ScrollInfo) {
    if info.max <= 0.0 {
        return;
    }
    let target = Target::ScrollBar(surface);
    let track = Rect::new(viewport.x, viewport.bottom() + 2.0, viewport.w, SCROLL_STRIP);
    let thumb = thumb_len(info);
    let at = track.x + (track.w - thumb) * (scroll / info.max).clamp(0.0, 1.0);
    let (ink, strong) = (b.pal.active, b.pal.fg2);
    b.part(&target, Rect::new(at, track.y + 4.0, thumb, 4.0), Paint::Fill { color: ink, radius: 2.0 });
    b.part(&target, Rect::new(at, track.y + 3.0, thumb, 6.0), Paint::Fill { color: strong, radius: 3.0 }).hover =
        Some((target.clone(), HoverKind::Highlight));
    b.hit(target, track, None).drag = true;
}

/// A switch: a track with a knob at one end of it. `live` says whether it answers the
/// pointer, and within which clip; so it does for the two controls below.
pub(crate) fn toggle(b: &mut Builder, target: Target, at: Rect, on: bool, fade: f32, live: Option<Option<usize>>) {
    let pal = b.pal;
    let track = if on { pal.switch_on } else { pal.switch_off };
    b.part(&target, at, Paint::Fill { color: track, radius: at.h / 2.0 }).opacity = fade;
    let x = if on { at.right() - 19.0 } else { at.x + 3.0 };
    let knob = b.part(&target, Rect::new(x, at.y + 3.0, 16.0, 16.0), Paint::Fill { color: Rgba::WHITE, radius: 8.0 });
    knob.opacity = fade;
    knob.glide = true;
    if let Some(clip) = live {
        b.hit(target, at.inset(-4.0, -8.0), clip);
    }
}

/// A slider: a line with a knob `fraction` of the way along it, dragged along `track`.
pub(crate) fn slider(b: &mut Builder, key: RangeKey, fraction: f32, track: Rect, fade: f32, live: Option<Option<usize>>) {
    let pal = b.pal;
    let target = Target::Range(key);
    let line = Rect::new(track.x, track.y + ((track.h - 4.0) / 2.0).round(), track.w, 4.0);
    let thumb_x = (track.x + (track.w - 14.0) * fraction.clamp(0.0, 1.0)).round();
    b.part(&target, line, Paint::Fill { color: pal.well, radius: 2.0 }).opacity = fade;
    b.part(&target, Rect::new(line.x, line.y, thumb_x + 7.0 - line.x, 4.0), Paint::Fill { color: pal.accent, radius: 2.0 }).opacity = fade;
    b.part(&target, Rect::new(thumb_x, line.y - 5.0, 14.0, 14.0), Paint::Fill { color: pal.accent_fill, radius: 7.0 }).opacity = fade;
    if let Some(clip) = live {
        b.hit(target, track, clip).drag = true;
    }
}

/// A row of options of which one is on.
pub(crate) struct Segments<'a> {
    pub key: SegKey,
    pub options: &'a [&'static str],
    pub selected: Option<usize>,
    /// The options that cannot be chosen, a bit each.
    pub closed: u8,
}

/// Options side by side on one ground, the one that is on marked.
pub(crate) fn segmented(b: &mut Builder, seg: Segments, at: Rect, fade: f32, live: Option<Option<usize>>) {
    let pal = b.pal;
    let Segments { key, options, selected, closed } = seg;
    b.part(&Target::Seg(key, u8::MAX), at, Paint::Fill { color: pal.well, radius: 8.0 }).opacity = fade;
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
        let mark = b.part(&Target::Seg(key, u8::MAX), *on, Paint::Fill { color: pal.selected, radius: pal.control_radius });
        (mark.opacity, mark.glide) = (fade, true);
    }
    for (i, (option, rect)) in options.iter().zip(&rects).enumerate() {
        let target = Target::Seg(key, i as u8);
        let on = selected == Some(i);
        // An option that cannot be chosen is still named, but does not answer.
        let shut = closed & (1 << i) != 0 && !on;
        let fade = if shut { fade * 0.35 } else { fade };
        if let Some(clip) = live.filter(|_| !shut) {
            b.button(&target, *rect, pal.control_radius, false, clip);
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

/// How a text button is drawn: a quiet one is bare text, a filled one carries the action.
pub(crate) struct Pill<'a> {
    pub label: &'a str,
    pub style: TextStyle,
    pub fill: Option<Rgba>,
    pub ink: Rgba,
    pub enabled: bool,
}

pub(crate) fn text_button(b: &mut Builder, target: Target, rect: Rect, pill: Pill) {
    let radius = b.pal.control_radius;
    let fade = if pill.enabled { 1.0 } else { 0.4 };
    if let Some(color) = pill.fill {
        b.part(&target, rect, Paint::Fill { color, radius }).opacity = fade;
    }
    if pill.enabled {
        b.button(&target, rect, radius, false, None);
    }
    let line = Rect::new(rect.x, rect.y + ((rect.h - pill.style.line()) / 2.0).round(), rect.w, pill.style.line());
    b.part(
        &target,
        line,
        Paint::Text { text: pill.label.to_owned(), style: pill.style, color: pill.ink, align: HAlign::Center, wrap: false },
    )
    .opacity = fade;
}
