//! Animations of the browser's own interface. They change only how things are drawn: everything is
//! laid out, and takes clicks, where it ends up, from the first frame on. So nothing waits for them.
//!
//! Text only moves by whole pixels and is never scaled: each new size or fraction would have to be
//! drawn anew, letter by letter.

use crate::glass::{Extra, Glass, Other};
use crate::style::Look;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad, Renderer as _};
use iced::advanced::svg::{self, Renderer as _};
use iced::advanced::widget::{Meta, Operation, Tree, tree};
use iced::advanced::{Shell, Widget, overlay};
use iced::window::{self, RedrawRequest};
use iced::{Border, Color, Element, Event, Length, Padding, Point, Rectangle, Renderer, Size, Theme, Transformation, Vector, mouse};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static WANTED: AtomicBool = AtomicBool::new(true);
static STILL: AtomicBool = AtomicBool::new(false);

/// The user's setting.
pub fn set_wanted(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

/// The desktop asks programs to move less.
pub fn set_still(on: bool) {
    STILL.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    WANTED.load(Ordering::Relaxed) && !STILL.load(Ordering::Relaxed)
}

/// Fast at first, then settling.
pub fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn part(since: Instant, now: Instant, whole: Duration) -> f32 {
    (now.saturating_duration_since(since).as_secs_f32() / whole.as_secs_f32()).min(1.0)
}

/// How a spring moves: its period without any damping, in seconds, and how much it is damped (1: arrives without going
/// too far).
#[derive(Clone, Copy)]
pub struct Tuning(pub f32, pub f32);

/// A value that follows its target like a weight on a spring: it can be sent elsewhere at any moment and never jumps.
/// Follows rust-glass, Copyright (c) 2026 Mohammad Amara, used under the MIT license (ui/licenses/rust-glass.txt).
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
}

impl Spring {
    pub fn at(value: f32) -> Self {
        Self { value, velocity: 0.0 }
    }

    /// Moves on by `passed` seconds; false once it is there. Exact at any frame rate.
    pub fn step(&mut self, target: f32, tuning: Tuning, passed: f32) -> bool {
        self.step_within(target, tuning, passed, 0.002)
    }

    /// The same where so much less or more cannot be seen.
    pub fn step_within(&mut self, target: f32, Tuning(period, damping): Tuning, passed: f32, seen: f32) -> bool {
        let (w, z) = (std::f32::consts::TAU / period.max(0.01), damping.clamp(0.05, 1.0));
        let (x0, v0) = (self.value - target, self.velocity);
        let (x, v, reach) = if z > 0.999 {
            let c = v0 + w * x0;
            let e = (-w * passed).exp();
            let (x, v) = ((x0 + c * passed) * e, (v0 - w * c * passed) * e);
            (x, v, x.abs() + (v + w * x).abs() / (std::f32::consts::E * w))
        } else {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * passed).exp();
            let (sin, cos) = (wd * passed).sin_cos();
            let b = (v0 + z * w * x0) / wd;
            let (x, v) = (e * (x0 * cos + b * sin), e * (v0 * cos - (z * w * b + wd * x0) * sin));
            (x, v, x.hypot((v + z * w * x) / wd))
        };
        if reach < seen {
            *self = Self::at(target);
            return false;
        }
        *self = Self { value: target + x, velocity: v };
        true
    }
}

/// The time between two frames of something that moves.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock(Option<Instant>);

impl Clock {
    /// Seconds since the frame before; one frame's if it only begins now.
    pub fn passed(&mut self, now: Instant) -> f32 {
        let passed = self.0.map_or(0.008, |last| now.saturating_duration_since(last).as_secs_f32());
        self.0 = Some(now);
        passed.min(0.05)
    }

    pub fn stop(&mut self) {
        self.0 = None;
    }
}

/// Passes on everything but `update` and `draw` to the one child.
macro_rules! as_content {
    () => {
        fn size(&self) -> Size<Length> {
            self.content.size()
        }

        fn diff(&mut self, tree: &mut Tree) {
            tree.diff_children(std::slice::from_mut(&mut self.content));
        }

        fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) {
            self.content.layout(&mut tree.children[0], renderer, limits);
            tree.size = tree.children[0].size;
        }

        fn operate(&mut self, tree: &mut Tree, layout: Layout, viewport: &Rectangle, renderer: &Renderer, operation: &mut dyn Operation) {
            self.content.operate(&mut tree.children[0], layout, viewport, renderer, operation);
        }

        fn mouse_interaction(&self, tree: &Tree, layout: Layout, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
            self.content.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
        }

        fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout, renderer: &Renderer, viewport: &Rectangle, translation: Vector, window: Size) -> Vec<overlay::Element<'b, Message, Theme, Renderer>> {
            self.content.overlay(&mut tree.children[0], layout, renderer, viewport, translation, window)
        }
    };
}

pub(crate) use as_content;

