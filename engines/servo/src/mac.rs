//! macOS, where no other program's window can be part of the browser's: a view's window is there but never seen. The
//! browser shows the layer the page is drawn on (`FromHelper::Layer`), and sends the input (`ToHelper::Input`).

use crate::protocol::{FromHelper, Input};
use crate::view::View;
use crate::{keys, tell};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{class, msg_send};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use servo::{Cursor, DevicePoint, InputEvent, MouseButton, MouseButtonAction, MouseLeftViewportEvent, MouseMoveEvent, WheelDelta, WheelEvent, WheelMode};
use std::time::Instant;
use winit::dpi::{LogicalPosition, PhysicalSize};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// The page's layer, in a context the browser can show.
pub struct Lent {
    context: Retained<AnyObject>,
    layer: Retained<AnyObject>,
}

fn view_of(window: &Window) -> Option<&AnyObject> {
    match window.window_handle().ok()?.as_raw() {
        // SAFETY: the window's own view, on the main thread, as long as the window is borrowed.
        RawWindowHandle::AppKit(handle) => Some(unsafe { handle.ns_view.cast::<AnyObject>().as_ref() }),
        _ => None,
    }
}

/// Nobody sees this window, nor can click it; yet it is on the screen, or the system would not draw for it.
pub fn hide(window: &Window) {
    let Some(view) = view_of(window) else { return };
    // SAFETY: a window's own messages, on the main thread.
    unsafe {
        let native: Option<Retained<AnyObject>> = msg_send![view, window];
        let Some(native) = native else { return };
        let _: () = msg_send![&*native, setAlphaValue: 0.0f64];
        let _: () = msg_send![&*native, setIgnoresMouseEvents: true];
        // On every desktop, left alone by the overview, not among the windows one goes through.
        let _: () = msg_send![&*native, setCollectionBehavior: 1usize | 1 << 4 | 1 << 6];
        let _: () = msg_send![&*native, orderFrontRegardless];
    }
}

/// Once the page can draw: takes its layer out of the window.
pub fn lend(id: u64, window: &Window) -> Option<Lent> {
    let context = AnyClass::get(c"CAContext")?;
    let view = view_of(window)?;
    // SAFETY: messages to layers, on the main thread. The context is private, but what Safari's and Chromium's
    // processes show their pages with.
    unsafe {
        let layer: Option<Retained<AnyObject>> = msg_send![view, layer];
        let layer = layer?;
        let none: Retained<AnyObject> = msg_send![class!(NSDictionary), dictionary];
        let context: Option<Retained<AnyObject>> = msg_send![context, remoteContextWithOptions: &*none];
        let context = context?;
        let _: () = msg_send![view, setLayer: None::<&AnyObject>];
        let _: () = msg_send![&*context, setLayer: &*layer];
        let number: u32 = msg_send![&*context, contextId];
        tell(FromHelper::Layer(id, number));
        Some(Lent { context, layer })
    }
}

impl Lent {
    /// The page's size in points.
    pub fn resize(&self, width: f64, height: f64) {
        // SAFETY: as above.
        unsafe {
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction), setDisableActions: true];
            let _: () = msg_send![&*self.layer, setAnchorPoint: NSPoint::new(0.0, 0.0)];
            let _: () = msg_send![&*self.layer, setPosition: NSPoint::new(0.0, 0.0)];
            let _: () = msg_send![&*self.layer, setBounds: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))];
            let _: () = msg_send![class!(CATransaction), commit];
        }
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        // SAFETY: as above.
        let _: () = unsafe { msg_send![&*self.context, invalidate] };
    }
}

impl View {
    /// The browser has given the page its place.
    pub fn place(&self, size: PhysicalSize<u32>, scale: f64, at: [f64; 2]) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.scale.set(scale);
        self.window.set_outer_position(LogicalPosition::new(at[0], at[1]));
        let _ = self.window.request_inner_size(size);
        self.page().set_hidpi_scale_factor(euclid::Scale::new(scale as f32));
        self.page().resize(size);
        if let Some(lent) = &self.lent {
            lent.resize(size.width as f64 / scale, size.height as f64 / scale);
        }
        self.window.request_redraw();
    }

    /// Points from the page's corner.
    fn point(&self, x: f64, y: f64) -> DevicePoint {
        let scale = self.scale.get();
        self.point_at((x * scale) as f32, (y * scale) as f32)
    }

    pub fn take(&self, input: Input) {
        match input {
            Input::Motion { x, y, .. } => self.input(InputEvent::MouseMove(MouseMoveEvent::new(self.point(x, y).into()))),
            Input::Leave => self.input(InputEvent::MouseLeftViewport(MouseLeftViewportEvent::default())),
            Input::Button { x, y, button, pressed, keys: held, .. } => {
                self.point(x, y);
                // Ctrl and a click are a right click here.
                let button = match button {
                    0 if held & 2 != 0 => MouseButton::Secondary,
                    0 => MouseButton::Primary,
                    1 => MouseButton::Auxiliary,
                    2 => MouseButton::Secondary,
                    3 => MouseButton::Back,
                    _ => MouseButton::Forward,
                };
                if pressed {
                    self.pressed.set(Some(Instant::now()));
                    self.behind.set(button == MouseButton::Auxiliary || held & 8 != 0);
                }
                self.button(if pressed { MouseButtonAction::Down } else { MouseButtonAction::Up }, button);
            }
            Input::Wheel { x, y, dx, dy, keys: held } => {
                let scale = self.scale.get();
                let delta = WheelDelta { x: dx * scale, y: dy * scale, z: 0.0, mode: WheelMode::DeltaPixel };
                self.input(InputEvent::Wheel(WheelEvent::new(delta, self.point(x, y).into(), keys::held(held))));
            }
            Input::Key { code, pressed, repeat, text, plain, keys: held } => {
                if let Some(event) = keys::typed(code, pressed, repeat, &text, &plain, held) {
                    self.input(InputEvent::Keyboard(event));
                }
            }
            Input::Focus(on) => self.page().set_focused(on),
        }
    }

    pub fn tell_cursor(&self, cursor: Cursor) {
        tell(FromHelper::Cursor(self.id, crate::view::css_name(cursor)));
    }
}
