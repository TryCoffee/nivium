//! Glass. The window has a soft background of its own, the start page's picture out of focus, and panes lie on it. All of
//! it is drawn here: nothing of the desktop shows through, so it looks the same on every desktop.
//!
//! There are two kinds. "Frosted glass" is smoked and still, over a background far out of focus. "True glass" is clear:
//! its edges bend what is behind them like a lens, and it moves like a liquid (`motion.rs`). The looks follow Rustify's (its
//! `rust-glass`), a music player.

use crate::motion::{self, Clock, Spring, Tuning, as_content};
use crate::style::Look;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{Meta, Operation, Tree, tree};
use iced::advanced::{Shell, Widget, overlay};
use iced::wgpu;
use iced::widget::shader::{self, Viewport};
use iced::{Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, Widget as _, mouse};
use iced::window;
use iced_wgpu::primitive::Renderer as _;
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, RwLock};

// ---------------------------------------------------------------- the background

/// Frosted glass: the background's size. It is far out of focus.
const WIDE: usize = 48;
const HIGH: usize = 27;
/// True glass: its longer side, at most. Sharp enough to give the glass something to bend.
pub const SHARP: usize = 384;
/// And how many sizes of it there are, each half of the one before: panes show it further out of focus.
const LEVELS: usize = 5;

/// A picture out of focus, in the light or dark that words can be read on.
#[derive(Debug, Clone, PartialEq)]
pub struct Backdrop {
    texels: Texels,
    /// Its colour as a whole.
    pub tone: Color,
}

#[derive(Debug, Clone, PartialEq)]
enum Texels {
    Soft(Vec<[f32; 3]>),
    Sharp { wide: usize, high: usize, levels: Vec<Vec<[u8; 4]>> },
}

static BACKDROP: RwLock<Option<Arc<Backdrop>>> = RwLock::new(None);

/// What all windows have behind them from their next frame on.
pub fn set(backdrop: Arc<Backdrop>) {
    *BACKDROP.write().unwrap() = Some(backdrop);
}