// ---------------------------------------------------------------- arriving

#[derive(Clone, Copy)]
enum How {
    /// Moves in from this many pixels away.
    From(f32),
    /// Swells for a moment, each time its key changes.
    Pulse,
    /// Moves in sideways from this many pixels to the right.
    Side(f32),
}

/// Something that arrives. Its words fade in: a veil in its own background colour lifts from it.
pub struct Arrival<'a, Message> {
    content: Element<'a, Message>,
    how: How,
    /// True glass: the pane it lies on, and its corners.
    pane: Option<(Glass, f32)>,
    veil: Option<(Color, f32)>,
    whole: Duration,
    key: u64,
    fresh: bool,
}

struct ArrivalState {
    since: Option<Instant>,
    key: u64,
    /// 0 to 1, as of the frame being drawn.
    t: f32,
    /// True glass: how far it has grown out of a drop, and where that was.
    grown: Spring,
    from: Option<Point>,
    clock: Clock,
}

/// Menus, questions and other boxes: they drop into place.
pub fn drop_in<'a, Message: 'a>(look: Look, content: impl Into<Element<'a, Message>>, radius: f32) -> Arrival<'a, Message> {
    Arrival { content: content.into(), how: How::From(-8.0), pane: look.glass.then(|| (Glass::menu(look), radius)), veil: Some((look.surface, radius)), whole: Duration::from_millis(130), key: 0, fresh: true }
}

/// A note in a toolbar: it slides in from the right, again each time `key` changes.
pub fn slide_in<'a, Message: 'a>(look: Look, content: impl Into<Element<'a, Message>>, key: u64) -> Arrival<'a, Message> {
    Arrival { content: content.into(), how: How::Side(28.0), pane: None, veil: (!look.glass).then_some((look.surface, 0.0)), whole: Duration::from_millis(280), key, fresh: true }
}

/// A whole page of ours rises into place, if it was `fresh`ly opened.
pub fn rise<'a, Message: 'a>(look: Look, content: impl Into<Element<'a, Message>>, key: u64, fresh: bool) -> Arrival<'a, Message> {
    let veil = (!look.glass).then_some((look.surface, 0.0));
    Arrival { content: content.into(), how: How::From(14.0), pane: None, veil, whole: Duration::from_millis(220), key, fresh }
}

/// An icon that swells for a moment whenever `key` changes to something else than 0.
pub fn pulse<'a, Message: 'a>(content: impl Into<Element<'a, Message>>, key: u64) -> Arrival<'a, Message> {
    Arrival { content: content.into(), how: How::Pulse, pane: None, veil: None, whole: Duration::from_millis(320), key, fresh: false }
}

impl<Message> Arrival<'_, Message> {
    /// True glass: its pane.
    fn liquid(&self) -> Option<(Glass, f32)> {
        self.pane.filter(|(glass, _)| glass.is_liquid())
    }

    /// Arrives again when this changes.
    pub fn key(mut self, key: u64) -> Self {
        self.key = key;
        self
    }
}

impl<Message> Meta for Arrival<'_, Message> {}

impl<Message> Widget<Message, Theme, Renderer> for Arrival<'_, Message> {
    as_content!();

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ArrivalState>()
    }

    fn state(&self) -> tree::State {
        let t = if self.fresh && on() { 0.0 } else { 1.0 };
        tree::State::new(ArrivalState { since: None, key: self.key, t, grown: Spring::at(t), from: None, clock: Clock::default() })
    }

    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout, cursor: mouse::Cursor, renderer: &Renderer, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let state = tree.state.downcast_mut::<ArrivalState>();
            if state.key != self.key {
                state.key = self.key;
                let again = match self.how {
                    How::Pulse => self.key != 0,
                    How::From(_) | How::Side(_) => self.fresh,
                };
                (state.since, state.t) = (None, if again && on() { 0.0 } else { 1.0 });
                state.grown = Spring::at(state.t);
            }
            if self.liquid().is_some() && (state.grown.value, state.grown.velocity) != (1.0, 0.0) {
                // Out of a drop where the pointer is: that is what opened it.
                let bounds = layout.bounds();
                state.from.get_or_insert_with(|| match cursor.position() {
                    Some(at) if bounds.expand(60.0).contains(at) => Point::new(at.x.clamp(bounds.x, bounds.x + bounds.width), at.y.clamp(bounds.y, bounds.y + bounds.height)),
                    _ => Point::new(bounds.center_x(), bounds.y),
                });
                let passed = state.clock.passed(*now);
                if on() && state.grown.step(1.0, Tuning(0.34, 0.74), passed) {
                    shell.request_redraw();
                } else {
                    state.grown = Spring::at(1.0);
                }
            }
            if state.t < 1.0 {
                state.t = if on() { part(*state.since.get_or_insert(*now), *now, self.whole) } else { 1.0 };
                shell.request_redraw();
            }
        }
        self.content.update(&mut tree.children[0], event, layout, cursor, renderer, shell, viewport);
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout, cursor: mouse::Cursor, viewport: &Rectangle) {
        let state = tree.state.downcast_ref::<ArrivalState>();
        let (t, bounds) = (state.t, layout.bounds());
        if let Some((glass, radius)) = self.liquid() {
            let grown = grown(bounds, state.from.unwrap_or(Point::new(bounds.center_x(), bounds.y)), state.grown.value);
            glass.draw(renderer, grown, radius, 1.0);
            let all = |renderer: &mut Renderer, shown: &Rectangle| renderer.with_layer(*shown, |renderer| self.content.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport));
            if t >= 1.0 && (state.grown.value, state.grown.velocity) == (1.0, 0.0) {
                return all(renderer, viewport);
            }
            // What is on it comes up from within the glass.
            if let Some(shown) = grown.intersection(viewport) {
                all(renderer, &shown);
                renderer.with_layer(*viewport, |renderer| glass.flat().draw(renderer, grown, radius, 1.0 - ease(t)));
            }
            return;
        }
        let content = |renderer: &mut Renderer| match self.pane {
            Some((glass, radius)) => {
                glass.draw(renderer, bounds, radius, 1.0);
                renderer.with_layer(*viewport, |renderer| self.content.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport));
            }
            None => self.content.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport),
        };
        if t >= 1.0 {
            return content(renderer);
        }
        let moved = match self.how {
            How::From(away) => Transformation::translate(0.0, (away * (1.0 - ease(t))).round()),
            How::Side(away) => Transformation::translate((away * (1.0 - ease(t))).round(), 0.0),
            How::Pulse => {
                let size = 1.0 + 0.35 * (std::f32::consts::PI * t.sqrt()).sin();
                let middle = bounds.center();
                Transformation::translate(middle.x * (1.0 - size), middle.y * (1.0 - size)) * Transformation::scale(size)
            }
        };
        renderer.with_layer(*viewport, |renderer| {
            renderer.with_transformation(moved, |renderer| {
                content(renderer);
                if let Some((color, radius)) = self.veil {
                    // A layer of its own: within one, letters lie on top of everything.
                    renderer.with_layer(bounds, |renderer| {
                        let quad = Quad { bounds, border: Border::default().rounded(radius), ..Default::default() };
                        renderer.fill_quad(quad, color.scale_alpha(1.0 - ease(t)));
                    });
                }
            });
        });
    }
}

