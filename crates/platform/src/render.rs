//! Turns scenes into compositor visuals.
//!
//! Each render is diffed against the previous one by key: a node whose key and paint are
//! unchanged keeps its visual and is only moved; a new key gets a new visual, and a new
//! group plays its entrance. Every animation started here runs in the system compositor;
//! after the calls return this process does no per-frame work at all.
#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use loftbar_core::color::Rgba;
use loftbar_core::geom::{Rect, Size};
use loftbar_core::icons::{Icon, VIEW_BOX};
use loftbar_core::scene::{Enter, Fx, Group, HoverKind, Key, Node, Paint, ROOT, Scene};
use loftbar_core::target::Target;
use windows::Foundation::TimeSpan;
use windows::UI::Color;
use windows::UI::Composition::{
    AnimationIterationBehavior, CompositionEasingFunction, CompositionObject, CompositionRoundedRectangleGeometry, CompositionStretch,
    CompositionStrokeCap, CompositionStrokeLineJoin, Compositor, ContainerVisual, Visual,
};
use windows::core::{HSTRING, Interface};
use windows_numerics::{Vector2, Vector3};

use crate::error::Result;
use crate::gfx::{Gfx, TextRun};
use crate::shell::{MAX_ICON, MAX_THUMBNAIL};

/// The curves of the design, as CSS writes them.
#[derive(Clone, Copy)]
enum Ease {
    /// `cubic-bezier(.2,.8,.2,1)`: quick out, soft landing. Nearly everything.
    Standard,
    /// `cubic-bezier(.2,.9,.3,1.2)`: overshoots slightly. Dialogs and toasts.
    Springy,
    /// `ease-in`: for things that leave.
    In,
    Linear,
}

/// How long a change takes, how long it waits before starting, and its curve.
#[derive(Clone, Copy)]
struct Tween {
    ms: u64,
    delay: u64,
    ease: Ease,
}

impl Tween {
    const fn new(ms: u64, ease: Ease) -> Self {
        Self { ms, delay: 0, ease }
    }

    const fn after(self, delay: u64) -> Self {
        Self { delay, ..self }
    }
}

const HOVER_MS: u64 = 150;
const LIFT_MS: u64 = 220;
const POP_MS: u64 = 200;
/// How small a thing that pops up is before it does, against its full size.
const POP_FROM: f32 = 0.5;
const GLIDE_MS: u64 = 220;
const FLASH_MS: u64 = 1100;
/// One turn of something that spins while work is under way.
const SPIN_MS: u64 = 900;
/// How long a stand-in for an icon keeps out of sight, giving the icon time to arrive.
const STAND_IN_AFTER_MS: u64 = 220;
/// One breath of a stand-in for something that has not arrived yet.
const PULSE_MS: u64 = 1300;
/// How long a window's ground takes to reach a new size.
pub(crate) const RESIZE_MS: u64 = 240;
/// How long a window takes to fade away.
pub(crate) const EXIT_MS: u64 = 130;
/// How long something that slid in takes to slide away again.
pub(crate) const SLIDE_EXIT_MS: u64 = 260;

fn color(c: Rgba) -> Color {
    Color { A: (c.a.clamp(0.0, 1.0) * 255.0).round() as u8, R: c.r, G: c.g, B: c.b }
}

fn span(ms: u64) -> TimeSpan {
    // Composition counts time in 100-nanosecond ticks.
    TimeSpan { duration: Duration::from_millis(ms.max(1)).as_nanos() as i64 / 100 }
}

struct GroupVisual {
    visual: ContainerVisual,
    /// Where the group rests inside its parent, in pixels.
    home: Vector3,
    fx: Option<Fx>,
    /// The highlight of a flash, kept so that it survives re-parenting.
    flash: Option<Visual>,
}

/// The rounded outline a visual is drawn or clipped by, and how much smaller than the
/// visual it is on each axis.
type Outline = (CompositionRoundedRectangleGeometry, f32);

struct NodeVisual {
    visual: Visual,
    node: Node,
    /// Where the visual rests inside its parent, in pixels.
    home: Vector3,
    /// A stand-in is shown while the file's own icon is being fetched.
    awaits_icon: bool,
    /// Kept so that the visual can change its size without being made anew.
    outline: Option<Outline>,
}

pub(crate) struct Renderer {
    root: ContainerVisual,
    scale: f32,
    groups: HashMap<Key, GroupVisual>,
    nodes: HashMap<Key, NodeVisual>,
    /// Clip containers of the last render. They are rebuilt every time.
    layers: Vec<ContainerVisual>,
    /// For each hit that has one, the hit it belongs to.
    parents: HashMap<Target, Target>,
    hovered: Option<Target>,
    pressed: Option<Target>,
}

/// Starts animations on one compositor, or applies end values at once when motion is off.
struct Motion<'a> {
    compositor: &'a Compositor,
    on: bool,
}

