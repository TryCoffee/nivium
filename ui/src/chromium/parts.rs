//! The user hides parts of a page for good (`crate::parts`): `parts.js` does it in the page, and tells what it was.

use super::Shared;
use crate::engine::{Event, Hide, ViewId};
use cef::*;
use std::cell::RefCell;

/// To a page: what the user wants (`Hide::step`), and where.
const DO: &str = "parts-do";
/// From a page: what is hidden by now (JSON), or nothing: it is over.
const DONE: &str = "parts-done";

// ---------------------------------------------------------------- in the page's process

thread_local! {
    /// The function that does it, once the user has asked for it on a page. One tab at most is in use, so the last is enough.
    static PAGE: RefCell<Option<(V8Context, V8Value)>> = const { RefCell::new(None) };
}

wrap_v8_handler! {
    struct Tell;

    impl V8Handler {
        fn execute(&self, _name: Option<&CefString>, _object: Option<&mut V8Value>, arguments: Option<&[Option<V8Value>]>, _retval: Option<&mut Option<V8Value>>, _exception: Option<&mut CefString>) -> ::std::os::raw::c_int {
            let (Some([Some(what)]), Some(frame)) = (arguments, v8_context_get_current_context().and_then(|c| c.frame())) else { return 1 };
            let Some(mut message) = process_message_create(Some(&DONE.into())) else { return 1 };
            if let Some(args) = message.argument_list() {
                args.set_string(0, Some(&CefString::from(&what.string_value())));
            }
            frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            1
        }
    }
}

/// A message from the browser; `false` if it is not for this module.
pub fn told(frame: &Frame, message: &ProcessMessage) -> bool {
    if string(&message.name()) != DO {
        return false;
    }
    let (Some(context), Some(args)) = (frame.v8_context(), message.argument_list()) else { return true };
    if context.enter() != 1 {
        return true;
    }
    let same = PAGE.with_borrow(|p| p.as_ref().filter(|(c, _)| c.is_same(Some(&mut context.clone())) == 1).map(|(_, step)| step.clone()));
    let step = same.or_else(|| {
        // Without a place for the error, eval does nothing.
        let (mut script, mut error) = (None, None);
        context.eval(Some(&include_str!("parts.js").into()), None, 0, Some(&mut script), Some(&mut error));
        let send = v8_value_create_function(Some(&"send".into()), Some(&mut Tell::new()));
        let step = script.filter(|s| s.is_function() == 1)?.execute_function(None, Some(&[send])).filter(|s| s.is_function() == 1)?;
        PAGE.replace(Some((context.clone(), step.clone())));
        Some(step)
    });
    if let Some(step) = step {
        let what = v8_value_create_string(Some(&CefString::from(&args.string(0))));
        step.execute_function(None, Some(&[what, v8_value_create_double(args.double(1)), v8_value_create_double(args.double(2))]));
    }
    context.exit();
    true
}

pub fn released(context: &mut V8Context) {
    let gone = PAGE.with_borrow_mut(|p| p.take_if(|(c, _)| c.is_same(Some(context)) == 1));
    drop(gone);
}

// ---------------------------------------------------------------- in the browser process

/// A message from a page; `false` if it is not for this module.
pub fn answer(shared: &Shared, view: ViewId, frame: &Frame, message: &ProcessMessage) -> bool {
    #[derive(serde::Deserialize)]
    struct Hidden {
        parts: Vec<String>,
        wider: bool,
    }
    if string(&message.name()) != DONE {
        return false;
    }
    let what = message.argument_list().map(|args| string(&args.string(0))).unwrap_or_default();
    // (Whether the user is at it at all, the browser knows.)
    if frame.is_main() == 1 {
        match serde_json::from_str::<Hidden>(&what) {
            Ok(Hidden { parts, wider }) => shared.send(view, Event::Hiding { parts, wider }),
            Err(_) => shared.send(view, Event::HideOver),
        }
    }
    true
}

pub fn hide(browser: &Browser, what: Hide) {
    let (Some(frame), Some(mut message)) = (browser.main_frame(), process_message_create(Some(&DO.into()))) else { return };
    let (step, [x, y]) = what.step();
    if let Some(args) = message.argument_list() {
        args.set_string(0, Some(&step.into()));
        args.set_double(1, x as f64);
        args.set_double(2, y as f64);
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
}

fn string(s: &CefStringUserfree) -> String {
    CefString::from(s).to_string()
}