/// A pane on its way out of a drop: each edge is this far (0 to 1, a little more on the way) from there to its place.
fn grown(to: Rectangle, from: Point, t: f32) -> Rectangle {
    let drop = Rectangle { x: from.x.min(to.x + to.width - 28.0).max(to.x), y: from.y.min(to.y + to.height - 28.0).max(to.y), width: to.width.min(28.0), height: to.height.min(28.0) };
    let part = |a: f32, b: f32| a + (b - a) * t.clamp(0.0, 1.0);
    let now = Rectangle { x: part(drop.x, to.x), y: part(drop.y, to.y), width: part(drop.width, to.width), height: part(drop.height, to.height) };
    // Not in proportion to its size: a tall menu would jump.
    now.expand(((t - 1.0) * 60.0).clamp(-6.0, 4.0).max(0.0))
}

// ---------------------------------------------------------------- tabs

/// Tabs in a line: each slides to its place when the line changes, and the highlight glides to the
/// active one.
pub struct Strip<'a, Message> {
    children: Vec<Element<'a, Message>>,
    keys: Vec<u64>,
    active: Option<(u64, Look)>,
    down: bool,
    spacing: f32,
}

#[derive(Default)]
struct StripState {
    cache: layout::flex::Cache,
    keys: Vec<u64>,
    /// Where each was when it set off, along the line, and when; new ones have no place they come from.
    moving: HashMap<u64, (Option<f32>, Instant)>,
    /// Where each belongs.
    home: HashMap<u64, f32>,
    active: Option<u64>,
    /// The highlight: where it set off and when, and where it belongs.
    glide: Option<(Rectangle, Instant)>,
    lit: Option<Rectangle>,
    /// True glass: the highlight as a drop on its way.
    flow: Option<Flow>,
    now: Option<Instant>,
}

/// A drop that flows along the line: its front hurries ahead, the rest follows, and both are one body.
#[derive(Clone, Copy)]
struct Flow {
    /// The middle of the front and its size, along the line.
    front: Spring,
    size: Spring,
    /// The middle of what follows.
    rest: Spring,
    clock: Clock,
}

impl Flow {
    fn at(middle: f32, size: f32) -> Self {
        Self { front: Spring::at(middle), size: Spring::at(size), rest: Spring::at(middle), clock: Clock::default() }
    }