impl Motion<'_> {
    fn easing(&self, ease: Ease) -> Result<CompositionEasingFunction> {
        let bezier = |a: (f32, f32), b: (f32, f32)| {
            self.compositor.CreateCubicBezierEasingFunction(Vector2::new(a.0, a.1), Vector2::new(b.0, b.1))?.cast()
        };
        Ok(match ease {
            Ease::Standard => bezier((0.2, 0.8), (0.2, 1.0))?,
            Ease::Springy => bezier((0.2, 0.9), (0.3, 1.2))?,
            Ease::In => bezier((0.42, 0.0), (1.0, 1.0))?,
            Ease::Linear => self.compositor.CreateLinearEasingFunction()?.cast()?,
        })
    }

    /// Animates a scalar property to `to`, from `from` if given, else from where it is.
    fn scalar(&self, visual: &Visual, property: &str, from: Option<f32>, to: f32, tween: Tween) -> Result<()> {
        if !self.on {
            return match property {
                "Opacity" => Ok(visual.SetOpacity(to)?),
                _ => Ok(visual.SetRotationAngleInDegrees(to)?),
            };
        }
        let animation = self.compositor.CreateScalarKeyFrameAnimation()?;
        if let Some(from) = from {
            // An animation takes hold a frame after the visual is first drawn. Until then
            // the visual has to stand where the animation starts: left where it ends, it
            // shows there for that one frame, a flash before every entrance.
            match property {
                "Opacity" => visual.SetOpacity(from)?,
                _ => visual.SetRotationAngleInDegrees(from)?,
            }
            animation.InsertKeyFrame(0.0, from)?;
        }
        animation.InsertKeyFrameWithEasingFunction(1.0, to, &self.easing(tween.ease)?)?;
        animation.SetDuration(span(tween.ms))?;
        animation.SetDelayTime(span(tween.delay))?;
        Ok(visual.StartAnimation(&HSTRING::from(property), &animation)?)
    }

    fn vector(&self, visual: &Visual, property: &str, from: Option<Vector3>, to: Vector3, tween: Tween) -> Result<()> {
        if !self.on {
            return match property {
                "Offset" => Ok(visual.SetOffset(to)?),
                _ => Ok(visual.SetScale(to)?),
            };
        }
        let animation = self.compositor.CreateVector3KeyFrameAnimation()?;
        if let Some(from) = from {
            // As for a scalar: where it starts is where it stands until it starts.
            match property {
                "Offset" => visual.SetOffset(from)?,
                _ => visual.SetScale(from)?,
            }
            animation.InsertKeyFrame(0.0, from)?;
        }
        animation.InsertKeyFrameWithEasingFunction(1.0, to, &self.easing(tween.ease)?)?;
        animation.SetDuration(span(tween.ms))?;
        animation.SetDelayTime(span(tween.delay))?;
        Ok(visual.StartAnimation(&HSTRING::from(property), &animation)?)
    }
}

impl Motion<'_> {
    /// Takes the "Size" of a visual or of a geometry to `to`.
    fn size(&self, object: &CompositionObject, to: Vector2) -> Result<()> {
        let animation = self.compositor.CreateVector2KeyFrameAnimation()?;
        animation.InsertKeyFrameWithEasingFunction(1.0, to, &self.easing(Ease::Standard)?)?;
        animation.SetDuration(span(RESIZE_MS))?;
        Ok(object.StartAnimation(&HSTRING::from("Size"), &animation)?)
    }
}

fn uniform(scale: f32) -> Vector3 {
    Vector3::new(scale, scale, 1.0)
}

impl Renderer {
    pub fn new(root: ContainerVisual, scale: f32) -> Self {
        Self {
            root,
            scale,
            groups: HashMap::new(),
            nodes: HashMap::new(),
            layers: Vec::new(),
            parents: HashMap::new(),
            hovered: None,
            pressed: None,
        }
    }

    pub fn set_scale(&mut self, scale: f32) {
        if self.scale != scale {
            self.scale = scale;
            // Everything was built for the old pixel density.
            self.groups.clear();
            self.nodes.clear();
        }
    }

    /// Forgets everything shown, so the next scene arrives as new.
    pub fn clear(&mut self) -> Result<()> {
        self.root.Children()?.RemoveAll()?;
        self.groups.clear();
        self.nodes.clear();
        self.layers.clear();
        self.parents.clear();
        (self.hovered, self.pressed) = (None, None);
        Ok(())
    }

    fn px(&self, dip: f32) -> f32 {
        (dip * self.scale).round()
    }

    /// The side, in pixels, of the square a whole picture is fetched to fit in, for one
    /// that is to be `fetch` DIPs on its longer side: no more than the shell is asked for.
    fn picture_px(&self, fetch: f32) -> u32 {
        (self.px(fetch) as u32).clamp(8, MAX_THUMBNAIL)
    }

    /// The side, in pixels, an icon is fetched at for a box of `size`: the box's own,
    /// and no more than the shell is asked for. The largest icons on a dense screen are
    /// drawn from the largest there is.
    fn icon_px(size: Vector2) -> u32 {
        (size.x as u32).min(MAX_ICON)
    }

    fn size_px(&self, size: Size) -> Vector2 {
        Vector2::new(self.px(size.w).max(1.0), self.px(size.h).max(1.0))
    }

    /// Slides a surface's content to `to`, after `delay` milliseconds.
    pub fn slide(&self, gfx: &Gfx, content: &ContainerVisual, to: Vector3, ms: u32, delay: u32, on: bool) -> Result<()> {
        let motion = Motion { compositor: gfx.compositor(), on };
        motion.vector(&content.cast()?, "Offset", None, to, Tween::new(u64::from(ms), Ease::Standard).after(u64::from(delay)))
    }