fn grey(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

impl Backdrop {
    /// From a picture of any size: its pixels, four bytes each, from the top left.
    pub fn new(pixels: &[u8], width: usize, height: usize, dark: bool) -> Self {
        let mut texels = gathered(pixels, width, height, WIDE, HIGH);
        for _ in 0..3 {
            texels = blurred(&texels, 1, WIDE, 3);
            texels = blurred(&texels, WIDE, HIGH, 3);
        }
        Self::toned(texels, dark)
    }

    /// The same for True glass: in its own shape, and only a little out of focus.
    pub fn sharp(pixels: &[u8], width: usize, height: usize, dark: bool) -> Self {
        let most = width.max(height).max(1);
        let side = |n: usize| if most <= SHARP { n } else { n * SHARP / most }.max(1);
        let (wide, high) = (side(width), side(height));
        let mut texels = gathered(pixels, width, height, wide, high);
        for _ in 0..2 {
            texels = blurred(&texels, 1, wide, 1);
            texels = blurred(&texels, wide, high, 1);
        }
        Self::levelled(texels, wide, high, dark)
    }

    /// Without a picture, for True glass: the quiet sky, with a few soft lights in it.
    pub fn plain_sharp(dark: bool) -> Self {
        let (wide, high) = (SHARP / 4, SHARP * 9 / 64);
        let (top, bottom) = if dark { ([0.16, 0.18, 0.30], [0.07, 0.07, 0.11]) } else { ([0.74, 0.81, 0.95], [0.95, 0.94, 0.97]) };
        // Where each is, how far it reaches, its colour and strength.
        let lights: [([f32; 2], f32, [f32; 3], f32); 5] = if dark {
            [([0.72, 0.02], 0.34, [0.36, 0.44, 0.92], 0.75), ([0.20, 0.10], 0.22, [0.62, 0.34, 0.78], 0.55), ([0.46, 0.05], 0.12, [0.30, 0.66, 0.86], 0.45), ([0.95, 0.55], 0.30, [0.40, 0.28, 0.66], 0.45), ([0.10, 0.85], 0.32, [0.20, 0.36, 0.66], 0.45)]
        } else {
            [([0.72, 0.02], 0.34, [0.56, 0.70, 1.00], 0.70), ([0.20, 0.10], 0.22, [0.92, 0.74, 0.95], 0.60), ([0.46, 0.05], 0.12, [0.62, 0.90, 0.98], 0.50), ([0.95, 0.55], 0.30, [0.82, 0.78, 1.00], 0.55), ([0.10, 0.85], 0.32, [0.72, 0.86, 1.00], 0.55)]
        };
        let texel = |i: usize| {
            let (x, y) = ((i % wide) as f32 / wide as f32, (i / wide) as f32 / high as f32);
            let mut c = [0, 1, 2].map(|c| top[c] + (bottom[c] - top[c]) * y);
            for (at, far, light, strength) in lights {
                let away = ((x - at[0]).powi(2) + ((y - at[1]) * 9.0 / 16.0).powi(2)) / (far * far);
                let near = strength * (-2.2 * away).exp();
                (0..3).for_each(|i| c[i] += (light[i] - c[i]) * near);
            }
            c
        };
        Self::levelled((0..wide * high).map(texel).collect(), wide, high, dark)
    }

    /// Words can be read on it, but it keeps more of its own lights and colours.
    fn levelled(mut texels: Vec<[f32; 3]>, wide: usize, high: usize, dark: bool) -> Self {
        let all = mean(&texels);
        let whole = grey(all).max(0.01);
        for (i, t) in texels.iter_mut().enumerate() {
            let down = (i / wide) as f32 / (high - 1).max(1) as f32;
            let from = grey(*t).max(0.004);
            let share = from / whole;
            // Lights take on the colour of the whole: a pale moon, made this dark, would be a brown spot in a blue sky.
            let lent = ((share - 1.2) / 1.8).clamp(0.0, 1.0) * 0.8;
            (0..3).for_each(|c| t[c] += (all[c] * share - t[c]) * lent);
            *t = if dark {
                // Never quite the lightest there may be: a moon is still lighter than the sky around it.
                const MOST: f32 = 0.345;
                let to = 0.285 * share.powf(0.95) * (1.10 - 0.20 * down);
                lit(*t, (MOST * (1.0 - (-to / MOST).exp())).max(0.045), 1.0)
            } else {
                let to = (0.845 * share.powf(0.50) * (1.02 - 0.04 * down)).clamp(0.71, 0.965);
                // Dark things made this light would shine in colours they never had.
                lit(*t, to, 0.85 * (from / to).min(1.0).powf(0.6))
            };
        }
        let [r, g, b] = mean(&texels);
        let mut levels = vec![texels.iter().map(|t| { let [r, g, b] = t.map(|c| (c * 255.0 + 0.5) as u8); [r, g, b, 255] }).collect::<Vec<_>>()];
        let size = |n: usize, level: usize| (n >> level).max(1);
        for level in 1..LEVELS {
            let (before, w, h) = (&levels[level - 1], size(wide, level - 1), size(high, level - 1));
            let texel = |i: usize| {
                let (x, y) = (i % size(wide, level) * 2, i / size(wide, level) * 2);
                let four = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)].map(|(x, y)| before[y.min(h - 1) * w + x.min(w - 1)]);
                [0, 1, 2, 3].map(|c| ((four.iter().map(|t| t[c] as u32).sum::<u32>() + 2) / 4) as u8)
            };
            let next = (0..size(wide, level) * size(high, level)).map(texel).collect();
            levels.push(next);
        }
        Self { texels: Texels::Sharp { wide, high, levels }, tone: Color::from_rgb(r, g, b) }
    }

    /// Without a picture: a quiet sky.
    pub fn plain(dark: bool) -> Self {
        let (top, bottom, glow) = if dark { ([0.21, 0.23, 0.33], [0.09, 0.09, 0.13], [0.42, 0.48, 0.80]) } else { ([0.80, 0.85, 0.94], [0.93, 0.93, 0.96], [0.62, 0.74, 1.00]) };
        let texel = |i: usize| {
            let (x, y) = ((i % WIDE) as f32 / WIDE as f32, (i / WIDE) as f32 / HIGH as f32);
            let near = (1.0 - ((x - 0.7) / 0.8).powi(2) - ((y - 0.05) / 0.9).powi(2)).max(0.0).powi(2) * 0.5;
            [0, 1, 2].map(|c| { let base = top[c] + (bottom[c] - top[c]) * y; base + (glow[c] - base) * near })
        };
        Self::toned((0..WIDE * HIGH).map(texel).collect(), dark)
    }

    /// Brought to an even light: whatever the picture, words stand out from it.
    fn toned(mut texels: Vec<[f32; 3]>, dark: bool) -> Self {
        let whole = grey(mean(&texels)).max(0.01);
        for (i, t) in texels.iter_mut().enumerate() {
            let down = (i / WIDE) as f32 / (HIGH - 1) as f32;
            if dark {
                // Differences stay, softened; brighter above than below.
                let to = (0.265 * (grey(*t).max(0.01) / whole).powf(0.50) * (1.15 - 0.32 * down)).clamp(0.15, 0.34);
                *t = lit(*t, to, 0.72);
            } else {
                let to = (0.845 * (grey(*t).max(0.01) / whole).powf(0.22) * (1.03 - 0.06 * down)).clamp(0.74, 0.93);
                *t = lit(*t, to, 0.6);
            }
        }
        let [r, g, b] = mean(&texels);
        Self { texels: Texels::Soft(texels), tone: Color::from_rgb(r, g, b) }
    }
}

/// This colour, as light as `to`, with this much of its hue.
fn lit(c: [f32; 3], to: f32, hue: f32) -> [f32; 3] {
    let from = grey(c);
    if from < 0.004 {
        return [to; 3];
    }
    // Not more colour than there is room for at this lightness.
    let most = c.iter().map(|v| (v - from).abs() / from).fold(0.001, f32::max);
    let room = (0.42_f32).min((1.0 - to) / to) / most;
    c.map(|v| (to + (v - from) / from * to * hue * room.min(1.0)).clamp(0.0, 1.0))
}

fn mean(all: &[[f32; 3]]) -> [f32; 3] {
    [0, 1, 2].map(|c| all.iter().map(|t| t[c]).sum::<f32>() / all.len() as f32)
}

