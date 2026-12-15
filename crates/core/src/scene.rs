//! A scene is what one window shows, described as data: flat lists of things to paint and
//! areas that take the pointer. Views build scenes as pure functions of the state; one
//! renderer turns any scene into compositor visuals and diffs it against the last one.

use std::collections::HashMap;

use std::path::PathBuf;

use crate::color::Rgba;
use crate::geom::{Rect, Size};
use crate::icons::Icon;
use crate::target::Target;
use crate::theme::Palette;

/// Identity of a node or group across rebuilds. Equal keys with equal paint keep their
/// visual; a new key plays its entrance animation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub target: Target,
    /// Distinguishes the parts of one target (background, icon, label…).
    pub part: u8,
    /// Bumped to make the same content count as new, so its entrance replays.
    pub generation: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Medium,
    Semibold,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: Weight,
}

impl TextStyle {
    pub const fn new(size: f32, weight: Weight) -> Self {
        Self { size, weight }
    }

    /// Height of one line box. Text is centred in it.
    pub fn line(self) -> f32 {
        (self.size * 1.4).ceil()
    }
}

pub const BODY: TextStyle = TextStyle::new(13.0, Weight::Regular);
pub const BODY_MEDIUM: TextStyle = TextStyle::new(13.0, Weight::Medium);
pub const BODY_STRONG: TextStyle = TextStyle::new(13.0, Weight::Semibold);
pub const SMALL: TextStyle = TextStyle::new(12.0, Weight::Regular);
pub const TITLE: TextStyle = TextStyle::new(15.0, Weight::Semibold);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HAlign {
    Start,
    Center,
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Fill {
        color: Rgba,
        radius: f32,
    },
    /// Colours passing into one another: across, or `down`. Each stop is how far along
    /// (0 to 1) and the colour there.
    Gradient {
        stops: Vec<(f32, Rgba)>,
        down: bool,
        radius: f32,
    },
    Stroke {
        color: Rgba,
        radius: f32,
        width: f32,
    },
    /// One line, ellipsised to the node width, or wrapped when `wrap` is set.
    Text {
        text: String,
        style: TextStyle,
        color: Rgba,
        align: HAlign,
        wrap: bool,
    },
    Icon {
        icon: Icon,
        color: Rgba,
        stroke: f32,
    },
    /// The icon File Explorer shows for a file. Until it has been fetched, and when
    /// there is none, `fallback` is drawn in its place.
    FileIcon {
        path: PathBuf,
        fallback: Icon,
        color: Rgba,
        /// Ask for a small picture of what is in the file, not the icon of its kind.
        thumb: bool,
    },
    /// A picture of what is in a file, filling the whole of its box whatever the box's
    /// proportions, its corners rounded: what does not fit is cut off at the edges. A
    /// soft block holds its place until it has been fetched; where the file has no
    /// picture to show, `fallback` is drawn in the middle.
    Picture {
        path: PathBuf,
        fallback: Icon,
        color: Rgba,
        radius: f32,
        /// The side of the square the picture is to be fetched to fit in: large enough
        /// for it to reach across the box both ways.
        fetch: f32,
    },
    /// What is behind the window, blurred, under a tint.
    Glass {
        tint: Rgba,
        blur: f32,
        radius: f32,
        light: bool,
    },
}

/// How a group arrives when its key is new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enter {
    /// Fades in while rising and growing; `delay_ms` staggers a grid.
    Rise {
        delay_ms: u16,
    },
    Pop,
    Up,
    /// Comes down from just above its place: a window opening from the panel.
    Drop,
    /// Comes up from a little below as it fades in, and leaves the same way, unhurried:
    /// something that tells and goes, and is not to startle.
    Slide,
    Fade,
    GrowX,
    GrowY,
}

/// A one-shot effect, played when it first appears on a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fx {
    Die,
    Flash,
    Shake,
}

