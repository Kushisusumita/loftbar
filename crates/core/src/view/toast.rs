//! The toast: one line about what just happened, with a way back, and a line that runs
//! out as the time it stays runs out. It is made of the same glass as the windows.

use crate::color::Rgba;
use crate::geom::{Rect, Size};
use crate::icons::Icon;
use crate::scene::{BODY, BODY_STRONG, Builder, Enter, HAlign, Paint, TextMeasure};
use crate::state::AppState;
use crate::target::Target;
use crate::update::TOAST_MS;
use crate::view::{Frame, SCREEN_MARGIN};

const HEIGHT: f32 = 52.0;
/// Clear of the Windows taskbar when it is showing.
const FROM_BOTTOM: f32 = 72.0;
const ICON: f32 = 20.0;
const CLOSE: f32 = 32.0;
/// How thick the line is that shows the time left.
const TIME_LINE: f32 = 2.0;

pub fn build(s: &AppState, measure: &dyn TextMeasure) -> Option<Frame> {
    let toast = s.toast.as_ref()?;
    let pal = s.palette();
    let undo = s.t().undo;
    let undo_w = if toast.undo.is_some() { measure.measure(undo, BODY_STRONG, None).w.ceil() + 24.0 } else { 0.0 };
    // Icon, words, the way back, the cross; with air between and at the ends.
    let fixed = 14.0 + ICON + 10.0 + 10.0 + undo_w + 2.0 + CLOSE + 8.0;
    let max_text = s.screen.w - 2.0 * SCREEN_MARGIN - fixed;
    let text_w = measure.measure(&toast.text, BODY, None).w.ceil().min(max_text.max(40.0));
    let width = fixed + text_w;
    let rect = Rect::new(((s.screen.w - width) / 2.0).round(), s.screen.h - FROM_BOTTOM - HEIGHT, width, HEIGHT);

    let mut b = Builder::new(Size::new(width, HEIGHT), &pal, measure);
    let whole = Rect::new(0.0, 0.0, width, HEIGHT);
    let radius = pal.radius.min(HEIGHT / 2.0);
    b.set_enter(Enter::Slide);
    // Each toast is a showing of its own: it arrives afresh, and its time starts anew.
    b.set_turn(toast.id);
    b.set_generation(toast.id);
    b.part(&Target::Toast, whole, Paint::Glass { tint: pal.tint.alpha(pal.win_alpha), blur: pal.blur, radius, light: pal.light });
    b.part(&Target::Toast, whole, Paint::Stroke { color: Rgba::WHITE.alpha(0.06), radius, width: 1.0 });
    b.hit(Target::Toast, whole, None);

    let (icon, ink) = if toast.problem { (Icon::Alert, pal.danger) } else { (Icon::Done, pal.accent) };
    let mid = |h: f32| ((HEIGHT - h) / 2.0).round();
    b.part(&Target::Toast, Rect::new(14.0, mid(ICON), ICON, ICON), Paint::Icon { icon, color: ink, stroke: 1.7 });
    let text_x = 14.0 + ICON + 10.0;
    b.label(&Target::Toast, Rect::new(text_x, 0.0, text_w, HEIGHT), &toast.text, BODY, pal.fg, HAlign::Start);

    let close = Rect::new(width - 8.0 - CLOSE, mid(CLOSE), CLOSE, CLOSE);
    if toast.undo.is_some() {
        let button = Rect::new(close.x - 2.0 - undo_w, mid(36.0), undo_w, 36.0);
        b.button(&Target::Undo, button, pal.control_radius, false, None);
        b.label(&Target::Undo, button, undo, BODY_STRONG, pal.accent, HAlign::Center);
    }
    b.button(&Target::ToastClose, close, pal.control_radius, false, None);
    b.lifting_icon(&Target::ToastClose, close.inset(8.0, 8.0), Icon::Close, pal.fg2, 1.8);

    // The time left, as a line that runs out. With animations off there is no line:
    // one that does not move would say nothing.
    if s.behavior.motion {
        let line = Rect::new(radius, HEIGHT - TIME_LINE - 4.0, (width - 2.0 * radius).max(0.0), TIME_LINE);
        let time = b.part(&Target::Toast, line, Paint::Fill { color: ink, radius: TIME_LINE / 2.0 });
        (time.opacity, time.drain_ms) = (0.8, TOAST_MS);
    }
    Some(Frame { rect, scene: b.finish() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::i18n::Lang;
    use crate::scene::testing::MonoMeasure;
    use crate::state::{Toast, Undo};

    fn state(toast: Option<Toast>) -> AppState {
        let mut s = AppState::new(Config::default(), Size::new(1440.0, 810.0), Lang::Ru);
        s.toast = toast;
        s
    }

    fn said(text: &str, undo: bool, problem: bool) -> Toast {
        Toast { text: text.into(), undo: undo.then(|| Undo::Folders(Vec::new())), problem, id: 1 }
    }

    #[test]
    fn nothing_to_say_no_toast() {
        assert!(build(&state(None), &MonoMeasure).is_none());
    }

    #[test]
    fn a_toast_sits_centred_above_the_taskbar() {
        let frame = build(&state(Some(said("«a.txt» в корзине", true, false))), &MonoMeasure).expect("toast");
        assert!(((frame.rect.x + frame.rect.w / 2.0) - 720.0).abs() <= 1.0);
        assert_eq!(frame.rect.bottom(), 810.0 - FROM_BOTTOM);
        assert!(frame.scene.has_text("«a.txt» в корзине") && frame.scene.has_hit(&Target::Undo));
    }

    #[test]
    fn a_toast_can_always_be_put_away_and_offers_a_way_back_only_when_there_is_one() {
        let frame = build(&state(Some(said("Настройки экспортированы", false, false))), &MonoMeasure).expect("toast");
        assert!(frame.scene.has_hit(&Target::ToastClose) && !frame.scene.has_hit(&Target::Undo));
    }

    #[test]
    fn the_time_left_is_a_line_that_runs_out_and_a_problem_is_marked_as_one() {
        let s = state(Some(said("Нет доступа", false, true)));
        let scene = build(&s, &MonoMeasure).expect("toast").scene;
        let line = scene.nodes.iter().find(|n| n.drain_ms > 0).expect("a line for the time left");
        assert_eq!(line.drain_ms, TOAST_MS);
        assert!(matches!(line.paint, Paint::Fill { color, .. } if color == s.palette().danger));
        assert!(scene.nodes.iter().any(|n| matches!(n.paint, Paint::Icon { icon: Icon::Alert, .. })));

        let mut still = state(Some(said("Готово", false, false)));
        still.behavior.motion = false;
        assert!(!build(&still, &MonoMeasure).expect("toast").scene.nodes.iter().any(|n| n.drain_ms > 0));
    }

    #[test]
    fn a_long_message_is_held_inside_the_screen() {
        let frame = build(&state(Some(said(&"я".repeat(600), true, false))), &MonoMeasure).expect("toast");
        assert!(frame.rect.x >= SCREEN_MARGIN && frame.rect.right() <= 1440.0 - SCREEN_MARGIN);
        let undo = frame.scene.hit_rect(&Target::Undo);
        assert!(undo.right() <= frame.rect.w, "the way back stays inside the toast");
    }

    #[test]
    fn it_is_made_of_the_same_glass_as_the_windows() {
        let mut s = state(Some(said("Готово", false, false)));
        s.look.win_opacity = crate::config::WinOpacity::new(32);
        let pal = s.palette();
        let scene = build(&s, &MonoMeasure).expect("toast").scene;
        let glass = scene.nodes.iter().find_map(|n| match n.paint {
            Paint::Glass { tint, blur, .. } => Some((tint.a, blur)),
            _ => None,
        });
        assert_eq!(glass, Some((pal.win_alpha, pal.blur)));
    }
}