/// The picture in so many texels.
fn gathered(pixels: &[u8], width: usize, height: usize, wide: usize, high: usize) -> Vec<[f32; 3]> {
    let mut texels = vec![[0.0; 3]; wide * high];
    for (i, texel) in texels.iter_mut().enumerate() {
        let across = |n: usize, of: usize, size: usize| (n * size / of)..((n + 1) * size / of).max(n * size / of + 1);
        let (columns, rows) = (across(i % wide, wide, width), across(i / wide, high, height));
        // Every pixel of a small picture, some of a big one's.
        let step = (columns.len() / 8).max(1);
        let mut count = 0.0;
        for y in rows.step_by(step) {
            for x in columns.clone().step_by(step) {
                let at = (y * width + x) * 4;
                if let Some(p) = pixels.get(at..at + 3) {
                    (0..3).for_each(|c| texel[c] += p[c] as f32 / 255.0);
                    count += 1.0;
                }
            }
        }
        *texel = texel.map(|c| c / f32::max(count, 1.0));
    }
    texels
}

/// Each with its neighbours along a line of `long`, `step` apart.
fn blurred(texels: &[[f32; 3]], step: usize, long: usize, far: isize) -> Vec<[f32; 3]> {
    (0..texels.len())
        .map(|i| {
            let n = (i / step % long) as isize;
            let mut sum = [0.0; 3];
            for d in -far..=far {
                let there = (n + d).clamp(0, long as isize - 1) - n;
                let t = texels[(i as isize + there * step as isize) as usize];
                (0..3).for_each(|c| sum[c] += t[c]);
            }
            sum.map(|s| s / (2 * far + 1) as f32)
        })
        .collect()
}

// ---------------------------------------------------------------- panes

/// What a pane is made of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    /// What lies behind it goes from this (black) to this (white).
    range: (f32, f32),
    saturation: f32,
    /// The shade along the upper edge of something sunk in.
    sunk: f32,
    glow: f32,
    rim: f32,
    shadow: (f32, f32, f32),
    lens: Option<Lens>,
}

/// True glass: the edge of a pane, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lens {
    /// How far it bends what is behind it, and how wide it is.
    bend: f32,
    deep: f32,
    /// How far colours part, as a share of the bend.
    fringe: f32,
    /// How far out of focus the pane shows what is behind (0: as it is; each step halves the detail).
    blur: f32,
}

const EDGE: Lens = Lens { bend: 80.0, deep: 24.0, fringe: 0.24, blur: 2.0 };

impl Glass {
    /// Side tabs, groups of buttons.
    pub fn smoke(look: Look) -> Self {
        match (look.dark, look.liquid) {
            (true, false) => Self { range: (0.045, 0.50), saturation: 1.2, sunk: 0.12, glow: 0.10, rim: 0.55, shadow: (0.16, 14.0, 4.0), lens: None },
            (false, false) => Self { range: (0.58, 1.03), saturation: 1.3, sunk: 0.0, glow: 0.30, rim: 0.95, shadow: (0.10, 14.0, 4.0), lens: None },
            (true, true) => Self { range: (0.035, 0.66), saturation: 1.45, sunk: 0.10, glow: 0.12, rim: 0.62, shadow: (0.20, 16.0, 5.0), lens: Some(EDGE) },
            (false, true) => Self { range: (0.12, 1.03), saturation: 1.45, sunk: 0.05, glow: 0.34, rim: 0.95, shadow: (0.12, 16.0, 5.0), lens: Some(EDGE) },
        }
    }

    /// Fields to type in.
    pub fn field(look: Look, focused: bool) -> Self {
        match (look.dark, look.liquid) {
            (true, false) => Self { range: if focused { (0.02, 0.52) } else { (0.03, 0.68) }, saturation: 1.15, sunk: 0.30, glow: 0.05, rim: 0.60, shadow: (0.0, 1.0, 0.0), lens: None },
            (false, false) => Self { range: (if focused { 0.76 } else { 0.70 }, 1.04), saturation: 1.2, sunk: 0.09, glow: 0.25, rim: 0.95, shadow: (0.05, 8.0, 2.0), lens: None },
            (true, true) => Self { range: if focused { (0.02, 0.50) } else { (0.03, 0.62) }, saturation: 1.4, sunk: 0.16, ..Self::smoke(look) },
            (false, true) => Self { range: (if focused { 0.46 } else { 0.28 }, 1.03), ..Self::smoke(look) },
        }
    }

    /// Menus and boxes, over anything.
    pub fn menu(look: Look) -> Self {
        match (look.dark, look.liquid) {
            (true, false) => Self { range: (0.055, 0.46), saturation: 1.2, sunk: 0.10, glow: 0.08, rim: 0.60, shadow: (0.42, 30.0, 10.0), lens: None },
            (false, false) => Self { range: (0.72, 1.03), saturation: 1.3, sunk: 0.0, glow: 0.25, rim: 1.0, shadow: (0.20, 30.0, 10.0), lens: None },
            (true, true) => Self { range: (0.05, 0.50), shadow: (0.44, 32.0, 12.0), lens: Some(Lens { bend: 130.0, deep: 34.0, blur: 3.0, ..EDGE }), ..Self::smoke(look) },
            (false, true) => Self { range: (0.62, 1.02), shadow: (0.22, 32.0, 12.0), lens: Some(Lens { bend: 130.0, deep: 34.0, blur: 3.0, ..EDGE }), ..Self::smoke(look) },
        }
    }

