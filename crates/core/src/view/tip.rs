//! The tooltip: a folder's whole name, said beside the panel when the panel itself shows
//! none of it, or only its beginning; or what a button without words does, said below
//! the button. It is drawn here, in the colours of the panel, in the shape Windows gives
//! its own tooltips: a small dark slip with rounded corners.

use crate::color::Rgba;
use crate::config::Position;
use crate::geom::{Rect, Size};
use crate::scene::{Builder, Enter, HAlign, Paint, SMALL, TextMeasure};
use crate::state::{AppState, Tip};
use crate::view::{Frame, SCREEN_MARGIN, panel};

const HEIGHT: f32 = 28.0;
/// With a second line under the first, and the room between the two.
const TALL: f32 = 46.0;
const LINE_GAP: f32 = 2.0;
const PAD: f32 = 9.0;
const RADIUS: f32 = 5.0;
/// Space between the tooltip and what it is about.
const GAP: f32 = 6.0;
/// One button's hint passes into the next without fading in again.
const HINT_TURN: u32 = u32::MAX;
/// The invitation to let files go on the panel is a showing of its own.
const INVITE_TURN: u32 = u32::MAX - 1;

pub fn build(s: &AppState, measure: &dyn TextMeasure) -> Option<Frame> {
    let room = s.screen.w - 2.0 * SCREEN_MARGIN;
    let width_of = |text: &str| (measure.measure(text, SMALL, None).w.ceil() + 2.0 * PAD).min(room);
    // Below what it is about, in the middle of it; above when there is no room below.
    let under = |by: Rect, width: f32, height: f32| {
        let below = by.bottom() + GAP;
        (by.x + (by.w - width) / 2.0, if below + height <= s.screen.h { below } else { by.y - GAP - height })
    };
    let (first, second, width, x, y, turn) = match s.said()? {
        Tip::Invite => {
            let pl = panel::layout(s, measure);
            let bar = pl.bar.shifted(pl.window.x, pl.window.y);
            let text = s.t().drop_to_add;
            let width = width_of(text);
            let (x, y) = match s.look.position {
                Position::Top => (bar.x + (bar.w - width) / 2.0, bar.bottom() + GAP),
                Position::Left => (bar.right() + GAP, bar.y + (bar.h - HEIGHT) / 2.0),
                Position::Right => (bar.x - GAP - width, bar.y + (bar.h - HEIGHT) / 2.0),
            };
            (text.to_owned(), String::new(), width, x, y, INVITE_TURN)
        }
        Tip::Name(id) => {
            let folder = s.folder(id)?;
            let pl = panel::layout(s, measure);
            let tab = pl.tab_rect(folder.id, pl.clamped_scroll(s.strip_scroll))?.shifted(pl.window.x, pl.window.y);
            let width = width_of(&folder.title);
            let (x, y) = match s.look.position {
                Position::Top => (tab.x + (tab.w - width) / 2.0, pl.window.bottom() + GAP),
                Position::Left => (pl.window.right() + GAP, tab.y + (tab.h - HEIGHT) / 2.0),
                Position::Right => (pl.window.x - GAP - width, tab.y + (tab.h - HEIGHT) / 2.0),
            };
            // Each folder's tooltip is a showing of its own: it fades in afresh.
            (folder.title.clone(), String::new(), width, x, y, folder.id.0 + 1)
        }
        Tip::Hint { text, by } => {
            let width = width_of(text);
            let (x, y) = under(by, width, HEIGHT);
            (text.to_owned(), String::new(), width, x, y, HINT_TURN)
        }
        Tip::Note { first, second, by } => {
            let width = width_of(&first).max(if second.is_empty() { 0.0 } else { width_of(&second) });
            let (x, y) = under(by, width, if second.is_empty() { HEIGHT } else { TALL });
            (first, second, width, x, y, HINT_TURN)
        }
    };
    let height = if second.is_empty() { HEIGHT } else { TALL };
    let x = x.round().clamp(SCREEN_MARGIN, (s.screen.w - SCREEN_MARGIN - width).max(SCREEN_MARGIN));
    let y = y.round().clamp(0.0, (s.screen.h - height).max(0.0));

    let pal = s.palette();
    let mut b = Builder::new(Size::new(width, height), &pal, measure);
    let whole = Rect::new(0.0, 0.0, width, height);
    b.set_enter(Enter::Fade);
    b.set_turn(turn);
    b.deco(whole, Paint::Fill { color: pal.solid, radius: RADIUS });
    b.deco(whole, Paint::Stroke { color: Rgba::WHITE.alpha(if pal.light { 0.0 } else { 0.12 }), radius: RADIUS, width: 1.0 });
    let line = |top: f32| Rect::new(PAD, top, width - 2.0 * PAD, SMALL.line());
    if second.is_empty() {
        let at = line(((HEIGHT - SMALL.line()) / 2.0).round());
        b.deco(at, Paint::Text { text: first, style: SMALL, color: pal.fg, align: HAlign::Center, wrap: false });
    } else {
        // Two lines begin at one edge: the name, and under it, quieter, what else is known.
        let top = ((TALL - 2.0 * SMALL.line() - LINE_GAP) / 2.0).round();
        b.deco(line(top), Paint::Text { text: first, style: SMALL, color: pal.fg, align: HAlign::Start, wrap: false });
        let under = line(top + SMALL.line() + LINE_GAP);
        b.deco(under, Paint::Text { text: second, style: SMALL, color: pal.fg2, align: HAlign::Start, wrap: false });
    }
    Some(Frame { rect: Rect::new(x, y, width, height), scene: b.finish() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, FolderConfig};
    use crate::i18n::Lang;
    use crate::model::TabId;
    use crate::scene::testing::MonoMeasure;

    fn state() -> AppState {
        let folders = vec![FolderConfig {
            path: "C:\\a".into(),
            title: "Очень длинное название папки для панели".into(),
            icon: None,
            pinned: true,
            id: None,
            picture: None,
            query: None,
        }];
        AppState::new(Config { folders, ..Config::default() }, Size::new(1440.0, 810.0), Lang::Ru)
    }

    #[test]
    fn there_is_no_tooltip_until_one_is_due() {
        assert!(build(&state(), &MonoMeasure).is_none());
    }

    #[test]
    fn the_tooltip_says_the_whole_name_under_its_folder() {
        let mut s = state();
        s.tip = Some(Tip::Name(TabId(0)));
        let frame = build(&s, &MonoMeasure).expect("a tooltip");
        assert!(frame.scene.has_text("Очень длинное название папки для панели"));
        let panel = panel::layout(&s, &MonoMeasure).window;
        assert_eq!(frame.rect.y, panel.bottom() + GAP, "just below a panel at the top");
        assert!(frame.scene.hits.is_empty(), "it is said, not pressed");
    }

    #[test]
    fn what_a_button_does_is_said_below_it_or_above_when_there_is_no_room() {
        let mut s = state();
        let by = Rect::new(600.0, 300.0, 36.0, 36.0);
        s.tip = Some(Tip::Hint { text: "Поиск", by });
        let frame = build(&s, &MonoMeasure).expect("a tooltip");
        assert!(frame.scene.has_text("Поиск"));
        assert_eq!(frame.rect.y, by.bottom() + GAP);
        assert!((frame.rect.x + frame.rect.w / 2.0 - (by.x + by.w / 2.0)).abs() <= 1.0, "centred on the button");

        s.tip = Some(Tip::Hint { text: "Поиск", by: Rect::new(600.0, 770.0, 36.0, 36.0) });
        assert_eq!(build(&s, &MonoMeasure).expect("a tooltip").rect.bottom(), 770.0 - GAP);
    }

    #[test]
    fn a_note_says_a_name_and_under_it_what_else_is_known() {
        let mut s = state();
        let by = Rect::new(600.0, 300.0, 92.0, 74.0);
        s.tip = Some(Tip::Note { first: "Очень длинное имя файла.txt".into(), second: "TXT · 3,0 МБ".into(), by });
        let frame = build(&s, &MonoMeasure).expect("a tooltip");
        assert!(frame.scene.has_text("Очень длинное имя файла.txt") && frame.scene.has_text("TXT · 3,0 МБ"));
        assert_eq!((frame.rect.y, frame.rect.h), (by.bottom() + GAP, TALL), "two lines, below the entry");
        // With nothing more to say it is one line, as wide as the words: a whole path.
        s.tip = Some(Tip::Note { first: "C:\\a\\b".into(), second: String::new(), by });
        let frame = build(&s, &MonoMeasure).expect("a tooltip");
        assert_eq!(frame.rect.h, HEIGHT);
        // Words wider than the screen are held within it.
        s.tip = Some(Tip::Note { first: "я".repeat(600), second: String::new(), by });
        let frame = build(&s, &MonoMeasure).expect("a tooltip");
        assert!(frame.rect.x >= SCREEN_MARGIN && frame.rect.right() <= s.screen.w - SCREEN_MARGIN + 0.5);
    }

    #[test]
    fn beside_a_side_panel_it_stands_to_the_side() {
        let mut s = state();
        s.look.position = Position::Left;
        s.tip = Some(Tip::Name(TabId(0)));
        let frame = build(&s, &MonoMeasure).expect("a tooltip");
        assert!(frame.rect.x >= panel::layout(&s, &MonoMeasure).window.right());
    }
}