/// How a node reacts while the pointer is on its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverKind {
    /// Invisible until the owner is hovered.
    Highlight,
    /// Invisible until the owner is pressed.
    Press,
    /// Rises and grows on hover, shrinks on press.
    Lift,
    /// Invisible until the owner is hovered, and then grows into its place: a small thing
    /// that turns up on another.
    Pop,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub key: Key,
    pub group: usize,
    pub rect: Rect,
    pub paint: Paint,
    pub opacity: f32,
    pub hover: Option<(Target, HoverKind)>,
    /// Animate to a new position or size instead of jumping (the switch knob, the
    /// ground of a window that changes its size).
    pub glide: bool,
    /// Turns round and round for as long as it is shown: something is under way.
    pub spin: bool,
    /// Breathes: it stands in for something that has not arrived yet.
    pub pulse: bool,
    /// Runs out: from the moment it appears it shrinks towards its start, and is gone
    /// after this many milliseconds. The line that shows how long a toast will stay.
    pub drain_ms: u32,
}

/// A set of nodes that move, fade and clip together.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub key: Key,
    pub rect: Rect,
    pub clip: Option<usize>,
    pub enter: Option<Enter>,
    pub fx: Option<Fx>,
    /// Animate to a new place instead of jumping (folders changing their order).
    pub glide: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub target: Target,
    pub rect: Rect,
    pub clip: Option<usize>,
    /// Hovering this also counts as hovering the parent.
    pub parent: Option<Target>,
    /// Reports pointer position while the button is held (sliders).
    pub drag: bool,
    /// Can be picked up and carried to another place.
    pub grab: bool,
}

/// Where the native text field goes while something is being renamed.
#[derive(Clone, Debug, PartialEq)]
pub struct EditSlot {
    pub rect: Rect,
    pub text: String,
    pub style: TextStyle,
    pub centered: bool,
    pub fg: Rgba,
    pub bg: Rgba,
    /// The colour of the thin frame around the field: the accent, or a warning.
    pub border: Rgba,
    /// What is selected in the field: the ground under it, and its letters.
    pub select: Rgba,
    pub on_select: Rgba,
    /// The field has no frame of its own: it stands inside something drawn for it,
    /// of the colour of its ground.
    pub bare: bool,
    /// Words shown in the field while it holds none: what is typed there.
    pub hint: String,
}

/// What takes in the files that are let go over a place.
#[derive(Clone, Debug, PartialEq)]
pub enum DropInto {
    /// They go into this directory, the way they would in File Explorer.
    Dir(PathBuf),
    /// They are put on the panel: a folder as itself, a file as the folder it lies in.
    Panel,
}

/// A place that files can be dragged to and let go over.
#[derive(Clone, Debug, PartialEq)]
pub struct DropSpot {
    pub target: Target,
    pub rect: Rect,
    pub clip: Option<usize>,
    pub into: DropInto,
}

/// The scrollable area of a scene, if it has one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollInfo {
    /// Largest scroll offset.
    pub max: f32,
    /// Extent of the viewport along the scroll axis.
    pub page: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub size: Size,
    pub clips: Vec<Rect>,
    pub groups: Vec<Group>,
    pub nodes: Vec<Node>,
    /// Later hits are on top.
    pub hits: Vec<Hit>,
    /// Where files can be let go. Later ones are on top.
    pub drops: Vec<DropSpot>,
    pub edit: Option<EditSlot>,
    pub scroll: ScrollInfo,
    /// How the whole surface arrives when it goes from hidden to shown.
    pub enter: Option<Enter>,
    /// Which showing this is. A surface that is on screen and is given another one
    /// arrives again: the folder window going from one folder to the next. A surface
    /// that only moves or changes keeps its number, and simply moves.
    pub turn: u32,
}