    fn step(&mut self, middle: f32, size: f32, now: Instant) -> bool {
        let passed = self.clock.passed(now);
        const SEEN: f32 = 0.05;
        self.front.step_within(middle, Tuning(0.30, 0.80), passed, SEEN) | self.size.step_within(size, Tuning(0.34, 0.86), passed, SEEN) | self.rest.step_within(middle, Tuning(0.42, 0.92), passed, SEEN)
    }

    /// How far apart the two are, as a share of its size.
    fn drawn_out(&self) -> f32 {
        (self.front.value - self.rest.value).abs() / self.size.value.max(1.0)
    }
}

const SLIDE: Duration = Duration::from_millis(190);

impl StripState {
    fn part(&self, since: Instant) -> f32 {
        self.now.map_or(1.0, |now| ease(part(since, now, SLIDE)))
    }

    /// How far from its place this one is shown.
    fn away(&self, key: u64) -> f32 {
        match (self.moving.get(&key), self.home.get(&key)) {
            (Some((Some(from), since)), Some(home)) => ((from - home) * (1.0 - self.part(*since))).round(),
            _ => 0.0,
        }
    }

    fn highlight(&self) -> Option<Rectangle> {
        let to = self.lit?;
        let Some((from, since)) = self.glide else { return Some(to) };
        let t = self.part(since);
        let between = |a: f32, b: f32| (a + (b - a) * t).round();
        Some(Rectangle { x: between(from.x, to.x), y: between(from.y, to.y), width: between(from.width, to.width), height: between(from.height, to.height) })
    }
}

impl<'a, Message> Strip<'a, Message> {
    pub fn across(spacing: f32) -> Self {
        Self { children: vec![], keys: vec![], active: None, down: false, spacing }
    }

    pub fn down(spacing: f32) -> Self {
        Self { down: true, ..Self::across(spacing) }
    }

    pub fn push(mut self, key: u64, child: impl Into<Element<'a, Message>>) -> Self {
        self.keys.push(key);
        self.children.push(child.into());
        self
    }

    /// Which one is highlighted.
    pub fn active(mut self, key: u64, look: Look) -> Self {
        self.active = Some((key, look));
        self
    }

    /// The highlight as True glass: `lit` is where it belongs.
    fn draw_drop(&self, renderer: &mut Renderer, look: Look, lit: Rectangle, flow: Option<Flow>, origin: Vector) {
        let radius = look.active_tab().border.radius.top_left;
        let Some(flow) = flow else { return Glass::drop(look, 0.0).draw(renderer, lit, radius, 1.0) };
        let out = flow.drawn_out();
        // Drawn out, it gets thinner: it stays as much as it was.
        let thin = 1.0 - 0.22 * (out * 0.9).min(1.0);
        let place = |middle: f32, size: f32, thin: f32| {
            let across = if self.down { lit.width } else { lit.height };
            // Side tabs are as wide as their column: their drop only gets shorter.
            let (along, across) = if self.down { (size * thin, across - (1.0 - thin) * 24.0) } else { (size, across * thin) };
            if self.down {
                Rectangle { x: lit.center_x() - across / 2.0, y: origin.y + middle - along / 2.0, width: across, height: along }
            } else {
                Rectangle { x: origin.x + middle - along / 2.0, y: lit.center_y() - across / 2.0, width: along, height: across }
            }
        };
        let front = place(flow.front.value, flow.size.value, thin);
        // While they overlap they look like one long drop, with no shoulders; about to part, a neck forms between them, and
        // what follows is smaller.
        let long = flow.size.value * (1.0 - 0.45 * out.min(1.0));
        let apart = (out * flow.size.value - (flow.size.value + long) / 2.0) / flow.size.value.max(1.0);
        let parting = ((apart + 0.30) / 0.30).clamp(0.0, 1.0);
        let parting = parting * parting * (3.0 - 2.0 * parting);
        let rest = place(flow.rest.value, long, thin * (1.0 - 0.25 * parting));
        let extra = Extra { other: Some(Other::Drop(rest, 22.0 * parting + 0.01)), ..Default::default() };
        Glass::drop(look, (out * 2.5).min(1.0)).draw_with(renderer, front, radius, 1.0, extra);
    }
}

impl<Message> Meta for Strip<'_, Message> {}

