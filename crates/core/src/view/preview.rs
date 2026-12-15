//! A look at a file without opening it: a picture as large as there is room for, the
//! beginning of a text, or for anything else its icon and what is known of it. It lies
//! in the middle of the screen over the folder window, which keeps the keyboard: the
//! arrows go on from one entry to the next, and the look goes with them.
//!
//! Nothing here opens a file with a program, and nothing of another program's is asked
//! to draw it: a picture is the one Windows itself shows of the file, and a text is its
//! first lines, read as text and shown as text.

use crate::color::Rgba;
use crate::geom::{Rect, Size};
use crate::icons::Icon;
use crate::model::Entry;
use crate::scene::{BODY_STRONG, Builder, Enter, HAlign, Paint, SMALL, TextMeasure};
use crate::state::{AppState, Preview, Shows};
use crate::target::Target;
use crate::view::{Frame, SCREEN_MARGIN};

const PAD: f32 = 14.0;
/// The line the name and the cross stand on, and what is known of the file under it.
const HEAD: f32 = 34.0;
const KNOWN: f32 = 20.0;
/// The most room a picture is given, and the least a window is ever wide.
const MOST: Size = Size::new(960.0, 640.0);
const LEAST_W: f32 = 320.0;
/// The room a text is given: lines of words want less width than a picture.
const TEXT: Size = Size::new(720.0, 544.0);
/// What is shown of a file that has no picture and is no text: its icon, this large.
const CARD_ICON: f32 = 96.0;
const RADIUS: f32 = 8.0;
/// The largest picture of a file that Windows is asked for, on its longer side.
const FETCH: f32 = 1024.0;

/// The room `pixels` take when fitted into `room` whole: never cut, and never drawn
/// larger than the picture is. A picture of unknown size takes a square.
fn fitted(pixels: (u32, u32), room: Size) -> Size {
    let (w, h) = if pixels.0 > 1 && pixels.1 > 1 { (pixels.0 as f32, pixels.1 as f32) } else { (room.h, room.h) };
    let by = (room.w / w).min(room.h / h).min(1.0);
    Size::new((w * by).round().max(48.0), (h * by).round().max(48.0))
}

/// The entry a look is at, where it is still on show.
fn looked_at<'a>(s: &'a AppState, preview: &Preview) -> Option<&'a Entry> {
    s.open.as_ref()?.shown().iter().find(|entry| entry.name == preview.name)
}

