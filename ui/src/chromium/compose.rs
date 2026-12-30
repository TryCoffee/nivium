//! What the UI asks of our compositor, which shows every engine's pages.

use super::compositor::ToCompositor;
use super::Chromium;
use crate::engine::{Command, Input, MouseButton, ViewId};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

/// The size the last page was told, width << 32 | height.
pub static LAST_SIZE: AtomicU64 = AtomicU64::new(0);

/// The numbers of Linux. The last two as mice send them (BTN_SIDE, BTN_EXTRA): BTN_BACK and BTN_FORWARD would say it better,
/// but GTK and Qt take those for buttons without a meaning.
const BUTTONS: [(MouseButton, u32); 5] = [
    (MouseButton::Left, 0x110),
    (MouseButton::Right, 0x111),
    (MouseButton::Middle, 0x112),
    (MouseButton::Back, 0x113),
    (MouseButton::Forward, 0x114),
];

impl Chromium {
    /// A window of the UI's exists: pages can be shown in it.
    #[cfg(target_os = "linux")]
    pub fn attach(&self, id: iced::window::Id, window: &dyn iced::window::Window) {
        use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
        let handles = (window.display_handle().map(|h| h.as_raw()), window.window_handle().map(|h| h.as_raw()));
        if let (Ok(RawDisplayHandle::Wayland(d)), Ok(RawWindowHandle::Wayland(w))) = handles {
            self.compositor.send(ToCompositor::Attach(id, d.display.as_ptr() as usize, w.surface.as_ptr() as usize));
        }
    }

    #[cfg(target_os = "macos")]
    pub fn attach(&self, id: iced::window::Id, window: &dyn iced::window::Window) {
        use raw_window_handle::RawWindowHandle;
        if let Ok(RawWindowHandle::AppKit(w)) = window.window_handle().map(|h| h.as_raw()) {
            self.compositor.send(ToCompositor::Attach(id, 0, w.ns_view.as_ptr() as usize));
        }
    }

    #[cfg(windows)]
    pub fn attach(&self, id: iced::window::Id, window: &dyn iced::window::Window) {
        use raw_window_handle::RawWindowHandle;
        if let Ok(RawWindowHandle::Win32(w)) = window.window_handle().map(|h| h.as_raw()) {
            crate::windows::fill(w.hwnd.get());
            self.compositor.send(ToCompositor::Attach(id, 0, w.hwnd.get() as usize));
        }
    }

    /// The UI wants the keyboard: the page's window has it otherwise.
    #[cfg(not(target_os = "linux"))]
    pub fn keys_to_ui(&self, id: iced::window::Id) {
        self.compositor.send(ToCompositor::KeysToUi(id));
    }

    /// A shortcut pressed on the page has been carried out, and the page is still the one in use.
    #[cfg(windows)]
    pub fn keys_to_page(&self, id: iced::window::Id) {
        self.compositor.send(ToCompositor::KeysToPage(id));
    }

    /// The layer a helper process draws this page on, or its window there.
    #[cfg(not(target_os = "linux"))]
    pub fn layer(&self, view: ViewId, context: u32) {
        self.compositor.send(ToCompositor::Layer(view, context));
    }

    /// A page of a helper's was pressed, in its own window.
    #[cfg(windows)]
    pub fn pressed(&self, view: ViewId) {
        self.compositor.send(ToCompositor::Pressed(view));
    }

    /// Whether the helper with this page has stopped answering, and whether something of ours is in the page's place for that.
    #[cfg(windows)]
    pub fn stuck(&self, view: ViewId, stuck: bool, away: bool) {
        self.compositor.send(ToCompositor::Stuck(view, stuck, away));
    }

    /// Where the page area begins in the window, in pixels.
    pub fn place(&self, id: iced::window::Id, x: i32, y: i32) {
        self.compositor.send(ToCompositor::Place(id, x, y));
    }

