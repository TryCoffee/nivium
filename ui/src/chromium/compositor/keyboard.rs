//! The desktop's keyboard, as pages need it. They get the keys from us and work out themselves what a key
//! means, so our keyboard must have the desktop's layout, and its lock keys: Num Lock is often on
//! before the browser starts, and Caps Lock may be pressed in another window or in a field of the UI.
//! Shift, Ctrl and the like come with the keys.

use super::State;
use smithay::input::keyboard::xkb;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;
use wayland_client::protocol::wl_keyboard;
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};

/// What the desktop said last.
#[derive(Default)]
pub struct Desktops {
    keymap: Vec<u8>,
    /// The lock keys that are on, as the layout's bits, and which of several layouts is in use.
    locks: Option<(u32, u32)>,
}

impl State {
    fn desktop_layout(&mut self, fd: OwnedFd, size: u32) {
        let mut text = vec![0; size as usize];
        if let Err(e) = std::fs::File::from(fd).read_exact_at(&mut text, 0) {
            return eprintln!("the keyboard layout cannot be read: {e}");
        }
        // It ends with a zero.
        while text.last() == Some(&0) {
            text.pop();
        }
        // Some desktops say it again for each keyboard; working one out takes a few milliseconds.
        if text == self.desktops.keymap {
            return;
        }
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        match String::from_utf8(text.clone()).map(|t| keyboard.set_keymap_from_string(self, t)) {
            Ok(Ok(())) => self.desktops.keymap = text,
            _ => eprintln!("the desktop's keyboard layout is not usable"),
        }
        self.keep_locks();
    }

    /// Gives our keyboard the desktop's lock keys. After every key, too: a lock key that goes to a page
    /// switches ours as well, before the desktop's word about it or after.
    pub fn keep_locks(&mut self) {
        let Some((locks, layout)) = self.desktops.locks else { return };
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        keyboard.with_xkb_state(self, |mut context| {
            let (held, latched, now) = {
                let xkb = context.xkb().lock().unwrap();
                // SAFETY: read here, and not kept.
                let state = unsafe { xkb.state() };
                let locked = (state.serialize_mods(xkb::STATE_MODS_LOCKED), state.serialize_layout(xkb::STATE_LAYOUT_LOCKED));
                (state.serialize_mods(xkb::STATE_MODS_DEPRESSED), state.serialize_mods(xkb::STATE_MODS_LATCHED), locked)
            };
            if now != (locks, layout) {
                context.set_modifier_mask(held, latched, locks, layout);
            }
        });
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(s: &mut Self, _: &wl_keyboard::WlKeyboard, e: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_keyboard::Event::Enter { serial, .. } | wl_keyboard::Event::Key { serial, .. } => {
                if let Some(desk) = &mut s.desk {
                    desk.heard(serial);
                }
            }
            wl_keyboard::Event::Keymap { format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1), fd, size } => s.desktop_layout(fd, size),
            wl_keyboard::Event::Modifiers { mods_locked, group, .. } => {
                s.desktops.locks = Some((mods_locked, group));
                s.keep_locks();
            }
            _ => {}
        }
    }
}