    /// Beneath the page.
    pub fn page(look: Look) -> Self {
        Self { glow: 0.0, rim: if look.dark { 0.45 } else { 0.7 }, sunk: 0.0, shadow: (if look.dark { 0.30 } else { 0.14 }, 16.0, 4.0), ..Self::smoke(look) }
    }

    /// True glass over a picture that can be seen: as clear as words allow.
    pub fn clear(look: Look) -> Self {
        let range = if look.dark { (0.0, 0.86) } else { (0.16, 1.02) };
        Self { range, saturation: 1.3, sunk: 0.06, shadow: (if look.dark { 0.30 } else { 0.16 }, 22.0, 7.0), lens: Some(Lens { bend: 95.0, deep: 26.0, fringe: 0.26, blur: 1.2 }), ..Self::smoke(look) }
    }

    /// True glass: what settings lie on.
    pub fn card(look: Look) -> Self {
        let range = if look.dark { (0.045, 0.96) } else { (0.24, 1.03) };
        Self { range, saturation: 1.25, sunk: 0.04, rim: if look.dark { 0.42 } else { 0.95 }, shadow: (if look.dark { 0.14 } else { 0.08 }, 14.0, 4.0), lens: Some(Lens { bend: 120.0, deep: 32.0, blur: 2.4, ..EDGE }), ..Self::smoke(look) }
    }

    /// True glass: the drop behind the active tab. `lifted` (0 to 1): on its way to another one.
    pub fn drop(look: Look, lifted: f32) -> Self {
        let range = if look.dark { (0.105 + 0.03 * lifted, 0.96) } else { (0.66, 1.05) };
        Self { range, sunk: 0.0, glow: if look.dark { 0.14 + 0.10 * lifted } else { 0.5 }, rim: if look.dark { 0.70 + 0.25 * lifted } else { 1.0 }, shadow: (if look.dark { 0.16 } else { 0.12 }, 9.0, 2.0), lens: Some(Lens { bend: 60.0 + 30.0 * lifted, deep: 17.0, fringe: 0.28, blur: 1.6 - lifted }), ..Self::smoke(look) }
    }

    /// True glass: a switch's knob. White at rest, a clear drop when `lifted`.
    pub fn knob(look: Look, lifted: f32) -> Self {
        let to = |a: f32, b: f32| a + (b - a) * lifted.clamp(0.0, 1.0);
        Self { range: (to(0.97, 0.06), to(1.0, 1.02)), saturation: 1.2, sunk: 0.0, glow: to(0.0, 0.22), rim: to(0.0, 0.9), shadow: (to(0.22, 0.26), to(4.0, 9.0), to(1.0, 3.0)), lens: Some(Lens { bend: 9.0, deep: 9.0, fringe: 0.22, blur: 1.0 }), ..Self::smoke(look) }
    }

    /// With a shadow this strong (0: none, 1: a menu's).
    pub fn raised(self, look: Look, by: f32) -> Self {
        let (from, to) = (self.shadow, Self::menu(look).shadow);
        let part = |a: f32, b: f32| a + (b - a) * by;
        Self { shadow: (part(from.0, to.0), part(from.1, to.1), part(from.2, to.2)), ..self }
    }

    pub fn is_liquid(&self) -> bool {
        self.lens.is_some()
    }

    /// Without one.
    pub fn flat(self) -> Self {
        Self { shadow: (0.0, 1.0, 0.0), ..self }
    }

    /// How far its shadow goes: room for it is part of what is drawn.
    fn reach(&self) -> f32 {
        if self.shadow.0 > 0.0 { (self.shadow.1 * 1.9 + self.shadow.2).ceil() } else { 1.0 }
    }

    /// Draws a pane there.
    pub fn draw(self, renderer: &mut Renderer, bounds: Rectangle, radius: f32, opacity: f32) {
        self.draw_with(renderer, bounds, radius, opacity, Extra::default());
    }

    /// The same with what only True glass has.
    pub fn draw_with(self, renderer: &mut Renderer, pane: Rectangle, radius: f32, opacity: f32, extra: Extra) {
        let all = match extra.other {
            Some(Other::Drop(second, _)) => pane.union(&second),
            _ => pane,
        };
        let bounds = all.expand(self.reach());
        // Kept from its own corner on: a scrolled or moving one is somewhere else in the window.
        renderer.draw_primitive(bounds, Primitive { what: What::Pane(self), radius, opacity, pane, extra, frame: FRAME.get(), from: bounds.position(), slot: AtomicU32::new(0) });
    }
}

/// What True glass can have besides.
#[derive(Debug, Clone, Copy, Default)]
pub struct Extra {
    /// Light where it is pressed, and how strong (0 to 1).
    pub press: Option<(Point, f32)>,
    pub other: Option<Other>,
}