impl Scene {
    /// The topmost hit under `at`, honouring clips.
    pub fn hit_at(&self, at: crate::geom::Point) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.rect.contains(at) && h.clip.is_none_or(|c| self.clips[c].contains(at)))
    }

    /// The topmost place under `at` that takes in files, honouring clips.
    pub fn drop_at(&self, at: crate::geom::Point) -> Option<&DropSpot> {
        self.drops.iter().rev().find(|d| d.rect.contains(at) && d.clip.is_none_or(|c| self.clips[c].contains(at)))
    }
}

/// Measures text the way the renderer will draw it.
pub trait TextMeasure {
    fn measure(&self, text: &str, style: TextStyle, max_width: Option<f32>) -> Size;
}

/// Assembles a scene. Parts of one target are numbered in the order they are added, so
/// keys stay stable as long as a view adds them in the same order.
pub struct Builder<'a> {
    pub pal: &'a Palette,
    pub measure: &'a dyn TextMeasure,
    scene: Scene,
    parts: HashMap<Target, u8>,
    decorations: u16,
    group: usize,
    generation: u32,
}

/// The whole-scene group every builder starts in.
pub const ROOT: usize = 0;

impl<'a> Builder<'a> {
    pub fn new(size: Size, pal: &'a Palette, measure: &'a dyn TextMeasure) -> Self {
        let mut builder = Self {
            pal,
            measure,
            scene: Scene { size, ..Scene::default() },
            parts: HashMap::new(),
            decorations: 0,
            group: ROOT,
            generation: 0,
        };
        let key = builder.deco_key();
        let root = Group { key, rect: Rect::new(0.0, 0.0, size.w, size.h), clip: None, enter: None, fx: None, glide: false };
        builder.scene.groups.push(root);
        builder
    }

    pub fn finish(self) -> Scene {
        self.scene
    }

    /// Marks `rect` as a place where files can be let go, and says what takes them.
    pub fn drop_spot(&mut self, target: &Target, rect: Rect, clip: Option<usize>, into: DropInto) {
        self.scene.drops.push(DropSpot { target: target.clone(), rect, clip, into });
    }

    pub fn set_scroll(&mut self, scroll: ScrollInfo) {
        self.scene.scroll = scroll;
    }

    pub fn set_enter(&mut self, enter: Enter) {
        self.scene.enter = Some(enter);
    }

    pub fn set_turn(&mut self, turn: u32) {
        self.scene.turn = turn;
    }

    pub fn set_edit(&mut self, edit: EditSlot) {
        self.scene.edit = Some(edit);
    }

    /// A place to type in. A shallow well is drawn for it in the glass of the window, lit
    /// round its edge in `edge`, and the field itself is laid in it with no ground of
    /// its own: the letters stand on whatever the window is made of, as every other
    /// word in it does.
    pub fn typing_field(&mut self, rect: Rect, text: &str, style: TextStyle, centered: bool, edge: Rgba) {
        let pal = self.pal;
        let radius = pal.control_radius.min(rect.h / 2.0);
        self.deco(rect, Paint::Fill { color: pal.well, radius });
        self.deco(rect, Paint::Stroke { color: edge, radius, width: 1.5 });
        self.set_edit(EditSlot {
            rect: rect.inset(1.0, 1.0),
            text: text.to_owned(),
            style,
            centered,
            fg: pal.fg,
            bg: pal.tint,
            border: edge,
            select: pal.accent_fill,
            on_select: pal.on_accent,
            bare: true,
            hint: String::new(),
        });
    }

    /// Keys made from here on belong to this generation.
    pub fn set_generation(&mut self, generation: u32) {
        self.generation = generation;
    }

    pub fn width(&self, text: &str, style: TextStyle) -> f32 {
        self.measure.measure(text, style, None).w.ceil()
    }

    fn key(&mut self, target: &Target) -> Key {
        let part = self.parts.entry(target.clone()).or_insert(0);
        let key = Key { target: target.clone(), part: *part, generation: self.generation };
        *part += 1;
        key
    }