    /// Plays the entrance of a whole surface on its root.
    /// Puts the root back as it rests: fully there, in its place, at its size. A window
    /// that faded away is left transparent, and must not come back that way.
    pub fn reset_root(&self) -> Result<()> {
        let visual: Visual = self.root.cast()?;
        for property in ["Opacity", "Offset", "Scale"] {
            visual.StopAnimation(&HSTRING::from(property))?;
        }
        visual.SetOpacity(1.0)?;
        visual.SetOffset(Vector3::zero())?;
        Ok(visual.SetScale(uniform(1.0))?)
    }

    /// Fades a whole surface away, sinking a little.
    /// A surface on its way out is wanted after all: it comes back to where it stood,
    /// from wherever its leaving had got to.
    pub fn stay(&self, gfx: &Gfx) -> Result<()> {
        let visual: Visual = self.root.cast()?;
        let motion = Motion { compositor: gfx.compositor(), on: true };
        motion.scalar(&visual, "Opacity", None, 1.0, Tween::new(90, Ease::Standard))?;
        motion.vector(&visual, "Offset", None, Vector3::zero(), Tween::new(90, Ease::Standard))
    }

    /// Fades a whole surface away, sinking a little: over `ms` milliseconds, by `sink`
    /// DIPs.
    pub fn leave_scene(&self, gfx: &Gfx, ms: u64, sink: f32) -> Result<()> {
        let visual: Visual = self.root.cast()?;
        let motion = Motion { compositor: gfx.compositor(), on: true };
        motion.scalar(&visual, "Opacity", None, 0.0, Tween::new(ms, Ease::In))?;
        motion.vector(&visual, "Offset", None, Vector3::new(0.0, self.px(sink), 0.0), Tween::new(ms, Ease::In))
    }

    /// Turns a visual about its middle for as long as it is there.
    fn spin(&self, motion: &Motion, visual: &Visual, size: Vector2) -> Result<()> {
        visual.SetCenterPoint(Vector3::new(size.x / 2.0, size.y / 2.0, 0.0))?;
        if !motion.on {
            return Ok(());
        }
        let turn = motion.compositor.CreateScalarKeyFrameAnimation()?;
        turn.InsertKeyFrame(0.0, 0.0)?;
        turn.InsertKeyFrameWithEasingFunction(1.0, 360.0, &motion.easing(Ease::Linear)?)?;
        turn.SetDuration(span(SPIN_MS))?;
        turn.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        Ok(visual.StartAnimation(&HSTRING::from("RotationAngleInDegrees"), &turn)?)
    }

    /// Lets a visual breathe for as long as it is there, starting unseen and only after
    /// `delay` milliseconds: what it stands in for usually arrives before that.
    fn pulse(&self, motion: &Motion, visual: &Visual, rest: f32, delay: u64) -> Result<()> {
        if !motion.on {
            return Ok(());
        }
        if delay > 0 {
            visual.SetOpacity(0.0)?;
        }
        let breath = motion.compositor.CreateScalarKeyFrameAnimation()?;
        breath.SetDelayTime(span(delay))?;
        breath.InsertKeyFrame(0.0, rest)?;
        breath.InsertKeyFrameWithEasingFunction(0.5, rest * 0.4, &motion.easing(Ease::Linear)?)?;
        breath.InsertKeyFrameWithEasingFunction(1.0, rest, &motion.easing(Ease::Linear)?)?;
        breath.SetDuration(span(PULSE_MS))?;
        breath.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        Ok(visual.StartAnimation(&HSTRING::from("Opacity"), &breath)?)
    }

    /// Takes a visual, and the outline it is drawn by, to a new size.
    fn resize(&self, motion: &Motion, visual: &Visual, outline: Option<&Outline>, size: Vector2) -> Result<()> {
        let inner = |inset: f32| Vector2::new((size.x - inset).max(0.0), (size.y - inset).max(0.0));
        if !motion.on {
            visual.SetSize(size)?;
            return outline.map_or(Ok(()), |(geometry, inset)| Ok(geometry.SetSize(inner(*inset))?));
        }
        motion.size(&visual.cast()?, size)?;
        outline.map_or(Ok(()), |(geometry, inset)| motion.size(&geometry.cast()?, inner(*inset)))
    }

    pub fn enter_scene(&self, gfx: &Gfx, enter: Enter, size: Size, on: bool) -> Result<()> {
        self.reset_root()?;
        let visual: Visual = self.root.cast()?;
        let px = self.size_px(size);
        self.play_enter(&Motion { compositor: gfx.compositor(), on }, &visual, enter, Vector3::zero(), px)
    }