impl<Message> Widget<Message, Theme, Renderer> for Strip<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(if self.down { Length::Fill } else { Length::Shrink }, Length::Shrink)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<StripState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(StripState::default())
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(&mut self.children);
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) {
        let size = <Self as Widget<Message, Theme, Renderer>>::size(self);
        let axis = if self.down { layout::flex::Axis::Vertical } else { layout::flex::Axis::Horizontal };
        let cache = &mut tree.state.downcast_mut::<StripState>().cache;
        let align = if self.down { iced::Alignment::Start } else { iced::Alignment::Center };
        tree.size = layout::flex::resolve(axis, renderer, limits, size.width, size.height, Padding::ZERO, self.spacing, align, &mut tree.children, &mut self.children, cache);
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout, viewport: &Rectangle, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds(), viewport);
        operation.traverse(&mut |operation| {
            for (child, (layout, tree)) in self.children.iter_mut().zip(layout.iter_mut(&mut tree.children)) {
                child.operate(tree, layout, viewport, renderer, operation);
            }
        });
    }

    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout, cursor: mouse::Cursor, renderer: &Renderer, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let origin = layout.bounds();
            let places: Vec<Rectangle> = layout.iter(&tree.children).map(|(l, _)| l.bounds() - Vector::new(origin.x, origin.y)).collect();
            let state = tree.state.downcast_mut::<StripState>();
            let first = state.keys.is_empty();
            let changed = state.keys != self.keys;
            let moves = on() && !first;
            // What is on screen now is where the next movement begins.
            let shown: HashMap<u64, f32> = state.home.iter().map(|(k, home)| (*k, home + state.away(*k))).collect();
            let shown_highlight = state.highlight();
            state.home = self.keys.iter().zip(&places).map(|(k, p)| (*k, if self.down { p.y } else { p.x })).collect();
            if changed {
                state.keys.clone_from(&self.keys);
                state.moving.clear();
                if moves {
                    for key in &self.keys {
                        let from = shown.get(key).copied();
                        if from.is_none_or(|f| (f - state.home[key]).abs() > 0.5) {
                            state.moving.insert(*key, (from, *now));
                        }
                    }
                }
            }
            let active = self.active.as_ref().map(|(k, _)| *k);
            state.lit = active.and_then(|k| self.keys.iter().position(|i| *i == k)).map(|i| places[i]);
            if changed || state.active != active {
                state.active = active;
                state.glide = shown_highlight.filter(|from| moves && Some(*from) != state.lit).map(|from| (from, *now));
                if let (Some((_, Look { liquid: true, .. })), Some((from, _))) = (self.active, state.glide) {
                    let along = if self.down { (from.center_y(), from.height) } else { (from.center_x(), from.width) };
                    state.flow.get_or_insert(Flow::at(along.0, along.1));
                }
            }
            if let (Some(flow), Some(lit)) = (&mut state.flow, state.lit) {
                state.glide = None;
                let (middle, size) = if self.down { (lit.center_y(), lit.height) } else { (lit.center_x(), lit.width) };
                if on() && flow.step(middle, size, *now) { shell.request_redraw() } else { state.flow = None }
            }
            state.now = Some(*now);
            let over = |since: Instant| now.saturating_duration_since(since) >= SLIDE;
            state.moving.retain(|_, (_, since)| !over(*since));
            state.glide.take_if(|(_, since)| over(*since));
            if !state.moving.is_empty() || state.glide.is_some() {
                shell.request_redraw();
            }
        }
        for (child, (layout, tree)) in self.children.iter_mut().zip(layout.iter_mut(&mut tree.children)) {
            child.update(tree, event, layout, cursor, renderer, shell, viewport);
        }
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        self.children.iter().zip(layout.iter(&tree.children)).map(|(child, (layout, tree))| child.mouse_interaction(tree, layout, cursor, viewport, renderer)).max().unwrap_or_default()
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout, cursor: mouse::Cursor, viewport: &Rectangle) {
        let state = tree.state.downcast_ref::<StripState>();
        // After one has gone, the others come from beyond the line's new end.
        let beyond = self.keys.iter().map(|k| state.away(*k)).fold(0.0, f32::max);
        let mut room = layout.bounds();
        if self.down { room.height += beyond } else { room.width += beyond }
        let Some(clip) = room.intersection(viewport) else { return };
        let origin = Vector::new(layout.bounds().x, layout.bounds().y);
        let active = self.active.as_ref().and_then(|(key, look)| {
            // Before the first frame was prepared: where it is.
            let place = || layout.iter(&tree.children).zip(&self.keys).find(|(_, k)| *k == key).map(|((l, _), _)| l.bounds());
            Some((state.highlight().map(|r| r + origin).or_else(place)?, *look))
        });
        if let Some((bounds, look)) = active.filter(|(_, look)| look.liquid) {
            self.draw_drop(renderer, look, bounds, state.flow, origin);
            // A layer of its own: within one, panes lie on top of flat boxes.
            return renderer.with_layer(clip, |renderer| self.draw_tabs(tree, renderer, theme, style, layout, cursor, viewport, clip));
        }
        if let Some((bounds, look)) = active {
            let style = look.active_tab();
            let quad = Quad { bounds, border: style.border, shadow: style.shadow, ..Default::default() };
            renderer.fill_quad(quad, style.background.unwrap_or(Color::TRANSPARENT.into()));
        }
        self.draw_tabs(tree, renderer, theme, style, layout, cursor, viewport, clip);
    }

    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout, renderer: &Renderer, viewport: &Rectangle, translation: Vector, window: Size) -> Vec<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.children, tree, layout, renderer, viewport, translation, window)
    }
}