    /// The scale of the monitor the window is on.
    #[cfg(target_os = "linux")]
    pub fn scale(&self, id: iced::window::Id, scale: f32) {
        self.compositor.send(ToCompositor::Scale(id, scale as f64));
    }

    /// This window has something to ask: to the front with it, if the desktop allows.
    pub fn activate(&self, id: iced::window::Id) {
        self.compositor.send(ToCompositor::Activate(id));
    }

    /// The desktop gave this window the keyboard: its page gets it.
    pub fn focused(&self, id: iced::window::Id) {
        self.compositor.send(ToCompositor::Focus(id));
    }

    /// Whether the window shows something of its own over the page area. Takes effect together with
    /// its next frame.
    pub fn beneath(&self, id: iced::window::Id, beneath: bool) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.compositor.send(ToCompositor::Beneath(id, beneath, tx));
        let _ = rx.recv_timeout(Duration::from_millis(100));
    }

    /// Whether the window shows a page, or one of the browser's own. Takes effect together with its next frame.
    #[cfg(target_os = "linux")]
    pub fn page(&self, id: iced::window::Id, page: bool) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.compositor.send(ToCompositor::Page(id, page, tx));
        let _ = rx.recv_timeout(Duration::from_millis(100));
    }

    /// Must come before a window of the UI's closes; returns once nothing uses it any more.
    pub fn detach(&self, id: iced::window::Id) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.compositor.send(ToCompositor::Detach(id, tx));
        #[cfg(windows)]
        super::compositor::wait(rx, Duration::from_secs(2));
        #[cfg(not(windows))]
        let _ = rx.recv_timeout(Duration::from_secs(2));
    }

    /// The name of our compositor, for engines in helper processes.
    pub fn socket(&self) -> &str {
        &self.compositor.socket
    }

    /// A helper's view is gone.
    pub fn forget(&self, view: ViewId) {
        self.compositor.send(ToCompositor::Forget(view));
    }

    /// See `ToCompositor::Whole` and `ToCompositor::Small`.
    #[cfg(target_os = "linux")]
    pub fn drawn(&self, view: ViewId, whole: bool) {
        self.compositor.send(if whole { ToCompositor::Whole(view) } else { ToCompositor::Small(view) });
    }

    /// The part of a command that our compositor carries out, for the pages of any engine; `true` if
    /// there is nothing left to do.
    pub fn compose(&self, view: ViewId, command: &Command) -> bool {
        let comp = |m| self.compositor.send(m);
        match command {
            Command::Resize { width, height } => {
                LAST_SIZE.store((*width as u64) << 32 | *height as u64, Relaxed);
                comp(ToCompositor::Size(view, *width, *height))
            }
            Command::Visible(Some(window)) => comp(ToCompositor::Shown(*window, view)),
            Command::Visible(None) => {
                comp(ToCompositor::Dismiss(view));
                #[cfg(target_os = "linux")]
                comp(ToCompositor::Hidden(view));
            }
            Command::DismissPopups => comp(ToCompositor::Dismiss(view)),
            Command::Input(input) => {
                comp(match *input {
                    Input::MouseMove { x, y } => ToCompositor::Motion(view, x as f64, y as f64),
                    Input::MouseButton { x, y, button, pressed } => {
                        comp(ToCompositor::Motion(view, x as f64, y as f64));
                        let code = BUTTONS.iter().find(|b| std::mem::discriminant(&b.0) == std::mem::discriminant(&button)).map(|b| b.1).unwrap_or(0x110);
                        ToCompositor::Button(view, code, pressed)
                    }
                    Input::Wheel { x, y, dx, dy } => {
                        comp(ToCompositor::Motion(view, x as f64, y as f64));
                        ToCompositor::Wheel(dx as f64, dy as f64)
                    }
                    Input::MouseLeave => ToCompositor::Leave,
                    Input::Key { code, pressed } => ToCompositor::Key(view, code, pressed),
                });
            }
            _ => return false,
        }
        true
    }
}