    pub fn render(&mut self, gfx: &Gfx, scene: &Scene, motion: bool) -> Result<()> {
        let compositor = gfx.compositor();
        let motion = Motion { compositor, on: motion };

        // Take the tree apart; visuals that survive are put back in the new order.
        self.root.Children()?.RemoveAll()?;
        for layer in self.layers.drain(..) {
            layer.Children()?.RemoveAll()?;
        }
        for group in self.groups.values() {
            group.visual.Children()?.RemoveAll()?;
        }
        self.parents = scene.hits.iter().filter_map(|h| Some((h.target.clone(), h.parent.clone()?))).collect();

        let mut containers: Vec<Option<ContainerVisual>> = vec![None; scene.groups.len()];
        for (index, group) in scene.groups.iter().enumerate().skip(ROOT + 1) {
            containers[index] = Some(self.group_visual(&motion, group, &scene.clips)?);
        }

        let mut attached = vec![false; scene.groups.len()];
        let mut layer: Option<(usize, ContainerVisual)> = None;
        let mut live = HashSet::with_capacity(scene.nodes.len());
        for node in &scene.nodes {
            let group = &scene.groups[node.group];
            let visual = self.node_visual(gfx, &motion, node, group)?;
            live.insert(node.key.clone());
            let Some(container) = &containers[node.group] else {
                // A node of the root group: straight onto the surface.
                self.root.Children()?.InsertAtTop(&visual)?;
                layer = None;
                continue;
            };
            if !attached[node.group] {
                attached[node.group] = true;
                match group.clip {
                    // Clipped groups in a row share one clip container, which does not
                    // animate: a group's own motion must not drag the clip along.
                    Some(clip) => {
                        if layer.as_ref().is_none_or(|(current, _)| *current != clip) {
                            let fresh = self.clip_layer(compositor, scene.clips[clip])?;
                            self.root.Children()?.InsertAtTop(&fresh)?;
                            self.layers.push(fresh.clone());
                            layer = Some((clip, fresh));
                        }
                        if let Some((_, current)) = &layer {
                            current.Children()?.InsertAtTop(container)?;
                        }
                    }
                    None => {
                        self.root.Children()?.InsertAtTop(container)?;
                        layer = None;
                    }
                }
                if let Some(flash) = self.groups.get(&group.key).and_then(|g| g.flash.as_ref()) {
                    container.Children()?.InsertAtTop(flash)?;
                }
            }
            container.Children()?.InsertAtTop(&visual)?;
        }

        self.nodes.retain(|key, _| live.contains(key));
        let groups: HashSet<&Key> = scene.groups.iter().map(|g| &g.key).collect();
        self.groups.retain(|key, _| groups.contains(key));
        Ok(())
    }

    /// A container that clips to `clip` and sits at the surface origin, so that the
    /// groups inside keep their scene coordinates.
    fn clip_layer(&self, compositor: &Compositor, clip: Rect) -> Result<ContainerVisual> {
        let layer = compositor.CreateContainerVisual()?;
        layer.SetOffset(Vector3::new(self.px(clip.x), self.px(clip.y), 0.0))?;
        layer.SetSize(self.size_px(clip.size()))?;
        layer.SetClip(&compositor.CreateInsetClip()?)?;
        Ok(layer)
    }

    /// The container of a group, placed where the group rests. A group seen for the
    /// first time plays its entrance; one whose effect changed plays the effect.
    fn group_visual(&mut self, motion: &Motion, group: &Group, clips: &[Rect]) -> Result<ContainerVisual> {
        let size = self.size_px(group.rect.size());
        // Inside a clip layer, positions are relative to the layer's corner.
        let origin = group.clip.map_or(Rect::default(), |c| clips[c]);
        let home = Vector3::new(self.px(group.rect.x) - self.px(origin.x), self.px(group.rect.y) - self.px(origin.y), 0.0);

        if let Some(held) = self.groups.get_mut(&group.key) {
            let container = held.visual.clone();
            container.SetSize(size)?;
            // Only when it really moved: setting a property stops its animation, and a
            // group may still be on its way in.
            if held.home != home {
                held.home = home;
                if group.glide {
                    motion.vector(&container.cast()?, "Offset", None, home, Tween::new(GLIDE_MS, Ease::Standard))?;
                } else {
                    container.SetOffset(home)?;
                }
            }
            if std::mem::replace(&mut held.fx, group.fx) != group.fx {
                self.play_fx(motion, group, size)?;
            }
            return Ok(container);
        }
        let container = motion.compositor.CreateContainerVisual()?;
        container.SetSize(size)?;
        container.SetOffset(home)?;
        self.groups.insert(group.key.clone(), GroupVisual { visual: container.clone(), home, fx: group.fx, flash: None });
        if let Some(enter) = group.enter {
            self.play_enter(motion, &container.cast()?, enter, home, size)?;
        }
        if group.fx.is_some() {
            self.play_fx(motion, group, size)?;
        }
        Ok(container)
    }

    fn play_enter(&self, motion: &Motion, visual: &Visual, enter: Enter, home: Vector3, size: Vector2) -> Result<()> {
        if !motion.on {
            return Ok(());
        }
        let centre = Vector3::new(size.x / 2.0, size.y / 2.0, 0.0);
        let below = |by: f32| Vector3::new(home.x, home.y + self.px(by), 0.0);
        let fade = |tween| motion.scalar(visual, "Opacity", Some(0.0), 1.0, tween);
        match enter {
            // Quiet: a short way up while it fades in, and no change of size. A window
            // full of these arriving together must read as one movement.
            Enter::Rise { delay_ms } => {
                let delay = u64::from(delay_ms);
                fade(Tween::new(220, Ease::Standard).after(delay))?;
                motion.vector(visual, "Offset", Some(below(6.0)), home, Tween::new(260, Ease::Standard).after(delay))
            }
            // A menu unrolls from its top edge: a short way down as it fades in, growing
            // the last few per cent of its height. No spring: a list is to be read at once.
            Enter::Pop => {
                visual.SetCenterPoint(Vector3::zero())?;
                fade(Tween::new(130, Ease::Linear))?;
                motion.vector(visual, "Offset", Some(below(-5.0)), home, Tween::new(200, Ease::Standard))?;
                motion.vector(visual, "Scale", Some(Vector3::new(1.0, 0.96, 1.0)), uniform(1.0), Tween::new(200, Ease::Standard))
            }
            Enter::Up => {
                visual.SetCenterPoint(centre)?;
                fade(Tween::new(240, Ease::Linear))?;
                motion.vector(visual, "Offset", Some(below(18.0)), home, Tween::new(340, Ease::Springy))?;
                motion.vector(visual, "Scale", Some(uniform(0.94)), uniform(1.0), Tween::new(340, Ease::Springy))
            }
            // Comes down a little as it fades in. No spring and no change of size: what
            // is inside arrives at the same time and must not be shaken about.
            Enter::Drop => {
                fade(Tween::new(170, Ease::Linear))?;
                motion.vector(visual, "Offset", Some(below(-8.0)), home, Tween::new(240, Ease::Standard))
            }
            Enter::Slide => {
                fade(Tween::new(240, Ease::Linear))?;
                motion.vector(visual, "Offset", Some(below(18.0)), home, Tween::new(360, Ease::Standard))
            }
            Enter::Fade => fade(Tween::new(180, Ease::Linear)),
            Enter::GrowX => {
                visual.SetCenterPoint(centre)?;
                motion.vector(visual, "Scale", Some(Vector3::new(0.0, 1.0, 1.0)), uniform(1.0), Tween::new(280, Ease::Standard))
            }
            Enter::GrowY => {
                visual.SetCenterPoint(centre)?;
                motion.vector(visual, "Scale", Some(Vector3::new(1.0, 0.0, 1.0)), uniform(1.0), Tween::new(280, Ease::Standard))
            }
        }
    }

