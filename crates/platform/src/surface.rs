//! A surface is one window showing one scene: it places the window, renders the scene,
//! and turns raw pointer events into what the user meant.
#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use loftbar_core::config::Position;
use loftbar_core::geom::{Point, Rect};
use loftbar_core::scene::{Enter, Scene};
use loftbar_core::target::Target;
use loftbar_core::view::Frame;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::HWND;
use windows_numerics::Vector3;

use crate::app::{MouseButton, MouseKind};
use crate::drop::DropMap;
use crate::error::Result;
use crate::gfx::Gfx;
use crate::render::{EXIT_MS, RESIZE_MS, Renderer, SLIDE_EXIT_MS};
use crate::system::Monitor;
use crate::window::{Cursor, Window, WindowId};

/// How long a panel that is no longer needed waits before it leaves, and how long the
/// slide takes. The wait is what lets the pointer wander off and come back.
const LEAVE_DELAY_MS: u32 = 450;
const SLIDE_MS: u32 = 340;
/// One wheel notch scrolls this many DIPs.
const WHEEL_STEP: f32 = 64.0;
/// How far the pointer must travel with the button down before a press becomes a drag.
const GRAB_DISTANCE: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    /// Never takes focus and slides in from a screen edge.
    Panel,
    /// Takes focus when shown, so that a click anywhere else deactivates it.
    Popup,
    /// Takes focus like a popup, and is brought to the front again whenever what it
    /// shows changes: a menu or a question lies over the window it was called from, and
    /// that window comes to the front each time it is clicked.
    Menu,
    /// Shown without taking focus.
    Passive,
    /// Shown without taking focus, and only looked at: the pointer passes through it.
    Said,
}

/// Whether a panel surface should be on screen, and the edge it slides from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slide {
    pub shown: bool,
    pub edge: Position,
    /// Out of view, the panel waits at its edge for the pointer. While something else
    /// has the monitor it does not: its window is put away altogether, and the pointer
    /// at the edge stays the business of whatever lies there.
    pub listens: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Presence {
    Shown,
    /// Waiting to leave, or sliding out. The window still has its full size.
    Leaving,
    /// Out of view: the window is a one-pixel strip along the edge, waiting for the pointer.
    Hidden,
}

/// What the user did on a surface. Positions are in DIPs from the monitor's top-left.
#[derive(Clone, Debug, PartialEq)]
pub enum Interaction {
    /// The pointer came onto the surface, or left it.
    Hover(bool),
    /// The pointer came onto something. `rect` is its hit area on screen.
    Enter {
        target: Target,
        rect: Rect,
    },
    Click {
        target: Target,
        at: Point,
        rect: Rect,
    },
    Context {
        target: Target,
        at: Point,
        rect: Rect,
    },
    /// The pointer is held on something that follows it: how far along its longer side
    /// it is, and where in it, across and down, each from 0 to 1.
    Drag {
        target: Target,
        fraction: f32,
        spot: Point,
    },
    /// Something that can be moved was picked up. Positions are in the surface's own
    /// coordinates: where the pointer went down, and the thing's hit area.
    Grab {
        target: Target,
        at: Point,
        rect: Rect,
    },
    /// It is being carried; the pointer is here now.
    Carry(Point),
    /// It was let go.
    Release,
    /// Scroll by this many DIPs; positive moves the content up or left.
    Wheel(f32),
}

struct Pressed {
    target: Target,
    rect: Rect,
    drag: bool,
    /// Where the button went down, for a thing that can be picked up.
    grab: Option<Point>,
    carrying: bool,
}

pub struct Surface {
    kind: SurfaceKind,
    window: Window,
    /// Keeps the composition target, and with it everything drawn, alive.
    _target: DesktopWindowTarget,
    content: ContainerVisual,
    renderer: Renderer,
    gfx: Rc<Gfx>,
    monitor: Monitor,
    rect: Rect,
    scene: Option<Scene>,
    visible: bool,
    presence: Presence,
    /// When the panel was last told to go.
    leaving_since: Option<Instant>,
    last_slide: Option<Slide>,
    /// Out of view and put away: not even its edge strip is on screen.
    deaf: bool,
    /// Where files can be let go on what is shown now, for whoever answers drags.
    drops: Rc<RefCell<DropMap>>,
    edge: Position,
    motion: bool,
    /// The rectangle the window was last given, in pixels.
    placed: Cell<Option<(i32, i32, i32, i32)>>,
    /// Fading away: still on screen, no longer there for the pointer.
    closing: bool,
    /// What it showed, and where, when it began to fade away.
    leaving: Option<(Scene, Rect)>,
    cursor: Cursor,
    inside: bool,
    pointer: Option<Point>,
    hovered: Option<Target>,
    pressed: Option<Pressed>,
}