#[derive(Debug, Clone, Copy)]
pub enum Other {
    /// Another drop, which it flows into where they are this close.
    Drop(Rectangle, f32),
    /// A flat pill beneath it, which it bends.
    Beneath(Rectangle, Color),
}

thread_local! {
    /// While the start page is drawn: where its picture lies.
    static FRAME: Cell<Option<Rectangle>> = const { Cell::new(None) };
}

#[derive(Debug, Clone, Copy)]
enum What {
    /// The window's background, for True glass or not.
    Behind(bool),
    Pane(Glass),
    /// The opening the page shows through.
    Opening,
    /// Nothing, but what is on it lies on the start page's picture.
    Picture,
}

/// Something on a pane, or on the window's background.
pub struct On<'a, Message> {
    content: Element<'a, Message>,
    what: What,
    radius: f32,
    opacity: f32,
    /// How far the pane goes beyond its content.
    beyond: f32,
    /// True glass: it swells and lights up when pressed.
    gives: bool,
}

/// `content` on a pane.
pub fn on<'a, Message: 'a>(glass: Glass, radius: f32, content: impl Widget<Message, Theme, Renderer> + 'a) -> On<'a, Message> {
    On { content: content.boxed(), what: What::Pane(glass), radius, opacity: 1.0, beyond: 0.0, gives: false }
}

/// The same if the look is glass; else `content` as it is.
pub fn if_glass<'a, Message: 'a>(look: Look, glass: fn(Look) -> Glass, radius: f32, content: impl Widget<Message, Theme, Renderer> + 'a) -> Element<'a, Message> {
    if look.glass { on(glass(look), radius, content).opacity(look.surface.a).gives().boxed() } else { content.boxed() }
}

/// The whole window: `content` on its background.
pub fn window<'a, Message: 'a>(look: Look, content: impl Widget<Message, Theme, Renderer> + 'a) -> On<'a, Message> {
    On { content: content.boxed(), what: What::Behind(look.liquid), radius: 0.0, opacity: 1.0, beyond: 0.0, gives: false }
}

/// The start page: True glass on it bends its picture, not the window's background.
pub fn picture<'a, Message: 'a>(content: impl Widget<Message, Theme, Renderer> + 'a) -> On<'a, Message> {
    On { content: content.boxed(), what: What::Picture, radius: 0.0, opacity: 1.0, beyond: 0.0, gives: false }
}

impl<Message> On<'_, Message> {
    pub fn opacity(self, opacity: f32) -> Self {
        Self { opacity, ..self }
    }

    pub fn beyond(self, beyond: f32) -> Self {
        Self { beyond, ..self }
    }

    pub fn gives(self) -> Self {
        Self { gives: true, ..self }
    }
}

/// How far a pane gives under the pointer.
#[derive(Default)]
struct Press {
    held: bool,
    at: Point,
    swell: Spring,
    light: Spring,
    clock: Clock,
}

impl<Message> Meta for On<'_, Message> {}

impl<Message> Widget<Message, Theme, Renderer> for On<'_, Message> {
    as_content!();

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Press>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Press::default())
    }

    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout, cursor: mouse::Cursor, renderer: &Renderer, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        self.content.update(&mut tree.children[0], event, layout, cursor, renderer, shell, viewport);
        if !self.gives || !matches!(self.what, What::Pane(Glass { lens: Some(_), .. })) || !motion::on() {
            return;
        }
        let press = tree.state.downcast_mut::<Press>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if cursor.is_over(layout.bounds()) => {
                press.held = true;
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if press.held => {
                press.held = false;
                shell.request_redraw();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                let held = press.held as u8 as f32;
                if let (true, Some(at)) = (press.held, cursor.position()) {
                    let bounds = layout.bounds();
                    press.at = Point::new(at.x.clamp(bounds.x, bounds.x + bounds.width), at.y.clamp(bounds.y, bounds.y + bounds.height));
                }
                let passed = press.clock.passed(*now);
                let swells = press.swell.step(held, if press.held { Tuning(0.24, 0.78) } else { Tuning(0.40, 0.80) }, passed);
                let shines = press.light.step(held, if press.held { Tuning(0.16, 1.0) } else { Tuning(0.55, 1.0) }, passed);
                if swells || shines { shell.request_redraw() } else { press.clock.stop() }
            }
            _ => {}
        }
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout, cursor: mouse::Cursor, viewport: &Rectangle) {
        let bounds = layout.bounds().expand(self.beyond);
        match self.what {
            What::Pane(glass) => {
                let press = tree.state.downcast_ref::<Press>();
                // By as much on every side: long ones do not balloon.
                let swell = (bounds.height * 0.16).min(6.0) * 0.5 * press.swell.value;
                let extra = Extra { press: (press.light.value > 0.0).then_some((press.at, press.light.value)), ..Default::default() };
                glass.draw_with(renderer, if swell == 0.0 { bounds } else { bounds.expand(swell) }, self.radius + self.beyond + swell, self.opacity, extra);
            }
            What::Picture => {
                FRAME.set(Some(bounds));
                self.content.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
                return FRAME.set(None);
            }
            what => renderer.draw_primitive(bounds, Primitive { radius: self.radius, opacity: self.opacity, ..Primitive::whole(what) }),
        }
        // A layer of its own: within one, panes lie on top of flat boxes.
        renderer.with_layer(*viewport, |renderer| self.content.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport));
    }
}