impl<Message> Strip<'_, Message> {
    #[allow(clippy::too_many_arguments)]
    fn draw_tabs(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout, cursor: mouse::Cursor, viewport: &Rectangle, clip: Rectangle) {
        let state = tree.state.downcast_ref::<StripState>();
        for ((child, key), (layout, tree)) in self.children.iter().zip(&self.keys).zip(layout.iter(&tree.children)) {
            if !layout.bounds().intersects(&clip) {
                continue;
            }
            let draw = |renderer: &mut Renderer, clip: &Rectangle| child.draw(tree, renderer, theme, style, layout, cursor, clip);
            match state.moving.get(key) {
                // A new one unfolds.
                Some((None, since)) => {
                    let t = state.part(*since);
                    let mut open = layout.bounds();
                    if self.down { open.height *= t } else { open.width *= t }
                    if let Some(open) = open.intersection(&clip) {
                        renderer.with_layer(open, |renderer| draw(renderer, &open));
                    }
                }
                Some(_) => {
                    let away = state.away(*key);
                    let away = if self.down { Vector::new(0.0, away) } else { Vector::new(away, 0.0) };
                    renderer.with_layer(clip, |renderer| renderer.with_translation(away, |renderer| draw(renderer, viewport)));
                }
                None => draw(renderer, &clip),
            }
        }
    }
}

// ---------------------------------------------------------------- loading

/// The line under the toolbar while a page loads: it flows instead of jumping, runs to the end when the
/// page is there, and fades.
pub struct Progress {
    value: Option<f32>,
    color: Color,
    /// The tab: another one's line does not flow over into this one's.
    tab: u64,
}

struct ProgressState {
    tab: u64,
    shown: f32,
    strength: f32,
    last: Option<Instant>,
}

pub fn progress(value: Option<f32>, color: Color, tab: u64) -> Progress {
    // Never shown as empty: a fresh load already shows a little progress.
    Progress { value: value.map(|p| p.clamp(0.0, 1.0) * 0.9 + 0.1), color, tab }
}

impl Meta for Progress {}

impl<Message> Widget<Message, Theme, Renderer> for Progress {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(2.0))
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ProgressState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ProgressState { tab: self.tab, shown: self.value.unwrap_or(0.0), strength: self.value.map_or(0.0, |_| 1.0), last: None })
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) {
        tree.size = layout::atomic(limits, Length::Fill, 2.0);
    }

    fn update(&mut self, tree: &mut Tree, event: &Event, _layout: Layout, _cursor: mouse::Cursor, _renderer: &Renderer, shell: &mut Shell<'_, Message>, _viewport: &Rectangle) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else { return };
        let s = tree.state.downcast_mut::<ProgressState>();
        let passed = s.last.map_or(0.0, |last| now.saturating_duration_since(last).as_secs_f32()).min(0.03);
        s.last = Some(*now);
        if s.tab != self.tab || !on() {
            (s.tab, s.shown, s.strength) = (self.tab, self.value.unwrap_or(0.0), self.value.map_or(0.0, |_| 1.0));
            return;
        }
        if self.value.is_some_and(|v| s.strength < 1.0 || v < s.shown - 0.2) {
            // Another page begins.
            (s.shown, s.strength) = (0.0, 1.0);
        }
        if s.strength <= 0.0 {
            return;
        }
        let to = self.value.unwrap_or(1.0);
        s.shown += (to - s.shown) * (1.0 - (-passed * if self.value.is_some() { 9.0 } else { 22.0 }).exp());
        if self.value.is_none() && s.shown > 0.985 {
            s.strength = (s.strength - passed / 0.18).max(0.0);
        }
        if self.value.is_none() || (to - s.shown).abs() > 0.001 {
            // Often enough for a thin line; the page needs the time more.
            shell.request_redraw_at(RedrawRequest::At(*now + Duration::from_millis(16)));
        }
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, _theme: &Theme, _style: &renderer::Style, layout: Layout, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        let s = tree.state.downcast_ref::<ProgressState>();
        if s.strength > 0.0 {
            let bounds = Rectangle { width: layout.bounds().width * s.shown, ..layout.bounds() };
            renderer.fill_quad(Quad { bounds, ..Default::default() }, self.color.scale_alpha(s.strength));
        }
    }
}

/// A tab's mark while its page loads: a turning arc.
pub struct Spinner {
    color: Color,
}

struct SpinnerState {
    began: Instant,
    step: usize,
}

pub fn spinner(color: Color) -> Spinner {
    Spinner { color }
}

const SPINNER: f32 = 14.0;
/// It turns on for seconds while there is work to do: not as often as the screen could show.
const SPINNER_STEPS: usize = 24;
const SPINNER_FRAME: Duration = Duration::from_millis(33);

impl Meta for Spinner {}