    fn deco_key(&mut self) -> Key {
        let key = Key { target: Target::Deco(self.decorations), part: 0, generation: self.generation };
        self.decorations += 1;
        key
    }

    pub fn clip(&mut self, rect: Rect) -> usize {
        self.scene.clips.push(rect);
        self.scene.clips.len() - 1
    }

    /// Opens a group; nodes added until `end_group` belong to it.
    pub fn begin_group(&mut self, target: &Target, rect: Rect, clip: Option<usize>) -> &mut Group {
        let key = self.key(target);
        self.scene.groups.push(Group { key, rect, clip, enter: None, fx: None, glide: false });
        self.group = self.scene.groups.len() - 1;
        &mut self.scene.groups[self.group]
    }

    pub fn end_group(&mut self) {
        self.group = ROOT;
    }

    fn push(&mut self, key: Key, rect: Rect, paint: Paint) -> &mut Node {
        let group = self.group;
        self.scene.nodes.push(Node {
            key,
            group,
            rect,
            paint,
            opacity: 1.0,
            hover: None,
            glide: false,
            spin: false,
            pulse: false,
            drain_ms: 0,
        });
        let last = self.scene.nodes.len() - 1;
        &mut self.scene.nodes[last]
    }

    /// A painted thing nobody interacts with.
    pub fn deco(&mut self, rect: Rect, paint: Paint) -> &mut Node {
        let key = self.deco_key();
        self.push(key, rect, paint)
    }

    /// A painted part of `target`.
    pub fn part(&mut self, target: &Target, rect: Rect, paint: Paint) -> &mut Node {
        let key = self.key(target);
        self.push(key, rect, paint)
    }

    pub fn hit(&mut self, target: Target, rect: Rect, clip: Option<usize>) -> &mut Hit {
        self.scene.hits.push(Hit { target, rect, clip, parent: None, drag: false, grab: false });
        let last = self.scene.hits.len() - 1;
        &mut self.scene.hits[last]
    }

    /// The hit added last, for the rare caller that needs to adjust it.
    pub fn last_hit(&mut self) -> Option<&mut Hit> {
        self.scene.hits.last_mut()
    }

    /// Background of a pressable thing: its selected fill, its hover and press
    /// highlights, and the hit area.
    pub fn button(&mut self, target: &Target, rect: Rect, radius: f32, selected: bool, clip: Option<usize>) {
        let (hover, active, sel) = (self.pal.hover, self.pal.active, self.pal.selected);
        if selected {
            self.part(target, rect, Paint::Fill { color: sel, radius });
        }
        self.part(target, rect, Paint::Fill { color: hover, radius }).hover = Some((target.clone(), HoverKind::Highlight));
        self.part(target, rect, Paint::Fill { color: active, radius }).hover = Some((target.clone(), HoverKind::Press));
        self.hit(target.clone(), rect, clip);
    }

    /// An icon that lifts while `target` is hovered.
    pub fn lifting_icon(&mut self, target: &Target, rect: Rect, icon: Icon, color: Rgba, stroke: f32) {
        self.part(target, rect, Paint::Icon { icon, color, stroke }).hover = Some((target.clone(), HoverKind::Lift));
    }