/// An opening with round corners, through which the page beneath the window shows.
pub struct Opening(pub f32);

impl<Message> shader::Program<Message> for Opening {
    type State = ();
    type Primitive = Primitive;

    fn draw(&self, _state: &(), _cursor: mouse::Cursor, _bounds: Rectangle) -> Primitive {
        Primitive { radius: self.0, ..Primitive::whole(What::Opening) }
    }
}

// ---------------------------------------------------------------- on the graphics card

#[derive(Debug)]
pub struct Primitive {
    what: What,
    radius: f32,
    opacity: f32,
    /// True glass: where it is, and with it what else there is, as seen from this point.
    pane: Rectangle,
    extra: Extra,
    /// What the background's picture lies in, if not in the window.
    frame: Option<Rectangle>,
    from: Point,
    /// Its place among the frame's.
    slot: AtomicU32,
}

impl Primitive {
    /// All of the place it is given.
    fn whole(what: What) -> Self {
        Self { what, radius: 0.0, opacity: 1.0, pane: Rectangle::default(), extra: Extra::default(), frame: None, from: Point::ORIGIN, slot: AtomicU32::new(0) }
    }
}

type Raw = [[f32; 4]; 10];
const RAW: u64 = std::mem::size_of::<Raw>() as u64;

pub struct Pipeline {
    /// Each is made when it is first needed (`WAYS`).
    ways: [Option<wgpu::RenderPipeline>; 3],
    module: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    bound: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    texture: wgpu::Texture,
    group: wgpu::BindGroup,
    /// What the texture holds.
    shown: Option<Arc<Backdrop>>,
    /// This frame's, and where they lie on the card.
    frame: Vec<Raw>,
    buffer: wgpu::Buffer,
}

/// Frosted glass, True glass, the page's opening: the shader's three ways to draw.
const WAYS: [&str; 3] = ["fs", "liquid", "opening"];

fn buffer(device: &wgpu::Device, room: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("glass"), size: room * RAW, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

/// A number from 0 to 1 in 16 bits (half precision): fine enough for soft dark colours.
fn half(v: f32) -> u16 {
    let bits = v.clamp(0.0, 1.0).to_bits();
    let exponent = (bits >> 23) as i32 - 127 + 15;
    if exponent <= 0 { 0 } else { ((exponent as u32) << 10 | (bits >> 13 & 0x3ff)) as u16 }
}

impl Pipeline {
    /// The card's place for a backdrop of this kind and size.
    fn place(device: &wgpu::Device, bound: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler, (wide, high, levels): (usize, usize, usize), format: wgpu::TextureFormat) -> (wgpu::Texture, wgpu::BindGroup) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass"),
            size: wgpu::Extent3d { width: wide as u32, height: high as u32, depth_or_array_layers: 1 },
            mip_level_count: levels as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass"),
            layout: bound,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        });
        (texture, group)
    }

    fn show(&mut self, backdrop: Arc<Backdrop>, device: &wgpu::Device, queue: &wgpu::Queue) {
        let (size, format) = match &backdrop.texels {
            Texels::Soft(_) => ((WIDE, HIGH, 1), wgpu::TextureFormat::Rgba16Float),
            // A small picture has fewer sizes.
            Texels::Sharp { wide, high, levels } => ((*wide, *high, levels.len().min(wide.max(high).ilog2() as usize + 1)), wgpu::TextureFormat::Rgba8Unorm),
        };
        if (self.texture.width() as usize, self.texture.height() as usize, self.texture.format()) != (size.0, size.1, format) {
            (self.texture, self.group) = Self::place(device, &self.bound, &self.sampler, size, format);
        }
        let write = |level: usize, texels: &[u8], across: u32| {
            let size = self.texture.size().mip_level_size(level as u32, wgpu::TextureDimension::D2);
            let there = wgpu::TexelCopyTextureInfo { mip_level: level as u32, ..self.texture.as_image_copy() };
            queue.write_texture(there, texels, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size.width * across), rows_per_image: None }, size);
        };
        match &backdrop.texels {
            Texels::Soft(texels) => {
                let texels: Vec<u16> = texels.iter().flat_map(|t| [half(t[0]), half(t[1]), half(t[2]), half(1.0)]).collect();
                write(0, bytemuck::cast_slice(&texels), 8);
            }
            Texels::Sharp { levels, .. } => levels.iter().take(size.2).enumerate().for_each(|(i, texels)| write(i, bytemuck::cast_slice(texels), 4)),
        }
        self.shown = Some(backdrop);
    }

    fn make(&self, device: &wgpu::Device, way: usize) -> wgpu::RenderPipeline {
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Float32x4];
        let less = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let blend = if WAYS[way] == "opening" { wgpu::BlendState { color: less, alpha: less } } else { wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glass"),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.module,
                entry_point: Some("vs"),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: RAW, step_mode: wgpu::VertexStepMode::Instance, attributes: &attributes })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.module,
                entry_point: Some(WAYS[way]),
                targets: &[Some(wgpu::ColorTargetState { format: self.format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: wgpu::PipelineCompilationOptions { constants: &[("LINEAR", if self.format.is_srgb() { 1.0 } else { 0.0 })], ..Default::default() },
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
    }
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("glass"), source: wgpu::ShaderSource::Wgsl(include_str!("glass.wgsl").into()) });
        let entries = [
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            },
            wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
        ];
        let bound = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("glass"), entries: &entries });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("glass"), bind_group_layouts: &[Some(&bound)], immediate_size: 0 });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("glass"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let (texture, group) = Self::place(device, &bound, &sampler, (WIDE, HIGH, 1), wgpu::TextureFormat::Rgba16Float);
        Self { ways: [None, None, None], module, layout, format, bound, sampler, texture, group, shown: None, frame: vec![], buffer: buffer(device, 64) }
    }

    fn trim(&mut self) {
        self.frame.clear();
    }
}