impl<Message> Widget<Message, Theme, Renderer> for Spinner {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(SPINNER), Length::Fixed(SPINNER))
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SpinnerState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(SpinnerState { began: Instant::now(), step: 0 })
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) {
        tree.size = layout::atomic(limits, SPINNER, SPINNER);
    }

    fn update(&mut self, tree: &mut Tree, event: &Event, _layout: Layout, _cursor: mouse::Cursor, _renderer: &Renderer, shell: &mut Shell<'_, Message>, _viewport: &Rectangle) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let s = tree.state.downcast_mut::<SpinnerState>();
            let turns = now.saturating_duration_since(s.began).as_secs_f32() * 1.25;
            s.step = (turns.fract() * SPINNER_STEPS as f32) as usize % SPINNER_STEPS;
            shell.request_redraw_at(RedrawRequest::At(*now + SPINNER_FRAME));
        }
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, _theme: &Theme, _style: &renderer::Style, layout: Layout, _cursor: mouse::Cursor, viewport: &Rectangle) {
        // Each position drawn for itself: a small picture that is turned gets ragged.
        static ARCS: std::sync::LazyLock<Vec<svg::Handle>> = std::sync::LazyLock::new(|| {
            let arc = |i: usize| {
                let turned = i * 360 / SPINNER_STEPS;
                format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="3" stroke-linecap="round"><path transform="rotate({turned} 12 12)" d="M12 3a9 9 0 1 1-8.5 6"/></svg>"#)
            };
            (0..SPINNER_STEPS).map(|i| svg::Handle::from_memory(arc(i).into_bytes())).collect()
        });
        let s = tree.state.downcast_ref::<SpinnerState>();
        let arc = svg::Svg { handle: ARCS[s.step].clone(), color: Some(self.color), rotation: iced::Radians(0.0), opacity: 1.0 };
        renderer.draw_svg(arc, layout.bounds(), *viewport);
    }
}

// ---------------------------------------------------------------- switches

/// An on/off switch whose knob slides. True glass: it lifts off as a clear drop while it does, and bends what is beneath.
pub struct Switch<'a, Message> {
    look: Look,
    is_on: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
}

struct SwitchState {
    is_on: bool,
    /// When it set off, and from where.
    since: Option<(Instant, f32)>,
    /// Off 0, on 1.
    knob: f32,
    hovered: bool,
    /// True glass:
    held: bool,
    slides: Spring,
    lifts: Spring,
    clock: Clock,
}

pub fn switch<'a, Message>(look: Look, is_on: bool) -> Switch<'a, Message> {
    Switch { look, is_on, on_toggle: None }
}

impl<'a, Message> Switch<'a, Message> {
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }

    fn area(&self) -> Size {
        if self.look.liquid { Size::new(38.0, 20.0) } else { Size::new(32.0, 18.0) }
    }
}

impl<Message> Meta for Switch<'_, Message> {}