    fn play_fx(&mut self, motion: &Motion, group: &Group, size: Vector2) -> Result<()> {
        let Some(held) = self.groups.get_mut(&group.key) else { return Ok(()) };
        let visual: Visual = held.visual.cast()?;
        visual.SetCenterPoint(Vector3::new(size.x / 2.0, size.y / 2.0, 0.0))?;
        match group.fx {
            Some(Fx::Die) => {
                motion.scalar(&visual, "Opacity", None, 0.0, Tween::new(240, Ease::In))?;
                motion.scalar(&visual, "RotationAngleInDegrees", None, -4.0, Tween::new(240, Ease::In))?;
                motion.vector(&visual, "Scale", None, uniform(0.55), Tween::new(240, Ease::In))?;
            }
            Some(Fx::Flash) if motion.on => {
                let glow = motion.compositor.CreateSpriteVisual()?;
                glow.SetSize(size)?;
                glow.SetBrush(&motion.compositor.CreateColorBrushWithColor(Color { A: 128, R: 157, G: 184, B: 255 })?)?;
                let glow: Visual = glow.cast()?;
                motion.scalar(&glow, "Opacity", Some(1.0), 0.0, Tween::new(FLASH_MS, Ease::Standard))?;
                motion.vector(&visual, "Scale", Some(uniform(1.07)), uniform(1.0), Tween::new(FLASH_MS, Ease::Standard))?;
                held.flash = Some(glow);
            }
            Some(Fx::Shake) if motion.on => {
                let home = held.home;
                let shake = motion.compositor.CreateVector3KeyFrameAnimation()?;
                let nudge = |by: f32| Vector3::new(home.x + self.scale * by, home.y, 0.0);
                shake.InsertKeyFrame(0.25, nudge(-4.0))?;
                shake.InsertKeyFrame(0.75, nudge(4.0))?;
                shake.InsertKeyFrame(1.0, home)?;
                shake.SetDuration(span(300))?;
                visual.StartAnimation(&HSTRING::from("Offset"), &shake)?;
            }
            Some(Fx::Flash | Fx::Shake) => {}
            None => {
                // An effect was withdrawn (a delete that failed): back to rest.
                visual.SetOpacity(1.0)?;
                visual.SetRotationAngleInDegrees(0.0)?;
                visual.SetScale(uniform(1.0))?;
                held.flash = None;
            }
        }
        Ok(())
    }

    // ── Nodes ───────────────────────────────────────────────────────────────────

    fn is_active(&self, owner: &Target, kind: HoverKind) -> bool {
        let hovering = |t: &Option<Target>| t.as_ref().is_some_and(|t| t == owner || self.parents.get(t) == Some(owner));
        match kind {
            HoverKind::Highlight | HoverKind::Pop => hovering(&self.hovered),
            HoverKind::Press => self.pressed.as_ref() == Some(owner),
            HoverKind::Lift => hovering(&self.hovered) || self.pressed.as_ref() == Some(owner),
        }
    }

    /// Opacity a node rests at, given what the pointer is doing.
    fn resting_opacity(&self, node: &Node) -> f32 {
        match &node.hover {
            Some((owner, kind @ (HoverKind::Highlight | HoverKind::Press | HoverKind::Pop))) if !self.is_active(owner, *kind) => 0.0,
            _ => node.opacity,
        }
    }