impl Primitive {
    /// Which of the `WAYS` it is drawn.
    fn way(&self) -> usize {
        match self.what {
            What::Opening => 2,
            What::Behind(true) | What::Pane(Glass { lens: Some(_), .. }) => 1,
            _ => 0,
        }
    }
}

/// Where a picture of this shape lies if it covers this place, as the start page shows its own.
fn cover(place: Rectangle, shape: f32) -> Rectangle {
    let (width, height) = if place.width > place.height * shape { (place.width, place.width / shape) } else { (place.height * shape, place.height) };
    Rectangle { x: place.x + (place.width - width) / 2.0, y: place.y + (place.height - height) / 2.0, width, height }
}

impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;

    fn prepare(&self, pipeline: &mut Pipeline, device: &wgpu::Device, queue: &wgpu::Queue, bounds: &Rectangle, viewport: &Viewport) {
        let backdrop = BACKDROP.read().unwrap().clone();
        if let Some(backdrop) = backdrop.filter(|b| !pipeline.shown.as_ref().is_some_and(|s| Arc::ptr_eq(s, b))) {
            pipeline.show(backdrop, device, queue);
        }
        let way = self.way();
        if pipeline.ways[way].is_none() {
            pipeline.ways[way] = Some(pipeline.make(device, way));
        }
        let scale = viewport.scale_factor() as f32;
        let window = viewport.physical_size();
        let (glass, around) = match self.what {
            What::Pane(glass) => (glass, glass.reach()),
            _ => (Glass { range: (0.0, 1.0), saturation: 1.0, sunk: 0.0, glow: 0.0, rim: 0.0, shadow: (0.0, 1.0, 0.0), lens: None }, 0.0),
        };
        let place = |r: Rectangle| [r.x * scale, r.y * scale, r.width * scale, r.height * scale];
        let mut raw: Raw = [
            place(bounds.shrink(around)),
            [self.radius * scale, scale, self.opacity, if matches!(self.what, What::Behind(_)) { 1.0 } else { 0.0 }],
            [glass.range.0, glass.range.1, glass.saturation, glass.sunk],
            [glass.glow, glass.rim, glass.shadow.0, glass.shadow.1 * scale],
            [window.width as f32, window.height as f32, glass.shadow.2 * scale, 0.0],
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
        ];
        if WAYS[way] == "liquid" {
            // It may have been moved since it was drawn, by scrolling for example.
            let moved = bounds.position() - self.from;
            let whole = self.frame.map_or_else(|| Rectangle::with_size(viewport.logical_size()), |frame| frame + moved);
            raw[5] = place(cover(whole, pipeline.texture.width() as f32 / pipeline.texture.height() as f32));
            if let Some(lens) = glass.lens {
                raw[0] = place(self.pane + moved);
                raw[6] = [lens.bend, lens.deep, lens.fringe, lens.blur.clamp(0.0, pipeline.texture.mip_level_count() as f32 - 1.0)];
            }
            if let Some((at, strength)) = self.extra.press {
                let at = at + moved;
                raw[7] = [at.x * scale, at.y * scale, strength, 70.0 * scale];
            }
            match self.extra.other {
                Some(Other::Drop(second, close)) => (raw[8], raw[4][3]) = (place(second + moved), close * scale),
                Some(Other::Beneath(pill, color)) => (raw[8], raw[9]) = (place(pill + moved), [color.r, color.g, color.b, color.a]),
                None => {}
            }
        }
        let slot = pipeline.frame.len();
        self.slot.store(slot as u32, Ordering::Relaxed);
        pipeline.frame.push(raw);
        if pipeline.frame.len() as u64 * RAW > pipeline.buffer.size() {
            pipeline.buffer = buffer(device, 2 * pipeline.frame.len() as u64);
            queue.write_buffer(&pipeline.buffer, 0, bytemuck::cast_slice(&pipeline.frame));
        } else {
            queue.write_buffer(&pipeline.buffer, slot as u64 * RAW, bytemuck::cast_slice(&raw));
        }
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let Some(way) = &pipeline.ways[self.way()] else { return true };
        let slot = self.slot.load(Ordering::Relaxed);
        pass.set_pipeline(way);
        pass.set_bind_group(0, &pipeline.group, &[]);
        pass.set_vertex_buffer(0, pipeline.buffer.slice(..));
        pass.draw(0..3, slot..slot + 1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How well this can be told from that (WCAG).
    fn contrast(a: Color, b: Color) -> f32 {
        let light = |c: Color| { let [r, g, b, _] = c.into_linear(); 0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05 };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    /// Pictures of every sort, as this kind of glass has them behind it.
    fn backdrops(dark: bool, sharp: bool) -> Vec<Backdrop> {
        let flat = |c: [u8; 3]| [c[0], c[1], c[2], 255].repeat(64 * 36);
        let halves: Vec<u8> = (0..64 * 36).flat_map(|i| if i % 64 < 32 { [255, 255, 255, 255] } else { [0, 0, 0, 255] }).collect();
        let make = if sharp { Backdrop::sharp } else { Backdrop::new };
        let mut all: Vec<_> = [[0, 0, 0], [255, 255, 255], [255, 0, 0], [0, 0, 255], [255, 240, 0]].map(|c| make(&flat(c), 64, 36, dark)).into();
        all.push(make(&halves, 64, 36, dark));
        all.push(if sharp { Backdrop::plain_sharp(dark) } else { Backdrop::plain(dark) });
        all.extend((0..20).map(|n| crate::scene::backdrop(n, dark, sharp)));
        all
    }

    fn colors(backdrop: &Backdrop) -> Vec<[f32; 3]> {
        match &backdrop.texels {
            Texels::Soft(texels) => texels.clone(),
            Texels::Sharp { levels, .. } => levels.iter().flatten().map(|t| [t[0], t[1], t[2]].map(|c| c as f32 / 255.0)).collect(),
        }
    }

    #[test]
    fn words_can_be_read_on_any_picture() {
        for (dark, sharp) in [(true, false), (false, false), (true, true), (false, true)] {
            for backdrop in backdrops(dark, sharp) {
                let look = if dark { Look::DARK } else { Look::LIGHT }.glassed(backdrop.tone, sharp);
                let light = grey([backdrop.tone.r, backdrop.tone.g, backdrop.tone.b]);
                assert!(match (dark, sharp) { (true, false) => 0.18..0.32, (true, true) => 0.06..0.32, (false, false) => 0.76..0.95, (false, true) => 0.66..0.97 }.contains(&light), "{light}");
                assert!(contrast(look.text, look.surface) > 7.0 && contrast(look.muted, look.surface) > 4.5);
                for t in colors(&backdrop) {
                    let there = Color::from_rgb(t[0], t[1], t[2]);
                    assert!(contrast(look.text, there) > 6.0, "{there:?} {}", contrast(look.text, there));
                    assert!(contrast(look.muted, there) > 4.0, "{there:?} {}", contrast(look.muted, there));
                }
            }
        }
    }

    /// And on every pane of True glass on such a picture; the shader does the same with what is behind.
    #[test]
    fn words_can_be_read_through_true_glass() {
        for dark in [true, false] {
            for backdrop in backdrops(dark, true) {
                let look = if dark { Look::DARK } else { Look::LIGHT }.glassed(backdrop.tone, true);
                let panes = [("smoke", Glass::smoke(look)), ("field", Glass::field(look, false)), ("typing", Glass::field(look, true)), ("menu", Glass::menu(look)), ("clear", Glass::clear(look)), ("card", Glass::card(look)), ("tab", Glass::drop(look, 0.0))];
                for (t, (name, pane)) in colors(&backdrop).into_iter().flat_map(|t| panes.map(|p| (t, p))) {
                    let c = t.map(|v| (pane.range.0 + (grey(t) + (v - grey(t)) * pane.saturation).max(0.0) * (pane.range.1 - pane.range.0)).clamp(0.0, 1.0));
                    let there = Color::from_rgb(c[0], c[1], c[2]);
                    // Titles of other tabs are not on the drop.
                    let (text, muted) = (contrast(look.text, there), contrast(look.muted, there));
                    assert!(text > 5.0 && (name == "tab" || muted > 3.8), "{name}, dark {dark}: {there:?} text {text} muted {muted}");
                }
            }
        }
    }

    #[test]
    fn pictures_cover_their_place() {
        let place = Rectangle { x: 10.0, y: 20.0, width: 400.0, height: 100.0 };
        assert_eq!(cover(place, 2.0), Rectangle { x: 10.0, y: -30.0, width: 400.0, height: 200.0 });
        assert_eq!(cover(place, 8.0), Rectangle { x: -190.0, y: 20.0, width: 800.0, height: 100.0 });
    }

    #[test]
    fn the_shader_is_valid() {
        let module = wgpu::naga::front::wgsl::parse_str(include_str!("glass.wgsl")).unwrap();
        wgpu::naga::valid::Validator::new(Default::default(), Default::default()).validate(&module).unwrap();
    }

    #[test]
    #[ignore = "a measurement"]
    fn how_long_a_backdrop_takes() {
        let since = std::time::Instant::now();
        (0..100).for_each(|n| drop(crate::scene::backdrop(n, true, false)));
        println!("{:?} each", since.elapsed() / 100);
    }

    #[test]
    fn halves() {
        assert_eq!([0.0, 1.0, 0.5, 0.25].map(half), [0, 0x3c00, 0x3800, 0x3400]);
        assert_eq!(half(1.0 / 3.0), 0x3555);
    }
}