impl<Message> Widget<Message, Theme, Renderer> for Switch<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.area().width), Length::Fixed(self.area().height))
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SwitchState>()
    }

    fn state(&self) -> tree::State {
        let knob = self.is_on as u8 as f32;
        tree::State::new(SwitchState { is_on: self.is_on, since: None, knob, hovered: false, held: false, slides: Spring::at(knob), lifts: Spring::default(), clock: Clock::default() })
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) {
        tree.size = layout::atomic(limits, self.area().width, self.area().height);
    }

    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout, cursor: mouse::Cursor, _renderer: &Renderer, shell: &mut Shell<'_, Message>, _viewport: &Rectangle) {
        let s = tree.state.downcast_mut::<SwitchState>();
        let over = cursor.is_over(layout.bounds());
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if over => {
                if let Some(f) = &self.on_toggle {
                    s.held = true;
                    shell.publish(f(!self.is_on));
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if s.held => {
                s.held = false;
                shell.request_redraw();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                s.hovered = over;
                let to = self.is_on as u8 as f32;
                if self.look.liquid {
                    s.is_on = self.is_on;
                    if !on() {
                        (s.slides, s.lifts) = (Spring::at(to), Spring::default());
                    }
                    let passed = s.clock.passed(*now);
                    let slides = s.slides.step(to, Tuning(0.32, 0.80), passed);
                    let up = on() && (s.held || (s.slides.value - to).abs() > 0.12);
                    let lifts = s.lifts.step(up as u8 as f32, if up { Tuning(0.20, 0.80) } else { Tuning(0.36, 0.72) }, passed);
                    if slides || lifts { shell.request_redraw() } else { s.clock.stop() }
                    s.knob = s.slides.value;
                    return;
                }
                if s.is_on != self.is_on {
                    s.is_on = self.is_on;
                    // From where it is: it may be on its way.
                    s.since = on().then_some((*now, s.knob));
                }
                let (t, from) = s.since.map_or((1.0, to), |(since, from)| (part(since, *now, Duration::from_millis(150)), from));
                s.knob = from + (to - from) * ease(t);
                s.slides = Spring::at(to);
                if t < 1.0 {
                    shell.request_redraw();
                } else {
                    s.since = None;
                }
            }
            _ if over != s.hovered => shell.request_redraw(),
            _ => {}
        }
    }

    fn mouse_interaction(&self, _tree: &Tree, layout: Layout, cursor: mouse::Cursor, _viewport: &Rectangle, _renderer: &Renderer) -> mouse::Interaction {
        if self.on_toggle.is_some() && cursor.is_over(layout.bounds()) { mouse::Interaction::Pointer } else { mouse::Interaction::None }
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, _theme: &Theme, _style: &renderer::Style, layout: Layout, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        let s = tree.state.downcast_ref::<SwitchState>();
        let mix = |a: Color, b: Color| {
            let m = |a: f32, b: f32| a + (b - a) * s.knob.clamp(0.0, 1.0);
            Color { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: m(a.a, b.a) }
        };
        let off = self.look.text.scale_alpha(if s.hovered { 0.34 } else { 0.26 });
        let bounds = layout.bounds();
        let track = Quad { bounds, border: Border::default().rounded(bounds.height / 2.0), ..Default::default() };
        renderer.fill_quad(track, mix(off, self.look.accent));
        if self.look.liquid {
            let lift = s.lifts.value;
            // Quick, it is drawn out, and as much thinner.
            let quick = (s.slides.velocity.abs() / 14.0).min(1.0) * 0.22;
            let (width, height) = ((22.0 + 9.0 * lift) * (1.0 + quick), (16.0 + 10.0 * lift) / (1.0 + quick));
            let middle = Point::new(bounds.x + 13.0 + (bounds.width - 26.0) * s.slides.value, bounds.center_y());
            let knob = Rectangle { x: middle.x - width / 2.0, y: middle.y - height / 2.0, width, height };
            let extra = Extra { other: Some(Other::Beneath(bounds, mix(off, self.look.accent))), ..Default::default() };
            return Glass::knob(self.look, lift).draw_with(renderer, knob, height / 2.0, self.look.surface.a.max(0.0), extra);
        }
        let size = bounds.height - 6.0;
        let knob = Rectangle { x: bounds.x + 3.0 + (bounds.width - bounds.height) * s.knob, y: bounds.y + 3.0, width: size, height: size };
        // Between two pixels on its way: it would stutter otherwise.
        renderer.fill_quad(Quad { bounds: knob, border: Border::default().rounded(size / 2.0), snap: false, ..Default::default() }, mix(Color::WHITE, if self.look.dark { self.look.chrome } else { Color::WHITE }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eases_from_start_to_end() {
        assert_eq!((ease(0.0), ease(1.0), ease(2.0)), (0.0, 1.0, 1.0));
        assert!(ease(0.3) > 0.3 && ease(0.5) > ease(0.4));
    }

    #[test]
    fn springs_arrive_at_any_frame_rate() {
        let run = |passed: f32, steps: usize| {
            let mut s = Spring::default();
            (0..steps).for_each(|_| { s.step(1.0, Tuning(0.36, 0.62), passed); });
            s.value
        };
        assert!((run(1.0 / 60.0, 12) - run(1.0 / 240.0, 48)).abs() < 1e-3);
        for tuning in [Tuning(0.24, 0.78), Tuning(0.42, 0.92), Tuning(0.55, 1.0)] {
            let (mut s, mut frames) = (Spring::default(), 0);
            while s.step(1.0, tuning, 1.0 / 60.0) {
                frames += 1;
            }
            assert!(s.value == 1.0 && s.velocity == 0.0 && frames < 90, "{frames}");
        }
        // A frame that took seconds does no harm.
        let mut s = Spring::default();
        s.step(100.0, Tuning(0.48, 0.68), 5.0);
        assert!((s.value - 100.0).abs() < 1.0);
    }

    #[test]
    fn menus_grow_out_of_a_drop() {
        let menu = Rectangle { x: 100.0, y: 50.0, width: 220.0, height: 300.0 };
        assert_eq!(grown(menu, Point::new(310.0, 50.0), 1.0), menu);
        let drop = grown(menu, Point::new(310.0, 50.0), 0.0);
        assert_eq!((drop.x + drop.width, drop.y, drop.width, drop.height), (320.0, 50.0, 28.0, 28.0));
        assert!(grown(menu, Point::new(310.0, 50.0), 1.05).width - menu.width <= 8.0);
    }

    #[test]
    fn tabs_are_shown_on_their_way() {
        let begin = Instant::now();
        let mut s = StripState { now: Some(begin), ..Default::default() };
        s.home.insert(1, 100.0);
        s.moving.insert(1, (Some(300.0), begin));
        assert_eq!(s.away(1), 200.0);
        s.now = Some(begin + SLIDE);
        assert_eq!((s.away(1), s.away(2)), (0.0, 0.0));
    }
}