pub fn build(s: &AppState, measure: &dyn TextMeasure) -> Option<Frame> {
    let preview = s.preview.as_ref()?;
    let entry = looked_at(s, preview)?;
    let pal = s.palette();
    let room = Size::new(
        MOST.w.min(s.screen.w - 2.0 * SCREEN_MARGIN - 2.0 * PAD),
        MOST.h.min(s.screen.h - 2.0 * SCREEN_MARGIN - HEAD - KNOWN - 3.0 * PAD),
    );
    let line = SMALL.line();
    // What is shown takes the room it needs, within what a look may take.
    let body = match &preview.shows {
        Shows::Picture => fitted(entry.pixels, room),
        Shows::Text(_) => Size::new(TEXT.w.min(room.w), TEXT.h.min(room.h)),
        Shows::Card => Size::new(LEAST_W, CARD_ICON + 2.0 * PAD),
    };
    let width = body.w.max(LEAST_W) + 2.0 * PAD;
    let height = PAD + HEAD + KNOWN + body.h + PAD;
    let rect = Rect::new(((s.screen.w - width) / 2.0).round(), ((s.screen.h - height) / 2.0).round(), width, height);

    let mut b = Builder::new(Size::new(width, height), &pal, measure);
    let whole = Rect::new(0.0, 0.0, width, height);
    b.set_enter(Enter::Pop);
    // The window is opaque enough to read on: a look at a file is looked at.
    b.part(
        &Target::Preview,
        whole,
        Paint::Glass { tint: pal.tint.alpha(pal.win_alpha.max(0.92)), blur: pal.blur, radius: pal.radius, light: pal.light },
    )
    .glide = true;
    b.part(&Target::Preview, whole, Paint::Stroke { color: Rgba::WHITE.alpha(0.08), radius: pal.radius, width: 1.0 }).glide = true;
    b.hit(Target::Preview, whole, None);

    let close = Rect::new(width - PAD - 30.0, PAD, 30.0, 30.0);
    b.label(&Target::Preview, Rect::new(PAD + 2.0, PAD, close.x - PAD - 10.0, 30.0), entry.leaf(), BODY_STRONG, pal.fg, HAlign::Start);
    b.label(
        &Target::Preview,
        Rect::new(PAD + 2.0, PAD + HEAD - 6.0, width - 2.0 * PAD - 4.0, KNOWN),
        &s.known_of(entry),
        SMALL,
        pal.fg2,
        HAlign::Start,
    );
    b.button(&Target::PreviewClose, close, pal.control_radius, false, None);
    b.lifting_icon(&Target::PreviewClose, close.inset(7.0, 7.0), Icon::Close, pal.fg2, 1.8);

    let top = PAD + HEAD + KNOWN;
    let area = Rect::new(((width - body.w) / 2.0).round(), top, body.w, body.h);
    let folder_icon = s.open.as_ref().and_then(|open| s.folder(open.tab)).map_or(Icon::Dir, |folder| folder.icon);
    let icon = entry.icon(folder_icon);
    match &preview.shows {
        Shows::Picture => {
            let picture = Paint::Picture { path: preview.path.clone(), fallback: icon, color: pal.fg3, radius: RADIUS, fetch: FETCH };
            b.part(&Target::Preview, area, picture);
        }
        Shows::Text(lines) => {
            b.part(&Target::Preview, area, Paint::Fill { color: pal.well, radius: RADIUS });
            let fit = ((area.h - 2.0 * 10.0) / line).floor().max(0.0) as usize;
            for (at, words) in lines.iter().flatten().take(fit).enumerate() {
                let row = Rect::new(area.x + 12.0, area.y + 10.0 + at as f32 * line, area.w - 24.0, line);
                b.part(
                    &Target::Preview,
                    row,
                    Paint::Text { text: words.clone(), style: SMALL, color: pal.fg, align: HAlign::Start, wrap: false },
                );
            }
        }
        Shows::Card => {
            let glyph = Rect::new(((width - CARD_ICON) / 2.0).round(), top + PAD, CARD_ICON, CARD_ICON);
            let paint = if entry.is_dir() {
                Paint::Icon { icon, color: pal.icon, stroke: 1.2 }
            } else {
                Paint::FileIcon { path: preview.path.clone(), fallback: icon, color: pal.fg3, thumb: false }
            };
            b.part(&Target::Preview, glyph, paint);
        }
    }
    Some(Frame { rect, scene: b.finish() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, FolderConfig};
    use crate::i18n::Lang;
    use crate::model::EntryKind;
    use crate::scene::testing::MonoMeasure;
    use crate::state::{Msg, Pointer, PointerKind};
    use crate::update::update;

    /// A folder open on a picture, a text, a program and a folder, with a look at one of them.
    fn looking_at(name: &str, shows: Shows) -> AppState {
        let folders = vec![FolderConfig {
            path: "C:\\Работа".into(),
            title: "Работа".into(),
            icon: None,
            pinned: true,
            id: None,
            picture: None,
            query: None,
        }];
        let mut s = AppState::new(Config { folders, ..Config::default() }, Size::new(1440.0, 810.0), Lang::Ru);
        let file = |name: &str| Entry { name: name.into(), size: 2048, ..Entry::default() };
        let entries = vec![
            Entry { pixels: (3000, 1000), ..file("панорама.jpg") },
            file("заметки.txt"),
            file("setup.exe"),
            Entry { name: "Архив".into(), kind: EntryKind::Dir, ..Entry::default() },
        ];
        let target = Target::Tab(crate::model::TabId(0));
        let click =
            Pointer { kind: PointerKind::Click, target, at: Default::default(), rect: Default::default(), mods: Default::default() };
        update(&mut s, Msg::Pointer(click), &MonoMeasure);
        update(&mut s, Msg::Listed { dir: "C:\\Работа".into(), result: Ok(entries), total: 4 }, &MonoMeasure);
        s.preview = Some(Preview { name: name.into(), path: format!("C:\\Работа\\{name}").into(), shows });
        s
    }

    #[test]
    fn a_look_at_a_picture_is_the_picture_whole_in_the_middle_of_the_screen() {
        let s = looking_at("панорама.jpg", Shows::Picture);
        let frame = build(&s, &MonoMeasure).expect("a look");
        let picture = frame.scene.nodes.iter().find(|node| matches!(node.paint, Paint::Picture { .. })).expect("the picture");
        assert_eq!((picture.rect.w, picture.rect.h), (960.0, 320.0), "three to one, as wide as a look may be");
        assert!((frame.rect.x + frame.rect.w / 2.0 - 720.0).abs() <= 1.0 && (frame.rect.y + frame.rect.h / 2.0 - 405.0).abs() <= 1.0);
        assert!(frame.scene.has_text("панорама.jpg") && frame.scene.has_text("JPG · 2,0 КБ"));
        assert!(frame.scene.has_hit(&Target::PreviewClose) && frame.scene.has_hit(&Target::Preview));
    }

    #[test]
    fn a_look_at_a_text_is_its_first_lines_and_as_many_of_them_as_fit() {
        let lines: Vec<String> = (0..100).map(|n| format!("строка {n}")).collect();
        let mut s = looking_at("заметки.txt", Shows::Text(None));
        assert!(!build(&s, &MonoMeasure).expect("a look").scene.has_text("строка 0"), "nothing while it is being read");
        s.preview.as_mut().expect("a look").shows = Shows::Text(Some(lines));
        let scene = build(&s, &MonoMeasure).expect("a look").scene;
        assert!(scene.has_text("строка 0") && scene.has_text("строка 20") && !scene.has_text("строка 99"));
        let last = scene
            .nodes
            .iter()
            .rev()
            .find(|node| matches!(&node.paint, Paint::Text { text, .. } if text.starts_with("строка")))
            .expect("a line");
        assert!(last.rect.bottom() <= scene.size.h - PAD, "no line runs out of the window");
    }

    #[test]
    fn anything_else_shows_its_icon_and_what_is_known_of_it_and_a_look_goes_with_its_entry() {
        let s = looking_at("setup.exe", Shows::Card);
        let frame = build(&s, &MonoMeasure).expect("a look");
        assert!(frame.scene.nodes.iter().any(|node| matches!(node.paint, Paint::FileIcon { thumb: false, .. })));
        assert!(frame.scene.has_text("setup.exe") && frame.rect.w < 400.0);
        let folder = looking_at("Архив", Shows::Card);
        assert!(
            build(&folder, &MonoMeasure)
                .expect("a look")
                .scene
                .nodes
                .iter()
                .any(|node| matches!(node.paint, Paint::Icon { icon: Icon::Dir, .. }))
        );
        // An entry that is no longer on show is not looked at.
        let mut gone = looking_at("setup.exe", Shows::Card);
        gone.preview.as_mut().expect("a look").name = "удалён.exe".into();
        assert!(build(&gone, &MonoMeasure).is_none());
        gone.preview = None;
        assert!(build(&gone, &MonoMeasure).is_none());
    }

    #[test]
    fn a_picture_is_fitted_whole_and_never_drawn_larger_than_it_is() {
        let room = Size::new(900.0, 600.0);
        assert_eq!(fitted((1800, 600), room), Size::new(900.0, 300.0), "a wide one fills the width");
        assert_eq!(fitted((600, 1800), room), Size::new(200.0, 600.0), "an upright one fills the height");
        assert_eq!(fitted((300, 200), room), Size::new(300.0, 200.0), "a small one stays its size");
        assert_eq!(fitted((0, 0), room), Size::new(600.0, 600.0), "one of unknown size holds a square until it is known");
        assert_eq!(fitted((4000, 10), room).h, 48.0, "a strip is not thinner than can be seen");
    }
}
