//! The page area. Pages are not drawn here: the desktop shows them itself, at times beneath our
//! window, through a hole in it. Pointer input over the area becomes engine input.

use crate::engine::{Input, MouseButton, ViewId};
use iced::mouse;
use iced::wgpu;
use iced::widget::shader::{self, Action, Viewport};
use iced::Rectangle;

/// The widget's program: where input goes.
pub struct Page<Message> {
    pub view: ViewId,
    pub cursor: mouse::Interaction,
    pub on_input: fn(ViewId, Input) -> Message,
    /// Place in the window, in whole logical pixels.
    pub on_place: fn(ViewId, Rectangle<u32>) -> Message,
    /// Ctrl and the wheel: in (`true`) or out.
    pub on_zoom: fn(bool) -> Message,
}

#[derive(Default)]
pub struct State {
    /// Last place reported, and for which view (a tab that switches engine gets a new view, which
    /// needs its size too).
    reported: Option<(ViewId, Rectangle<u32>)>,
    /// Buttons pressed on the page: until they are let go the pointer is its, wherever it goes.
    held: Vec<mouse::Button>,
    /// The pointer was on the page last, and where.
    inside: bool,
    last: iced::Point,
}

impl<Message: Clone> shader::Program<Message> for Page<Message> {
    type State = State;
    type Primitive = Primitive;

    fn update(
        &self,
        state: &mut State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        use iced::Event::*;
        let within = cursor.position_in(bounds);
        let at = if state.held.is_empty() { within } else { cursor.position().map(|p| p - iced::Vector::new(bounds.x, bounds.y)) };
        state.last = at.unwrap_or(state.last);
        let input = match (event, at) {
            (Window(iced::window::Event::RedrawRequested(_)), _) => {
                // There is no resize event for a widget; check once per frame.
                let [x, y, width, height] = [bounds.x, bounds.y, bounds.width, bounds.height].map(|v| v.round() as u32);
                let place = Rectangle { x, y, width, height };
                if state.reported != Some((self.view, place)) && width > 0 && height > 0 {
                    if state.reported.is_some_and(|(view, _)| view != self.view) {
                        state.held.clear();
                    }
                    state.reported = Some((self.view, place));
                    return Some(Action::publish((self.on_place)(self.view, place)));
                }
                return None;
            }
            (Mouse(mouse::Event::CursorMoved { .. }), Some(p)) => {
                state.inside = true;
                Input::MouseMove { x: p.x, y: p.y }
            }
            // To the toolbar, or out of the window: what the pointer was on is no longer pointed at.
            (Mouse(mouse::Event::CursorMoved { .. }), None) if state.inside => {
                state.inside = false;
                Input::MouseLeave
            }
            (Mouse(mouse::Event::CursorLeft), _) => {
                (state.inside, state.held) = (false, vec![]);
                Input::MouseLeave
            }
            (Mouse(mouse::Event::ButtonPressed(b)), _) => {
                let input = button(*b, within?, true)?;
                state.held.push(*b);
                input
            }
            // It may have left the window by now: both can come at once.
            (Mouse(mouse::Event::ButtonReleased(b)), _) if within.is_some() || state.held.contains(b) => {
                state.held.retain(|h| h != b);
                button(*b, state.last, false)?
            }
            (Mouse(mouse::Event::WheelScrolled { delta }), Some(_)) if crate::direct::CTRL.load(std::sync::atomic::Ordering::Relaxed) => {
                let up = match delta {
                    mouse::ScrollDelta::Lines { y, .. } | mouse::ScrollDelta::Pixels { y, .. } => *y > 0.0,
                };
                return Some(Action::publish((self.on_zoom)(up)).and_capture());
            }
            (Mouse(mouse::Event::WheelScrolled { delta }), Some(p)) => {
                let (dx, dy) = match delta {
                    mouse::ScrollDelta::Lines { x, y } => (x * 40.0, y * 40.0),
                    mouse::ScrollDelta::Pixels { x, y } => (*x, *y),
                };
                Input::Wheel { x: p.x, y: p.y, dx, dy }
            }
            _ => return None,
        };
        if crate::direct::pointer(&input, self.view) {
            return Some(Action::capture());
        }
        Some(Action::publish((self.on_input)(self.view, input)).and_capture())
    }

    fn draw(&self, _state: &State, _cursor: mouse::Cursor, _bounds: Rectangle) -> Primitive {
        Primitive::Nothing
    }

    fn mouse_interaction(&self, _state: &State, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) { self.cursor } else { mouse::Interaction::None }
    }
}

/// A hole in the UI, through which the page beneath the window shows.
pub struct Hole;

impl<Message> shader::Program<Message> for Hole {
    type State = ();
    type Primitive = Primitive;

    fn draw(&self, _state: &(), _cursor: mouse::Cursor, _bounds: Rectangle) -> Primitive {
        Primitive::Hole
    }
}

fn button(b: mouse::Button, p: iced::Point, pressed: bool) -> Option<Input> {
    let button = match b {
        mouse::Button::Left => MouseButton::Left,
        mouse::Button::Middle => MouseButton::Middle,
        mouse::Button::Right => MouseButton::Right,
        mouse::Button::Back => MouseButton::Back,
        mouse::Button::Forward => MouseButton::Forward,
        _ => return None,
    };
    Some(Input::MouseButton { x: p.x, y: p.y, button, pressed })
}

#[derive(Debug)]
pub enum Primitive {
    Nothing,
    Hole,
}

pub struct Pipeline(wgpu::RenderPipeline);

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hole"),
            source: wgpu::ShaderSource::Wgsl(include_str!("hole.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hole"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        Self(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hole"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                // No blending: the hole replaces what is there, transparency included.
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        }))
    }
}

impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;

    fn prepare(&self, _: &mut Pipeline, _: &wgpu::Device, _: &wgpu::Queue, _: &Rectangle, _: &Viewport) {}

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        if let Primitive::Hole = self {
            // The pass's viewport is already our bounds; a full-screen triangle fills them.
            pass.set_pipeline(&pipeline.0);
            pass.draw(0..3, 0..1);
        }
        true
    }
}
