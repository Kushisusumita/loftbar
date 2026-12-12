//! The question asked before something is done that should not happen by a slip of the hand.

use crate::color::Rgba;
use crate::geom::{Rect, Size};
use crate::i18n::Strings;
use crate::icons::Icon;
use crate::scene::{BODY, BODY_MEDIUM, BODY_STRONG, Builder, Enter, HAlign, Paint, TITLE, TextMeasure};
use crate::state::{AppState, Confirm};
use crate::target::Target;
use crate::view::{Frame, Pill, SCREEN_MARGIN, settings, text_button};

const WIDTH: f32 = 340.0;
const PAD: f32 = 18.0;

struct Question {
    icon: Icon,
    title: &'static str,
    text: &'static str,
    action: &'static str,
    /// The action destroys something: it is painted as a warning.
    danger: bool,
}

fn question(what: Confirm, t: &Strings) -> Question {
    match what {
        Confirm::Reset => Question {
            icon: Icon::Refresh,
            title: t.confirm_reset_title,
            text: t.confirm_reset_text,
            action: t.reset_button,
            danger: false,
        },
        Confirm::DeleteFolder(_) => {
            Question { icon: Icon::Bin, title: t.confirm_delete_dir_title, text: t.confirm_delete_dir_text, action: t.delete, danger: true }
        }
        Confirm::DeletePicture(_) => Question {
            icon: Icon::Bin,
            title: t.confirm_delete_picture_title,
            text: t.confirm_delete_picture_text,
            action: t.delete,
            danger: true,
        },
        Confirm::Quit => {
            Question { icon: Icon::Exit, title: t.confirm_quit_title, text: t.confirm_quit_text, action: t.quit_button, danger: true }
        }
    }
}

pub fn build(s: &AppState, measure: &dyn TextMeasure) -> Option<Frame> {
    let q = question(s.confirm?, s.t());
    let pal = s.palette();
    let width = WIDTH.min(s.screen.w - 2.0 * SCREEN_MARGIN);
    let inner_w = width - 2.0 * PAD;
    let title_h = measure.measure(q.title, TITLE, Some(inner_w - 32.0)).h.ceil().max(22.0);
    let para_h = measure.measure(q.text, BODY, Some(inner_w)).h.ceil();
    let height = PAD + title_h + 10.0 + para_h + 16.0 + 36.0 + PAD;

    // Over the settings window when the question came from there, else mid-screen.
    let host = settings::build(s, measure).map_or(Rect::new(0.0, 0.0, s.screen.w, s.screen.h), |frame| frame.rect);
    let x = (host.x + (host.w - width) / 2.0).round().clamp(SCREEN_MARGIN, (s.screen.w - SCREEN_MARGIN - width).max(SCREEN_MARGIN));
    let y = (host.y + (host.h - height) / 2.0).round().clamp(SCREEN_MARGIN, (s.screen.h - SCREEN_MARGIN - height).max(SCREEN_MARGIN));

    let mut b = Builder::new(Size::new(width, height), &pal, measure);
    let whole = Rect::new(0.0, 0.0, width, height);
    let target = Target::Confirm;
    b.set_enter(Enter::Pop);
    let glass = Paint::Glass { tint: pal.tint.alpha(pal.win_alpha), blur: pal.blur, radius: pal.radius, light: pal.light };
    b.part(&target, whole, glass);
    b.part(&target, whole, Paint::Stroke { color: Rgba::WHITE.alpha(0.1), radius: pal.radius, width: 1.0 });
    b.hit(target.clone(), whole, None);

    let ink = if q.danger { pal.danger } else { pal.accent };
    b.part(&target, Rect::new(PAD, PAD, 22.0, 22.0), Paint::Icon { icon: q.icon, color: ink, stroke: 1.6 });
    b.part(
        &target,
        Rect::new(PAD + 32.0, PAD, inner_w - 32.0, title_h),
        Paint::Text { text: q.title.to_owned(), style: TITLE, color: pal.fg, align: HAlign::Start, wrap: true },
    );
    let mut y_at = PAD + title_h + 10.0;
    b.part(
        &target,
        Rect::new(PAD, y_at, inner_w, para_h),
        Paint::Text { text: q.text.to_owned(), style: BODY, color: pal.fg2, align: HAlign::Start, wrap: true },
    );
    y_at += para_h + 16.0;

    let yes_w = b.width(q.action, BODY_STRONG) + 28.0;
    let no_w = b.width(s.t().cancel, BODY_MEDIUM) + 28.0;
    let yes = Rect::new(width - PAD - yes_w, y_at, yes_w, 36.0);
    let no = Rect::new(yes.x - 8.0 - no_w, y_at, no_w, 36.0);
    text_button(&mut b, Target::ConfirmNo, no, Pill { label: s.t().cancel, style: BODY_MEDIUM, fill: None, ink: pal.fg, enabled: true });
    let (fill, on_fill) = if q.danger { (pal.danger_fill, Rgba::WHITE) } else { (pal.accent_fill, pal.on_accent) };
    text_button(
        &mut b,
        Target::ConfirmYes,
        yes,
        Pill { label: q.action, style: BODY_STRONG, fill: Some(fill), ink: on_fill, enabled: true },
    );
    Some(Frame { rect: Rect::new(x, y, width, height), scene: b.finish() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::i18n::Lang;
    use crate::scene::testing::MonoMeasure;
    use crate::target::SettingsTab;

    fn state(confirm: Option<Confirm>) -> AppState {
        let mut s = AppState::new(Config::default(), Size::new(1440.0, 810.0), Lang::Ru);
        s.confirm = confirm;
        s
    }

    #[test]
    fn nothing_is_asked_until_there_is_a_question() {
        assert!(build(&state(None), &MonoMeasure).is_none());
    }

    #[test]
    fn a_question_offers_its_action_and_a_way_out() {
        let frame = build(&state(Some(Confirm::Reset)), &MonoMeasure).expect("question");
        assert!(frame.scene.has_text("Сбросить настройки?") && frame.scene.has_text("Сбросить") && frame.scene.has_text("Отмена"));
        assert!(frame.scene.has_hit(&Target::ConfirmYes) && frame.scene.has_hit(&Target::ConfirmNo));
    }

    #[test]
    fn it_stands_mid_screen_or_over_the_settings_it_came_from() {
        let mut s = state(Some(Confirm::Quit));
        let alone = build(&s, &MonoMeasure).expect("question").rect;
        assert!(((alone.x + alone.w / 2.0) - 720.0).abs() <= 1.0);
        s.settings = Some(SettingsTab::Behavior);
        let over = build(&s, &MonoMeasure).expect("question").rect;
        let host = settings::build(&s, &MonoMeasure).expect("settings").rect;
        assert!(over.x >= host.x && over.right() <= host.right());
    }

    #[test]
    fn every_question_has_its_own_words_in_every_language() {
        for lang in Lang::ALL {
            let asked = [Confirm::Reset, Confirm::Quit, Confirm::DeletePicture(0)];
            let titles: std::collections::HashSet<_> = asked.map(|c| question(c, lang.strings()).title).into();
            assert_eq!(titles.len(), asked.len(), "{lang:?}");
        }
    }
}