    fn node_visual(&mut self, gfx: &Gfx, motion: &Motion, node: &Node, group: &Group) -> Result<Visual> {
        let home = Vector3::new(self.px(node.rect.x) - self.px(group.rect.x), self.px(node.rect.y) - self.px(group.rect.y), 0.0);
        let opacity = self.resting_opacity(node);
        let icon_ready = match &node.paint {
            Paint::FileIcon { path, thumb, .. } => gfx.has_file_icon(path, Self::icon_px(self.size_px(node.rect.size())), *thumb),
            Paint::Picture { path, fetch, .. } => {
                let px = self.picture_px(*fetch);
                gfx.has_file_picture(path, px) || gfx.lacks_file_picture(path, px)
            }
            _ => true,
        };
        // A node that glides keeps its visual through a change of size; any other is
        // painted anew at the new size.
        let resizable = node.glide && matches!(node.paint, Paint::Fill { .. } | Paint::Stroke { .. } | Paint::Glass { .. });
        if let Some(held) = self.nodes.get_mut(&node.key)
            && held.node.paint == node.paint
            && (resizable || held.node.rect.size() == node.rect.size())
            && !(held.awaits_icon && icon_ready)
        {
            let visual = held.visual.clone();
            let moved = held.home != home;
            let resized = held.node.rect.size() != node.rect.size();
            let refaded = held.node.opacity != node.opacity || held.node.hover != node.hover;
            let outline = held.outline.clone();
            held.home = home;
            held.node = node.clone();
            if resized {
                self.resize(motion, &visual, outline.as_ref(), self.size_px(node.rect.size()))?;
            }
            if moved && node.glide {
                motion.vector(&visual, "Offset", None, home, Tween::new(GLIDE_MS, Ease::Standard))?;
            } else if moved {
                visual.SetOffset(home)?;
            }
            if refaded {
                visual.SetOpacity(opacity)?;
            }
            return Ok(visual);
        }
        // The picture this node waited for has come: it fades in where the stand-in was.
        let arrived = icon_ready && self.nodes.get(&node.key).is_some_and(|held| held.awaits_icon);
        let mut outline = None;
        let visual = self.paint(gfx, node, &mut outline)?;
        visual.SetOffset(home)?;
        visual.SetOpacity(opacity)?;
        match &node.paint {
            _ if node.pulse => self.pulse(motion, &visual, opacity, 0)?,
            // A stand-in keeps out of sight for a moment: most icons arrive at once,
            // and one thing shown and then swapped for another is a flicker.
            Paint::FileIcon { thumb: true, .. } | Paint::Picture { .. } if !icon_ready => {
                self.pulse(motion, &visual, opacity, STAND_IN_AFTER_MS)?;
            }
            Paint::FileIcon { .. } if !icon_ready && motion.on => {
                visual.SetOpacity(0.0)?;
                motion.scalar(&visual, "Opacity", Some(0.0), opacity, Tween::new(160, Ease::Linear).after(STAND_IN_AFTER_MS))?;
            }
            Paint::FileIcon { .. } | Paint::Picture { .. } if arrived => {
                motion.scalar(&visual, "Opacity", Some(0.0), opacity, Tween::new(150, Ease::Linear))?;
            }
            _ => {}
        }
        if matches!(node.hover, Some((_, HoverKind::Lift | HoverKind::Pop))) {
            let size = self.size_px(node.rect.size());
            visual.SetCenterPoint(Vector3::new(size.x / 2.0, size.y / 2.0, 0.0))?;
        }
        if let Some((owner, HoverKind::Pop)) = &node.hover
            && !self.is_active(owner, HoverKind::Pop)
        {
            // Small while out of sight, so that it has something to grow from.
            visual.SetScale(uniform(POP_FROM))?;
        }
        if node.spin {
            self.spin(motion, &visual, self.size_px(node.rect.size()))?;
        }
        if node.drain_ms > 0 && motion.on {
            // Towards its start: the scaling is about the origin, which is where it begins.
            let gone = Vector3::new(0.0, 1.0, 1.0);
            motion.vector(&visual, "Scale", Some(uniform(1.0)), gone, Tween::new(u64::from(node.drain_ms), Ease::Linear))?;
        }
        let held = NodeVisual { visual: visual.clone(), node: node.clone(), home, awaits_icon: !icon_ready, outline };
        self.nodes.insert(node.key.clone(), held);
        Ok(visual)
    }

    /// A stroke icon filling a box of `size` pixels.
    fn icon(&self, gfx: &Gfx, icon: Icon, ink: Rgba, stroke: f32, size: Vector2) -> Result<Visual> {
        let c = gfx.compositor();
        let geometry = c.CreatePathGeometryWithPath(&gfx.icon_path(icon)?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&geometry)?;
        shape.SetStrokeBrush(&c.CreateColorBrushWithColor(color(ink))?)?;
        // In view-box units: the stroke scales with the icon, as in SVG.
        shape.SetStrokeThickness(stroke)?;
        shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
        shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
        shape.SetStrokeLineJoin(CompositionStrokeLineJoin::Round)?;
        shape.SetScale(Vector2::new(size.x / VIEW_BOX, size.y / VIEW_BOX))?;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(size)?;
        visual.Shapes()?.Append(&shape)?;
        Ok(visual.cast()?)
    }

    /// A rounded rectangle of one colour filling a box of `size` pixels.
    fn rounded_fill(
        &self,
        c: &Compositor,
        fill: Rgba,
        radius: f32,
        size: Vector2,
    ) -> Result<(Visual, CompositionRoundedRectangleGeometry)> {
        let geometry = c.CreateRoundedRectangleGeometry()?;
        geometry.SetSize(size)?;
        let r = self.px(radius).min(size.x / 2.0).min(size.y / 2.0);
        geometry.SetCornerRadius(Vector2::new(r, r))?;
        let shape = c.CreateSpriteShapeWithGeometry(&geometry)?;
        shape.SetFillBrush(&c.CreateColorBrushWithColor(color(fill))?)?;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(size)?;
        visual.Shapes()?.Append(&shape)?;
        Ok((visual.cast()?, geometry))
    }

