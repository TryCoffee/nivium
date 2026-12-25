//! "True glass". The window has a soft background of its own, the start page's picture out of focus, and panes of
//! smoked glass lie on it. All of it is drawn here: nothing of the desktop shows through, so it looks the same on
//! every desktop. The look follows Rustify's (its `rust-glass`), a music player.

use crate::motion::as_content;
use crate::style::Look;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{Meta, Operation, Tree};
use iced::advanced::{Shell, Widget, overlay};
use iced::wgpu;
use iced::widget::shader::{self, Viewport};
use iced::{Color, Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, Widget as _, mouse};
use iced_wgpu::primitive::Renderer as _;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, RwLock};

// ---------------------------------------------------------------- the background

/// The background's size: it is far out of focus.
const WIDE: usize = 48;
const HIGH: usize = 27;

/// A picture out of focus, in the light or dark that words can be read on.
#[derive(Debug, Clone, PartialEq)]
pub struct Backdrop {
    texels: Vec<[f32; 3]>,
    /// Its colour as a whole.
    pub tone: Color,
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
        let mut texels = vec![[0.0; 3]; WIDE * HIGH];
        for (i, texel) in texels.iter_mut().enumerate() {
            let across = |n: usize, of: usize, size: usize| (n * size / of)..((n + 1) * size / of).max(n * size / of + 1);
            let (columns, rows) = (across(i % WIDE, WIDE, width), across(i / WIDE, HIGH, height));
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
        for _ in 0..3 {
            texels = blurred(&texels, 1, WIDE);
            texels = blurred(&texels, WIDE, HIGH);
        }
        Self::toned(texels, dark)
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
        let mean = |all: &[[f32; 3]]| [0, 1, 2].map(|c| all.iter().map(|t| t[c]).sum::<f32>() / all.len() as f32);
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
        Self { texels, tone: Color::from_rgb(r, g, b) }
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

/// Each with its neighbours along a line of `long`, `step` apart.
fn blurred(texels: &[[f32; 3]], step: usize, long: usize) -> Vec<[f32; 3]> {
    const FAR: isize = 3;
    (0..texels.len())
        .map(|i| {
            let n = (i / step % long) as isize;
            let mut sum = [0.0; 3];
            for d in -FAR..=FAR {
                let there = (n + d).clamp(0, long as isize - 1) - n;
                let t = texels[(i as isize + there * step as isize) as usize];
                (0..3).for_each(|c| sum[c] += t[c]);
            }
            sum.map(|s| s / (2 * FAR + 1) as f32)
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
}

impl Glass {
    /// Side tabs, groups of buttons.
    pub fn smoke(dark: bool) -> Self {
        if dark {
            Self { range: (0.045, 0.50), saturation: 1.2, sunk: 0.12, glow: 0.10, rim: 0.55, shadow: (0.16, 14.0, 4.0) }
        } else {
            Self { range: (0.58, 1.03), saturation: 1.3, sunk: 0.0, glow: 0.30, rim: 0.95, shadow: (0.10, 14.0, 4.0) }
        }
    }

    /// Fields to type in.
    pub fn field(dark: bool, focused: bool) -> Self {
        if dark {
            Self { range: if focused { (0.02, 0.52) } else { (0.03, 0.68) }, saturation: 1.15, sunk: 0.30, glow: 0.05, rim: 0.60, shadow: (0.0, 1.0, 0.0) }
        } else {
            Self { range: (if focused { 0.76 } else { 0.70 }, 1.04), saturation: 1.2, sunk: 0.09, glow: 0.25, rim: 0.95, shadow: (0.05, 8.0, 2.0) }
        }
    }

    /// Menus and boxes, over anything.
    pub fn menu(dark: bool) -> Self {
        if dark {
            Self { range: (0.055, 0.46), saturation: 1.2, sunk: 0.10, glow: 0.08, rim: 0.60, shadow: (0.42, 30.0, 10.0) }
        } else {
            Self { range: (0.72, 1.03), saturation: 1.3, sunk: 0.0, glow: 0.25, rim: 1.0, shadow: (0.20, 30.0, 10.0) }
        }
    }

    /// Beneath the page.
    pub fn page(dark: bool) -> Self {
        Self { glow: 0.0, rim: if dark { 0.45 } else { 0.7 }, sunk: 0.0, shadow: (if dark { 0.30 } else { 0.14 }, 16.0, 4.0), ..Self::smoke(dark) }
    }

    /// With a shadow this strong (0: none, 1: a menu's).
    pub fn raised(self, dark: bool, by: f32) -> Self {
        let (from, to) = (self.shadow, Self::menu(dark).shadow);
        let part = |a: f32, b: f32| a + (b - a) * by;
        Self { shadow: (part(from.0, to.0), part(from.1, to.1), part(from.2, to.2)), ..self }
    }

    /// How far its shadow goes: room for it is part of what is drawn.
    fn reach(&self) -> f32 {
        if self.shadow.0 > 0.0 { (self.shadow.1 * 1.9 + self.shadow.2).ceil() } else { 1.0 }
    }

    /// Draws a pane there.
    pub fn draw(self, renderer: &mut Renderer, bounds: Rectangle, radius: f32, opacity: f32) {
        renderer.draw_primitive(bounds.expand(self.reach()), Primitive { what: What::Pane(self), radius, opacity, slot: AtomicU32::new(0) });
    }
}

#[derive(Debug, Clone, Copy)]
enum What {
    /// The window's background.
    Behind,
    Pane(Glass),
    /// The opening the page shows through.
    Opening,
}

/// Something on a pane, or on the window's background.
pub struct On<'a, Message> {
    content: Element<'a, Message>,
    what: What,
    radius: f32,
    opacity: f32,
    /// How far the pane goes beyond its content.
    beyond: f32,
}

/// `content` on a pane.
pub fn on<'a, Message: 'a>(glass: Glass, radius: f32, content: impl Widget<Message, Theme, Renderer> + 'a) -> On<'a, Message> {
    On { content: content.boxed(), what: What::Pane(glass), radius, opacity: 1.0, beyond: 0.0 }
}

/// The same if the look is glass; else `content` as it is.
pub fn if_glass<'a, Message: 'a>(look: Look, glass: fn(bool) -> Glass, radius: f32, content: impl Widget<Message, Theme, Renderer> + 'a) -> Element<'a, Message> {
    if look.glass { on(glass(look.dark), radius, content).opacity(look.surface.a).boxed() } else { content.boxed() }
}

/// The whole window: `content` on its background.
pub fn window<'a, Message: 'a>(content: impl Widget<Message, Theme, Renderer> + 'a) -> On<'a, Message> {
    On { content: content.boxed(), what: What::Behind, radius: 0.0, opacity: 1.0, beyond: 0.0 }
}

impl<Message> On<'_, Message> {
    pub fn opacity(self, opacity: f32) -> Self {
        Self { opacity, ..self }
    }

    pub fn beyond(self, beyond: f32) -> Self {
        Self { beyond, ..self }
    }
}

impl<Message> Meta for On<'_, Message> {}

impl<Message> Widget<Message, Theme, Renderer> for On<'_, Message> {
    as_content!();

    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout, cursor: mouse::Cursor, renderer: &Renderer, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        self.content.update(&mut tree.children[0], event, layout, cursor, renderer, shell, viewport);
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout, cursor: mouse::Cursor, viewport: &Rectangle) {
        let bounds = layout.bounds().expand(self.beyond);
        match self.what {
            What::Pane(glass) => glass.draw(renderer, bounds, self.radius + self.beyond, self.opacity),
            what => renderer.draw_primitive(bounds, Primitive { what, radius: self.radius, opacity: self.opacity, slot: AtomicU32::new(0) }),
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
        Primitive { what: What::Opening, radius: self.0, opacity: 1.0, slot: AtomicU32::new(0) }
    }
}

// ---------------------------------------------------------------- on the graphics card

#[derive(Debug)]
pub struct Primitive {
    what: What,
    radius: f32,
    opacity: f32,
    /// Its place among the frame's.
    slot: AtomicU32,
}

type Raw = [[f32; 4]; 5];
const RAW: u64 = std::mem::size_of::<Raw>() as u64;

pub struct Pipeline {
    pane: wgpu::RenderPipeline,
    opening: wgpu::RenderPipeline,
    texture: wgpu::Texture,
    group: wgpu::BindGroup,
    /// What the texture holds.
    shown: Option<Arc<Backdrop>>,
    /// This frame's, and where they lie on the card.
    frame: Vec<Raw>,
    buffer: wgpu::Buffer,
}

fn buffer(device: &wgpu::Device, room: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("glass"), size: room * RAW, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

/// A number from 0 to 1 in 16 bits (half precision): fine enough for soft dark colours.
fn half(v: f32) -> u16 {
    let bits = v.clamp(0.0, 1.0).to_bits();
    let exponent = (bits >> 23) as i32 - 127 + 15;
    if exponent <= 0 { 0 } else { ((exponent as u32) << 10 | (bits >> 13 & 0x3ff)) as u16 }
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
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4];
        let pipeline = |entry: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("glass"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    buffers: &[Some(wgpu::VertexBufferLayout { array_stride: RAW, step_mode: wgpu::VertexStepMode::Instance, attributes: &attributes })],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: wgpu::PipelineCompilationOptions { constants: &[("LINEAR", if format.is_srgb() { 1.0 } else { 0.0 })], ..Default::default() },
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let less = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass"),
            size: wgpu::Extent3d { width: WIDE as u32, height: HIGH as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("glass"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass"),
            layout: &bound,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        Self {
            pane: pipeline("fs", wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            opening: pipeline("opening", wgpu::BlendState { color: less, alpha: less }),
            texture,
            group,
            shown: None,
            frame: vec![],
            buffer: buffer(device, 64),
        }
    }

    fn trim(&mut self) {
        self.frame.clear();
    }
}

impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;

    fn prepare(&self, pipeline: &mut Pipeline, device: &wgpu::Device, queue: &wgpu::Queue, bounds: &Rectangle, viewport: &Viewport) {
        let backdrop = BACKDROP.read().unwrap().clone();
        if let Some(backdrop) = backdrop.filter(|b| !pipeline.shown.as_ref().is_some_and(|s| Arc::ptr_eq(s, b))) {
            let texels: Vec<u16> = backdrop.texels.iter().flat_map(|t| [half(t[0]), half(t[1]), half(t[2]), half(1.0)]).collect();
            queue.write_texture(
                pipeline.texture.as_image_copy(),
                bytemuck::cast_slice(&texels),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(WIDE as u32 * 8), rows_per_image: None },
                pipeline.texture.size(),
            );
            pipeline.shown = Some(backdrop);
        }
        let scale = viewport.scale_factor() as f32;
        let window = viewport.physical_size();
        let (glass, around) = match self.what {
            What::Pane(glass) => (glass, glass.reach()),
            _ => (Glass { range: (0.0, 1.0), saturation: 1.0, sunk: 0.0, glow: 0.0, rim: 0.0, shadow: (0.0, 1.0, 0.0) }, 0.0),
        };
        let pane = bounds.shrink(around);
        let raw: Raw = [
            [pane.x * scale, pane.y * scale, pane.width * scale, pane.height * scale],
            [self.radius * scale, scale, self.opacity, if matches!(self.what, What::Behind) { 1.0 } else { 0.0 }],
            [glass.range.0, glass.range.1, glass.saturation, glass.sunk],
            [glass.glow, glass.rim, glass.shadow.0, glass.shadow.1 * scale],
            [window.width as f32, window.height as f32, glass.shadow.2 * scale, 0.0],
        ];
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
        let slot = self.slot.load(Ordering::Relaxed);
        pass.set_pipeline(if matches!(self.what, What::Opening) { &pipeline.opening } else { &pipeline.pane });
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

    #[test]
    fn words_can_be_read_on_any_picture() {
        let flat = |c: [u8; 3]| [c[0], c[1], c[2], 255].repeat(64 * 36);
        let halves: Vec<u8> = (0..64 * 36).flat_map(|i| if i % 64 < 32 { [255, 255, 255, 255] } else { [0, 0, 0, 255] }).collect();
        for dark in [true, false] {
            let mut all: Vec<_> = [[0, 0, 0], [255, 255, 255], [255, 0, 0], [0, 0, 255], [255, 240, 0]].map(|c| Backdrop::new(&flat(c), 64, 36, dark)).into();
            all.push(Backdrop::new(&halves, 64, 36, dark));
            all.push(Backdrop::plain(dark));
            all.extend((0..20).map(|n| crate::scene::backdrop(n, dark)));
            for backdrop in all {
                let look = if dark { Look::DARK } else { Look::LIGHT }.glassed(backdrop.tone);
                let light = grey([backdrop.tone.r, backdrop.tone.g, backdrop.tone.b]);
                assert!(if dark { 0.18..0.32 } else { 0.78..0.92 }.contains(&light), "{light}");
                assert!(contrast(look.text, look.surface) > 7.0 && contrast(look.muted, look.surface) > 4.5);
                for t in &backdrop.texels {
                    let there = Color::from_rgb(t[0], t[1], t[2]);
                    assert!(contrast(look.text, there) > 6.0, "{there:?} {}", contrast(look.text, there));
                    assert!(contrast(look.muted, there) > 4.0, "{there:?} {}", contrast(look.muted, there));
                }
            }
        }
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
        (0..100).for_each(|n| drop(crate::scene::backdrop(n, true)));
        println!("{:?} each", since.elapsed() / 100);
    }

    #[test]
    fn halves() {
        assert_eq!([0.0, 1.0, 0.5, 0.25].map(half), [0, 0x3c00, 0x3800, 0x3400]);
        assert_eq!(half(1.0 / 3.0), 0x3555);
    }
}