impl Surface {
    pub fn new(gfx: Rc<Gfx>, id: WindowId, kind: SurfaceKind, monitor: Monitor) -> Result<Self> {
        let window = Window::new(id, matches!(kind, SurfaceKind::Popup | SurfaceKind::Menu), kind == SurfaceKind::Said)?;
        let compositor = gfx.compositor();
        let target = window.target(compositor)?;
        let root = compositor.CreateContainerVisual()?;
        let content = compositor.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&content)?;
        target.SetRoot(&root)?;
        Ok(Self {
            kind,
            window,
            _target: target,
            renderer: Renderer::new(content.clone(), monitor.scale),
            content,
            gfx,
            monitor,
            rect: Rect::default(),
            scene: None,
            visible: false,
            presence: Presence::Shown,
            leaving_since: None,
            last_slide: None,
            deaf: false,
            drops: Rc::default(),
            edge: Position::Top,
            motion: true,
            placed: Cell::new(None),
            closing: false,
            leaving: None,
            cursor: Cursor::Arrow,
            inside: false,
            pointer: None,
            hovered: None,
            pressed: None,
        })
    }

    /// Fading away while still the window the user is working in: when it is gone,
    /// Windows would put in front whatever was there before it, of any program.
    pub fn leaves_with_the_keyboard(&self) -> bool {
        self.visible && self.closing && self.window.is_foreground()
    }

    /// Becomes the window the user is working in.
    pub fn take_keyboard(&self) {
        self.window.take_foreground();
    }

    pub fn is_visible(&self) -> bool {
        self.visible && !self.closing
    }

    /// The panel has been told to go but has not started to: it still stands where it
    /// was, giving the pointer a moment to come back. Once it is sliding away it is as
    /// good as gone, and coming back to it means waiting at the edge like anyone else.
    pub fn is_lingering(&self) -> bool {
        let lingering = |since: Instant| since.elapsed() < Duration::from_millis(u64::from(LEAVE_DELAY_MS));
        self.presence == Presence::Leaving && self.leaving_since.is_some_and(lingering)
    }

    /// Where the scene sits on the monitor, in DIPs.
    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub(crate) fn hwnd(&self) -> HWND {
        self.window.hwnd()
    }

    pub(crate) fn monitor(&self) -> &Monitor {
        &self.monitor
    }

    pub(crate) fn takes_focus(&self) -> bool {
        matches!(self.kind, SurfaceKind::Popup | SurfaceKind::Menu)
    }

    /// Asks the window to report a pointer that is resting on it; see
    /// `Window::poke_pointer`. Returns whether the pointer is there.
    pub fn poke_pointer(&self) -> bool {
        self.window.poke_pointer()
    }

    /// Forgets everything drawn, so that the next `present` draws its frame from nothing:
    /// what text looks like has changed under every scene.
    pub fn redraw(&mut self) {
        self.scene = None;
        let _ = self.renderer.clear();
    }

    /// Makes the next `present` draw its frame even if it equals the one on screen:
    /// something outside the scene (a fetched icon) changed what it should look like.
    pub fn invalidate(&mut self) {
        self.scene = None;
    }

    /// Shows `frame`, or puts the surface away when there is none. A panel surface is
    /// also told whether it should be in view.
    pub fn present(&mut self, frame: Option<Frame>, monitor: Monitor, motion: bool, slide: Option<Slide>) -> Result<()> {
        self.motion = motion;
        let Some(frame) = frame else { return self.put_away() };
        if std::mem::take(&mut self.closing) {
            // Wanted again while on its way out. The same thing in the same place only
            // stops leaving: arriving a second time, it would flicker. Anything else
            // comes in afresh.
            let same = |(scene, rect): &(Scene, Rect)| *scene == frame.scene && *rect == frame.rect;
            match self.leaving.take().filter(|left| self.monitor == monitor && same(left)) {
                Some((scene, _)) => {
                    self.renderer.stay(&self.gfx)?;
                    self.scene = Some(scene);
                    // Whatever was clicked to call it back has come to the front since.
                    self.window.show(self.takes_focus() && frame.scene.edit.is_none());
                }
                None => self.visible = false,
            }
        }
        // Most events change one surface; the others get the frame they already show.
        let unchanged = self.visible && self.monitor == monitor && self.rect == frame.rect && self.scene.as_ref() == Some(&frame.scene);
        if unchanged && slide.is_none_or(|s| self.last_slide == Some(s)) {
            return Ok(());
        }
        self.last_slide = slide;
        self.renderer.set_scale(monitor.scale);
        // A window given another showing (the folder window under another folder) arrives
        // the way it first arrived. One that only moves, as settings do when the panel
        // grows, just moves.
        let moved = self.visible && self.scene.as_ref().is_some_and(|shown| shown.turn != frame.scene.turn);
        self.monitor = monitor;
        self.rect = frame.rect;
        self.renderer.render(&self.gfx, &frame.scene, motion)?;
        // A panel whose first frame is out of view starts there: there is nothing on
        // screen yet to slide away.
        if !self.visible && slide.is_some_and(|s| !s.shown) {
            self.presence = Presence::Hidden;
        }
        match slide {
            Some(slide) => self.slide(slide)?,
            None => self.resize(self.pixels(frame.rect)),
        }
        if let Some(enter) = frame.scene.enter.filter(|_| moved || !self.visible) {
            self.renderer.enter_scene(&self.gfx, enter, frame.rect.size(), motion)?;
        }
        if !self.visible {
            // A panel that starts out of view and does not listen stays put away.
            if !self.deaf {
                self.window.show(self.takes_focus());
            }
            self.visible = true;
        } else if self.kind == SurfaceKind::Menu {
            // Called again from a window that has just been clicked, and so raised. A
            // field that is typed into lies over it and has the keyboard: taking the
            // keyboard back would end the typing at the first letter.
            self.window.show(frame.scene.edit.is_none());
        } else if matches!(self.kind, SurfaceKind::Passive | SurfaceKind::Said) {
            // A tooltip or a toast that says something new goes back over whatever has
            // come to lie on top of it since it was first shown.
            self.window.show(false);
        }
        self.drops.borrow_mut().set(&frame.scene, self.monitor.scale);
        self.scene = Some(frame.scene);
        // The content under a resting pointer may have changed.
        let hovered = self.pointer.and_then(|at| self.target_at(at));
        self.set_feedback(hovered)
    }

    fn put_away(&mut self) -> Result<()> {
        if self.closing {
            return Ok(());
        }
        let shown = self.scene.take();
        self.drops.borrow_mut().clear();
        let slid = shown.as_ref().is_some_and(|scene| scene.enter == Some(Enter::Slide));
        (self.inside, self.pointer, self.hovered, self.pressed) = (false, None, None, None);
        // A window that is on screen fades away first; the panel has its own slide.
        if self.visible && self.motion && self.kind != SurfaceKind::Panel {
            self.closing = true;
            self.leaving = shown.map(|scene| (scene, self.rect));
            // What slid in slides away as unhurriedly as it came.
            let (ms, sink) = if slid { (SLIDE_EXIT_MS, 14.0) } else { (EXIT_MS, 6.0) };
            self.renderer.leave_scene(&self.gfx, ms, sink)?;
            self.window.notify_exit_done(ms as u32 + 20);
            return Ok(());
        }
        self.hide_now()
    }

    fn hide_now(&mut self) -> Result<()> {
        if self.visible {
            self.window.hide();
            self.visible = false;
        }
        (self.closing, self.leaving) = (false, None);
        self.renderer.clear()?;
        self.renderer.reset_root()
    }

    /// The fade-out timer fired: if the surface is still leaving, it is gone now.
    pub fn exit_done(&mut self) -> Result<()> {
        if self.closing { self.hide_now() } else { Ok(()) }
    }

    /// A rectangle in DIPs from the monitor's corner, as screen pixels.
    fn pixels(&self, rect: Rect) -> (i32, i32, i32, i32) {
        let (x, y) = self.monitor.to_px(rect.x, rect.y);
        let (right, bottom) = self.monitor.to_px(rect.right(), rect.bottom());
        (x, y, right - x, bottom - y)
    }

    fn place(&self, (x, y, w, h): (i32, i32, i32, i32)) {
        self.window.place(x, y, w, h);
        self.placed.set(Some((x, y, w, h)));
    }

    /// Takes the window to a new rectangle. One that grows does so at once, and its
    /// ground grows into it. One that shrinks where it stands keeps its size until the
    /// ground has drawn in: a window cut down at once would cut the ground off mid-way.
    fn resize(&self, to: (i32, i32, i32, i32)) {
        let shrinks = |from: (i32, i32, i32, i32)| (from.0, from.1) == (to.0, to.1) && (to.2 < from.2 || to.3 < from.3);
        match self.placed.get().filter(|from| self.visible && self.motion && shrinks(*from)) {
            Some(from) => {
                self.place((to.0, to.1, to.2.max(from.2), to.3.max(from.3)));
                self.window.notify_settled(RESIZE_MS as u32 + 40);
            }
            None => self.place(to),
        }
    }

    /// The ground has drawn in: the window takes the size of what it shows.
    pub fn settle(&mut self) {
        if self.visible && self.presence == Presence::Shown {
            self.place(self.pixels(self.rect));
        }
    }

    /// The window as a one-pixel strip along its edge, and where the content goes to
    /// be out of it.
    fn hidden(&self) -> ((i32, i32, i32, i32), Vector3) {
        let (x, y, w, h) = self.pixels(self.rect);
        match self.edge {
            Position::Top => ((x, y, w, 1), Vector3::new(0.0, -(h as f32), 0.0)),
            Position::Left => ((x, y, 1, h), Vector3::new(-(w as f32), 0.0, 0.0)),
            Position::Right => ((x + w - 1, y, 1, h), Vector3::new(w as f32, 0.0, 0.0)),
        }
    }

    fn slide(&mut self, slide: Slide) -> Result<()> {
        self.edge = slide.edge;
        let full = self.pixels(self.rect);
        let (strip, away) = self.hidden();
        match (slide.shown, self.presence) {
            (true, Presence::Shown) => self.place(full),
            (true, Presence::Leaving | Presence::Hidden) => {
                // Full size first, then the content slides back into it.
                self.place(full);
                self.presence = Presence::Shown;
                self.listen(true);
                self.renderer.slide(&self.gfx, &self.content, Vector3::zero(), SLIDE_MS, 0, self.motion)?;
            }
            (false, Presence::Shown) => {
                self.place(full);
                self.presence = Presence::Leaving;
                self.leaving_since = Some(Instant::now());
                if self.motion {
                    self.renderer.slide(&self.gfx, &self.content, away, SLIDE_MS, LEAVE_DELAY_MS, true)?;
                    self.window.notify_slide_done(LEAVE_DELAY_MS + SLIDE_MS + 30);
                } else {
                    self.window.notify_slide_done(LEAVE_DELAY_MS);
                }
            }
            (false, Presence::Leaving) => self.place(full),
            (false, Presence::Hidden) => {
                self.place(strip);
                self.content.SetOffset(away)?;
                self.listen(slide.listens);
            }
        }
        Ok(())
    }

    /// Out of view, the window waits at its edge, or is put away: see [`Slide::listens`].
    fn listen(&mut self, listens: bool) {
        if self.deaf == listens {
            self.deaf = !listens;
            if listens { self.window.show(false) } else { self.window.hide() }
        }
    }

    /// The slide-out timer fired: if the panel is still leaving, shrink the window to
    /// its edge strip so that it stops covering the desktop.
    pub fn slide_done(&mut self) -> Result<()> {
        if self.presence == Presence::Leaving {
            let (strip, away) = self.hidden();
            self.presence = Presence::Hidden;
            self.content.SetOffset(away)?;
            self.place(strip);
            self.set_feedback(None)?;
            self.listen(self.last_slide.is_none_or(|slide| slide.listens));
        }
        Ok(())
    }

    // ── Pointer ─────────────────────────────────────────────────────────────────

    /// Where files can be let go on what the surface shows, kept in step with it.
    pub(crate) fn drops(&self) -> Rc<RefCell<DropMap>> {
        Rc::clone(&self.drops)
    }

    /// Gives the pointer up to a drag that the system runs: whatever the button was
    /// pressed on is let go of as if it had never been, and nothing is lit under a
    /// pointer the window will not hear from until the drag is over.
    pub fn hand_over(&mut self) -> Result<()> {
        if self.pressed.take().is_some() {
            self.window.release();
        }
        (self.inside, self.pointer) = (false, None);
        self.set_feedback(None)
    }

    fn target_at(&self, at: Point) -> Option<Target> {
        if self.presence != Presence::Shown {
            return None;
        }
        Some(self.scene.as_ref()?.hit_at(at)?.target.clone())
    }

    fn set_feedback(&mut self, hovered: Option<Target>) -> Result<()> {
        self.hovered = hovered.clone();
        self.update_cursor();
        let pressed = self.pressed.as_ref().map(|p| p.target.clone());
        self.renderer.set_pointer(&self.gfx, hovered, pressed, self.motion)
    }

    /// A hand over what answers a click, a move sign while something is carried.
    fn update_cursor(&mut self) {
        let carrying = self.pressed.as_ref().is_some_and(|p| p.carrying);
        let kind = match &self.hovered {
            _ if carrying => Cursor::Move,
            Some(target) if !target.is_backdrop() => Cursor::Hand,
            _ => Cursor::Arrow,
        };
        if std::mem::replace(&mut self.cursor, kind) != kind {
            self.window.set_cursor(kind, self.inside || self.pressed.is_some());
        }
    }

    /// On-screen position of a point or rectangle of the scene.
    fn on_screen(&self, rect: Rect) -> Rect {
        rect.shifted(self.rect.x, self.rect.y)
    }

    fn drag(&self, pressed: &Pressed, at: Point) -> Interaction {
        // Along the longer side: across for a slider, down for a scroll bar.
        let rect = pressed.rect;
        let spot = Point::new(((at.x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0), ((at.y - rect.y) / rect.h.max(1.0)).clamp(0.0, 1.0));
        let fraction = if rect.h > rect.w { spot.y } else { spot.x };
        Interaction::Drag { target: pressed.target.clone(), fraction, spot }
    }

    /// Feeds a mouse event, in client pixels, and returns what it amounted to.
    pub fn pointer(&mut self, kind: MouseKind, x: i32, y: i32) -> Result<Vec<Interaction>> {
        let at = Point::new(x as f32 / self.monitor.scale, y as f32 / self.monitor.scale);
        let screen = Point::new(self.rect.x + at.x, self.rect.y + at.y);
        let hit = |surface: &Self| {
            let scene = surface.scene.as_ref().filter(|_| surface.presence == Presence::Shown)?;
            scene.hit_at(at).cloned()
        };
        let mut out = Vec::new();
        match kind {
            MouseKind::Move => {
                self.pointer = Some(at);
                if !std::mem::replace(&mut self.inside, true) {
                    out.push(Interaction::Hover(true));
                }
                let over = hit(self);
                let target = over.as_ref().map(|hit| hit.target.clone());
                if target != self.hovered {
                    out.extend(over.map(|hit| Interaction::Enter { target: hit.target, rect: self.on_screen(hit.rect) }));
                    self.set_feedback(target)?;
                }
                if let Some(pressed) = self.pressed.as_ref().filter(|p| p.drag) {
                    out.push(self.drag(pressed, at));
                }
                if let Some(pressed) = &mut self.pressed
                    && let Some(origin) = pressed.grab
                {
                    let travelled = (at.x - origin.x).abs().max((at.y - origin.y).abs());
                    if !pressed.carrying && travelled > GRAB_DISTANCE {
                        pressed.carrying = true;
                        out.push(Interaction::Grab { target: pressed.target.clone(), at: origin, rect: pressed.rect });
                    }
                    if pressed.carrying {
                        out.push(Interaction::Carry(at));
                    }
                }
            }
            MouseKind::Leave => {
                (self.inside, self.pointer) = (false, None);
                out.push(Interaction::Hover(false));
                self.set_feedback(None)?;
            }
            MouseKind::Down(MouseButton::Left) => {
                if let Some(hit) = hit(self) {
                    let pressed =
                        Pressed { target: hit.target, rect: hit.rect, drag: hit.drag, grab: hit.grab.then_some(at), carrying: false };
                    if pressed.drag {
                        out.push(self.drag(&pressed, at));
                    }
                    self.pressed = Some(pressed);
                    self.window.capture();
                    self.set_feedback(self.hovered.clone())?;
                }
            }
            MouseKind::Up(MouseButton::Left) => {
                self.window.release();
                if let Some(pressed) = self.pressed.take() {
                    self.set_feedback(self.hovered.clone())?;
                    let released_on_it = hit(self).is_some_and(|h| h.target == pressed.target);
                    if pressed.carrying {
                        out.push(Interaction::Release);
                    } else if released_on_it && !pressed.drag {
                        out.push(Interaction::Click { target: pressed.target, at: screen, rect: self.on_screen(pressed.rect) });
                    }
                }
            }
            MouseKind::Down(MouseButton::Right) => {}
            MouseKind::Up(MouseButton::Right) => {
                if let Some(hit) = hit(self) {
                    out.push(Interaction::Context { target: hit.target, at: screen, rect: self.on_screen(hit.rect) });
                }
            }
            MouseKind::Wheel(notches) => out.push(Interaction::Wheel(-notches * WHEEL_STEP)),
        }
        self.update_cursor();
        Ok(out)
    }
}