    /// The visual of a node. `outline` is given the rounded shape it is drawn by, if any.
    fn paint(&self, gfx: &Gfx, node: &Node, outline: &mut Option<Outline>) -> Result<Visual> {
        let c = gfx.compositor();
        let size = self.size_px(node.rect.size());
        match &node.paint {
            Paint::Fill { color: fill, radius } if *radius <= 0.0 => {
                let sprite = c.CreateSpriteVisual()?;
                sprite.SetSize(size)?;
                sprite.SetBrush(&c.CreateColorBrushWithColor(color(*fill))?)?;
                Ok(sprite.cast()?)
            }
            Paint::Fill { color: fill, radius } => {
                let (visual, geometry) = self.rounded_fill(c, *fill, *radius, size)?;
                *outline = Some((geometry, 0.0));
                Ok(visual)
            }
            Paint::Gradient { stops, down, radius } => {
                let brush = c.CreateLinearGradientBrush()?;
                // From one side of what is painted to the other, whatever its size.
                brush.SetStartPoint(Vector2::zero())?;
                brush.SetEndPoint(if *down { Vector2::new(0.0, 1.0) } else { Vector2::new(1.0, 0.0) })?;
                for (offset, stop) in stops {
                    brush.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(*offset, color(*stop))?)?;
                }
                let geometry = c.CreateRoundedRectangleGeometry()?;
                geometry.SetSize(size)?;
                let r = self.px(*radius).min(size.x / 2.0).min(size.y / 2.0);
                geometry.SetCornerRadius(Vector2::new(r, r))?;
                let shape = c.CreateSpriteShapeWithGeometry(&geometry)?;
                shape.SetFillBrush(&brush)?;
                let visual = c.CreateShapeVisual()?;
                visual.SetSize(size)?;
                visual.Shapes()?.Append(&shape)?;
                Ok(visual.cast()?)
            }
            Paint::Stroke { color: ink, radius, width } => {
                let line = (width * self.scale).max(1.0);
                let geometry = c.CreateRoundedRectangleGeometry()?;
                geometry.SetOffset(Vector2::new(line / 2.0, line / 2.0))?;
                geometry.SetSize(Vector2::new((size.x - line).max(0.0), (size.y - line).max(0.0)))?;
                let r = (self.px(*radius) - line / 2.0).clamp(0.0, size.x.min(size.y) / 2.0);
                geometry.SetCornerRadius(Vector2::new(r, r))?;
                let shape = c.CreateSpriteShapeWithGeometry(&geometry)?;
                shape.SetStrokeBrush(&c.CreateColorBrushWithColor(color(*ink))?)?;
                shape.SetStrokeThickness(line)?;
                let visual = c.CreateShapeVisual()?;
                visual.SetSize(size)?;
                visual.Shapes()?.Append(&shape)?;
                *outline = Some((geometry, line));
                Ok(visual.cast()?)
            }
            Paint::Icon { icon, color: ink, stroke } => self.icon(gfx, *icon, *ink, *stroke, size),
            Paint::FileIcon { path, fallback, color: ink, thumb } => match gfx.file_icon(path, Self::icon_px(size), *thumb) {
                Some(brush) => {
                    let sprite = c.CreateSpriteVisual()?;
                    sprite.SetSize(size)?;
                    sprite.SetBrush(&brush)?;
                    Ok(sprite.cast()?)
                }
                // A picture on its way: a soft square holds its place.
                None if *thumb && !gfx.lacks_file_icon(path, Self::icon_px(size)) => {
                    Ok(self.rounded_fill(c, ink.alpha(0.16), 5.0, size)?.0)
                }
                // Not fetched yet, or the file has none: the icon of its kind stands in,
                // drawn a little smaller, as the stroke icons are everywhere else.
                None => {
                    let inner = Vector2::new((size.x * 0.875).round(), (size.y * 0.875).round());
                    let stand_in = self.icon(gfx, *fallback, *ink, 1.5, inner)?;
                    stand_in.SetOffset(Vector3::new(((size.x - inner.x) / 2.0).round(), ((size.y - inner.y) / 2.0).round(), 0.0))?;
                    let holder = c.CreateContainerVisual()?;
                    holder.SetSize(size)?;
                    holder.Children()?.InsertAtTop(&stand_in)?;
                    Ok(holder.cast()?)
                }
            },
            Paint::Picture { path, fallback, color: ink, radius, fetch } => {
                let px = self.picture_px(*fetch);
                match gfx.file_picture(path, px) {
                    Some(brush) => {
                        // A brush of its own over the same pixels: this one fills its box
                        // to the edges, and the one kept for the file goes on fitting
                        // inside whatever else shows it.
                        let filling = c.CreateSurfaceBrushWithSurface(&brush.Surface()?)?;
                        filling.SetStretch(CompositionStretch::UniformToFill)?;
                        let sprite = c.CreateSpriteVisual()?;
                        sprite.SetSize(size)?;
                        sprite.SetBrush(&filling)?;
                        let corners = c.CreateRoundedRectangleGeometry()?;
                        corners.SetSize(size)?;
                        let r = self.px(*radius).min(size.x / 2.0).min(size.y / 2.0);
                        corners.SetCornerRadius(Vector2::new(r, r))?;
                        sprite.SetClip(&c.CreateGeometricClipWithGeometry(&corners)?)?;
                        Ok(sprite.cast()?)
                    }
                    // On its way: a soft block of the tile's own shape holds its place.
                    None if !gfx.lacks_file_picture(path, px) => Ok(self.rounded_fill(c, ink.alpha(0.16), *radius, size)?.0),
                    // The file has no picture to show: the icon of its kind, on the block.
                    None => {
                        let (ground, _) = self.rounded_fill(c, ink.alpha(0.1), *radius, size)?;
                        let side = (size.x.min(size.y) * 0.4).round().clamp(1.0, self.px(40.0));
                        let stand_in = self.icon(gfx, *fallback, *ink, 1.5, Vector2::new(side, side))?;
                        stand_in.SetOffset(Vector3::new(((size.x - side) / 2.0).round(), ((size.y - side) / 2.0).round(), 0.0))?;
                        let holder = c.CreateContainerVisual()?;
                        holder.SetSize(size)?;
                        holder.Children()?.InsertAtTop(&ground)?;
                        holder.Children()?.InsertAtTop(&stand_in)?;
                        Ok(holder.cast()?)
                    }
                }
            }
            Paint::Text { text, style, color: ink, align, wrap } => {
                let run = TextRun { text, size: style.size * self.scale, weight: style.weight, color: *ink, align: *align, wrap: *wrap };
                let brush = gfx.text_brush(&run, size.x, size.y)?;
                let sprite = c.CreateSpriteVisual()?;
                sprite.SetSize(size)?;
                sprite.SetBrush(&brush)?;
                Ok(sprite.cast()?)
            }
            Paint::Glass { tint, blur, radius, light } => {
                let glass = c.CreateContainerVisual()?;
                glass.SetSize(size)?;
                let fill = Vector2::new(1.0, 1.0);
                if *blur > 0.0 && tint.a < 1.0 {
                    let backdrop = c.CreateSpriteVisual()?;
                    backdrop.SetRelativeSizeAdjustment(fill)?;
                    backdrop.SetBrush(&gfx.glass_brush(blur * self.scale, *light)?)?;
                    glass.Children()?.InsertAtTop(&backdrop)?;
                }
                let wash = c.CreateSpriteVisual()?;
                wash.SetRelativeSizeAdjustment(fill)?;
                wash.SetBrush(&c.CreateColorBrushWithColor(color(*tint))?)?;
                glass.Children()?.InsertAtTop(&wash)?;
                if *radius > 0.0 {
                    let shape = c.CreateRoundedRectangleGeometry()?;
                    shape.SetSize(size)?;
                    let r = self.px(*radius).min(size.x / 2.0).min(size.y / 2.0);
                    shape.SetCornerRadius(Vector2::new(r, r))?;
                    glass.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
                    *outline = Some((shape, 0.0));
                }
                Ok(glass.cast()?)
            }
        }
    }

    // ── Pointer feedback ────────────────────────────────────────────────────────

    /// Updates what is hovered and pressed, animating every node whose state changed.
    pub fn set_pointer(&mut self, gfx: &Gfx, hovered: Option<Target>, pressed: Option<Target>, on: bool) -> Result<()> {
        if self.hovered == hovered && self.pressed == pressed {
            return Ok(());
        }
        let before: Vec<(Key, bool)> = self.reactive().map(|(key, owner, kind)| (key.clone(), self.is_active(owner, kind))).collect();
        (self.hovered, self.pressed) = (hovered, pressed);
        let motion = Motion { compositor: gfx.compositor(), on };
        for (key, was) in before {
            let Some(held) = self.nodes.get(&key) else { continue };
            let Some((owner, kind)) = &held.node.hover else { continue };
            let now = self.is_active(owner, *kind);
            match kind {
                HoverKind::Highlight | HoverKind::Press if was != now => {
                    let to = if now { held.node.opacity } else { 0.0 };
                    motion.scalar(&held.visual, "Opacity", None, to, Tween::new(HOVER_MS, Ease::Linear))?;
                }
                HoverKind::Pop if was != now => {
                    let (opacity, scale, ease) = if now { (held.node.opacity, 1.0, Ease::Springy) } else { (0.0, POP_FROM, Ease::In) };
                    motion.scalar(&held.visual, "Opacity", None, opacity, Tween::new(HOVER_MS, Ease::Linear))?;
                    motion.vector(&held.visual, "Scale", None, uniform(scale), Tween::new(POP_MS, ease))?;
                }
                HoverKind::Lift => {
                    let pressed = self.pressed.as_ref() == Some(owner);
                    let (rise, grow) = if pressed {
                        (0.0, 0.9)
                    } else if now {
                        (-2.0, 1.1)
                    } else {
                        (0.0, 1.0)
                    };
                    let to = Vector3::new(held.home.x, held.home.y + self.scale * rise, 0.0);
                    motion.vector(&held.visual, "Offset", None, to, Tween::new(LIFT_MS, Ease::Standard))?;
                    motion.vector(&held.visual, "Scale", None, uniform(grow), Tween::new(LIFT_MS, Ease::Standard))?;
                }
                HoverKind::Highlight | HoverKind::Press | HoverKind::Pop => {}
            }
        }
        Ok(())
    }

    fn reactive(&self) -> impl Iterator<Item = (&Key, &Target, HoverKind)> {
        self.nodes.iter().filter_map(|(key, held)| held.node.hover.as_ref().map(|(owner, kind)| (key, owner, *kind)))
    }
}