    /// A single line of text, vertically centred in `rect`.
    pub fn label(&mut self, target: &Target, rect: Rect, text: &str, style: TextStyle, color: Rgba, align: HAlign) -> &mut Node {
        let line = Rect::new(rect.x, rect.y + ((rect.h - style.line()) / 2.0).round(), rect.w, style.line());
        self.part(target, line, Paint::Text { text: text.to_owned(), style, color, align, wrap: false })
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// Deterministic stand-in for DirectWrite: every character is 0.55 em wide.
    pub struct MonoMeasure;

    impl TextMeasure for MonoMeasure {
        fn measure(&self, text: &str, style: TextStyle, max_width: Option<f32>) -> Size {
            let width = text.chars().count() as f32 * style.size * 0.55;
            match max_width {
                Some(max) if width > max => Size::new(max, style.line() * (width / max).ceil()),
                _ => Size::new(width, style.line()),
            }
        }
    }

    impl Scene {
        pub fn has_hit(&self, target: &Target) -> bool {
            self.hits.iter().any(|h| &h.target == target)
        }

        pub fn hit_rect(&self, target: &Target) -> Rect {
            self.hits.iter().find(|h| &h.target == target).map(|h| h.rect).unwrap_or_else(|| panic!("no hit for {target:?}"))
        }

        pub fn texts(&self) -> Vec<&str> {
            self.nodes
                .iter()
                .filter_map(|n| match &n.paint {
                    Paint::Text { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect()
        }

        pub fn has_text(&self, wanted: &str) -> bool {
            self.texts().contains(&wanted)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::MonoMeasure;
    use super::*;
    use crate::config::Look;
    use crate::geom::Point;
    use crate::theme::{SystemLook, palette};

    fn pal() -> Palette {
        palette(&Look::default(), &SystemLook::default())
    }

    #[test]
    fn parts_of_one_target_get_distinct_stable_keys() {
        let pal = pal();
        let build = || {
            let mut b = Builder::new(Size::new(100.0, 40.0), &pal, &MonoMeasure);
            b.button(&Target::Gear, Rect::new(0.0, 0.0, 40.0, 40.0), 6.0, false, None);
            b.lifting_icon(&Target::Gear, Rect::new(10.0, 10.0, 20.0, 20.0), Icon::Tune, Rgba::WHITE, 1.8);
            b.finish()
        };
        let (first, second) = (build(), build());
        let keys: Vec<_> = first.nodes.iter().map(|n| n.key.clone()).collect();
        let unique: std::collections::HashSet<_> = keys.iter().cloned().collect();
        assert_eq!(unique.len(), keys.len());
        assert_eq!(first, second);
    }

    #[test]
    fn the_topmost_hit_wins() {
        let pal = pal();
        let mut b = Builder::new(Size::new(100.0, 100.0), &pal, &MonoMeasure);
        b.hit(Target::Flyout, Rect::new(0.0, 0.0, 100.0, 100.0), None);
        b.hit(Target::Back, Rect::new(10.0, 10.0, 20.0, 20.0), None);
        let scene = b.finish();
        assert_eq!(scene.hit_at(Point::new(15.0, 15.0)).map(|h| &h.target), Some(&Target::Back));
        assert_eq!(scene.hit_at(Point::new(50.0, 50.0)).map(|h| &h.target), Some(&Target::Flyout));
        assert_eq!(scene.hit_at(Point::new(150.0, 50.0)), None);
    }

    #[test]
    fn a_hit_scrolled_out_of_its_clip_cannot_be_reached() {
        let pal = pal();
        let mut b = Builder::new(Size::new(100.0, 100.0), &pal, &MonoMeasure);
        let viewport = b.clip(Rect::new(0.0, 0.0, 100.0, 50.0));
        b.hit(Target::Item("ниже".into()), Rect::new(0.0, 40.0, 100.0, 40.0), Some(viewport));
        let scene = b.finish();
        assert!(scene.hit_at(Point::new(10.0, 45.0)).is_some());
        assert!(scene.hit_at(Point::new(10.0, 60.0)).is_none());
    }

    #[test]
    fn a_new_generation_makes_new_keys_for_the_same_content() {
        let pal = pal();
        let key_at = |generation| {
            let mut b = Builder::new(Size::new(10.0, 10.0), &pal, &MonoMeasure);
            b.set_generation(generation);
            b.part(&Target::Back, Rect::default(), Paint::Fill { color: Rgba::WHITE, radius: 0.0 }).key.clone()
        };
        assert_ne!(key_at(1), key_at(2));
        assert_eq!(key_at(2), key_at(2));
    }
}
