//! Hides what blocked ads leave behind. Each page gets `hide.js` before its own scripts; it reports
//! the class names and ids it sees to the browser process, which answers with the CSS for them
//! (`blocker::hide`). Sending the rules on demand keeps pages light: there are over ten thousand.

use crate::blocker;
use cef::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// From a page: its address, class names (by spaces), ids (by lines).
const SEEN: &str = "hide-seen";
/// To a page: CSS, whether to report (more) class names and ids, and the rules that are no CSS.
const CSS: &str = "hide-css";

// ---------------------------------------------------------------- in the page's process

thread_local! {
    /// The function that takes the CSS, for each frame with a page (by CEF's frame identifier).
    static PAGES: RefCell<HashMap<String, (V8Context, V8Value)>> = RefCell::default();
}

wrap_render_process_handler! {
    pub struct Renderer;

    impl RenderProcessHandler {
        fn on_context_created(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, context: Option<&mut V8Context>) {
            let (Some(frame), Some(context)) = (frame, context) else { return };
            #[cfg(windows)]
            if frame.is_main() == 1 && super::own(c"cef_set_page_script_source").is_none() && context.enter() == 1 {
                let (mut result, mut error) = (None, None);
                context.eval(Some(&include_str!("background.js").into()), None, 0, Some(&mut result), Some(&mut error));
                context.exit();
            }
            let url = string(&frame.url());
            // Frames without an address of their own, too: many editors are in one.
            if !url.starts_with("chrome") && !url.starts_with("devtools") {
                super::typed::install(frame, context);
            }
            if !url.starts_with("http") {
                return;
            }
            super::logins::install(frame, context);
            super::protected::install(frame, context);
            if let Some(take_css) = install(context) {
                PAGES.with_borrow_mut(|p| p.insert(string(&frame.identifier()), (context.clone(), take_css)));
                // The rules for the site itself, before anything is there.
                report(frame, None, None);
            }
        }

        fn on_context_released(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, context: Option<&mut V8Context>) {
            let (Some(frame), Some(context)) = (frame, context) else { return };
            super::logins::released(frame, context);
            super::protected::released(frame, context);
            super::parts::released(context);
            super::typed::released(frame, context);
            let id = string(&frame.identifier());
            // The frame's next page may be there already.
            let gone = PAGES.with_borrow_mut(|p| {
                let same = p.get(&id).is_some_and(|(c, _)| c.is_same(Some(context)) == 1);
                if same { p.remove(&id) } else { None }
            });
            drop(gone);
        }

        fn on_process_message_received(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _source: ProcessId, message: Option<&mut ProcessMessage>) -> ::std::os::raw::c_int {
            let (Some(frame), Some(message)) = (frame, message) else { return 0 };
            if super::logins::fill(frame, message) || super::protected::told(frame, message) || super::parts::told(frame, message) || super::typed::told(frame, message) {
                return 1;
            }
            if string(&message.name()) != CSS {
                return 0;
            }
            let page = PAGES.with_borrow(|p| p.get(&string(&frame.identifier())).cloned());
            if let (Some((context, take_css)), Some(args)) = (page, message.argument_list())
                && context.enter() == 1
            {
                let css = v8_value_create_string(Some(&CefString::from(&args.string(0))));
                let special = v8_value_create_string(Some(&CefString::from(&args.string(2))));
                take_css.execute_function(None, Some(&[css, v8_value_create_bool(args.bool(1)), special]));
                context.exit();
            }
            1
        }
    }
}

wrap_v8_handler! {
    struct Report;

    impl V8Handler {
        fn execute(&self, _name: Option<&CefString>, _object: Option<&mut V8Value>, arguments: Option<&[Option<V8Value>]>, _retval: Option<&mut Option<V8Value>>, _exception: Option<&mut CefString>) -> ::std::os::raw::c_int {
            if let (Some([Some(classes), Some(ids)]), Some(frame)) = (arguments, v8_context_get_current_context().and_then(|c| c.frame())) {
                report(&frame, Some(&CefString::from(&classes.string_value())), Some(&CefString::from(&ids.string_value())));
            }
            1
        }
    }
}

/// Runs `hide.js` in a fresh page; returns what it returns.
fn install(context: &V8Context) -> Option<V8Value> {
    if context.enter() != 1 {
        return None;
    }
    // Without a place for the error, eval does nothing.
    let (mut script, mut error) = (None, None);
    context.eval(Some(&include_str!("hide.js").into()), None, 0, Some(&mut script), Some(&mut error));
    // Not without a name: CEF would never call it, and not say so.
    let send = v8_value_create_function(Some(&"send".into()), Some(&mut Report::new()));
    let take_css = script.filter(|s| s.is_function() == 1).and_then(|s| s.execute_function(None, Some(&[send])));
    context.exit();
    take_css.filter(|f| f.is_function() == 1)
}

fn report(frame: &Frame, classes: Option<&CefString>, ids: Option<&CefString>) {
    let Some(mut message) = process_message_create(Some(&SEEN.into())) else { return };
    if let Some(args) = message.argument_list() {
        args.set_string(0, Some(&CefString::from(&frame.url())));
        args.set_string(1, classes);
        args.set_string(2, ids);
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
}

// ---------------------------------------------------------------- in the browser process

/// A message from a page; `false` if it is not for this module.
pub fn answer(browser: Option<&mut Browser>, frame: Option<&mut Frame>, message: Option<&mut ProcessMessage>) -> bool {
    let (Some(browser), Some(frame), Some(message)) = (browser, frame, message) else { return false };
    if string(&message.name()) != SEEN {
        return false;
    }
    let Some(args) = message.argument_list() else { return true };
    let [url, classes, ids] = [0, 1, 2].map(|i| string(&args.string(i)));
    let page = match browser.main_frame() {
        Some(main) if frame.is_main() != 1 => string(&main.url()),
        _ => url.clone(),
    };
    let frame = frame.clone();
    // On the first start the rules may still be on their way.
    blocker::when_ready(move || {
        let Some(hidden) = blocker::hide(&page, &url, &classes, &ids) else { return };
        let css = hidden.css();
        let blocker::Hidden { special, watch, .. } = hidden;
        let first = classes.is_empty() && ids.is_empty();
        if css.is_empty() && !(first && (watch || !special.is_empty())) {
            return;
        }
        let Some(mut message) = process_message_create(Some(&CSS.into())) else { return };
        if let Some(args) = message.argument_list() {
            args.set_string(0, Some(&css.as_str().into()));
            args.set_bool(1, watch as _);
            if !special.is_empty() {
                args.set_string(2, Some(&format!("[{}]", special.iter().map(|s| serde_json::json!(s).to_string()).collect::<Vec<_>>().join(",")).as_str().into()));
            }
        }
        super::on_ui(move || frame.send_process_message(ProcessId::RENDERER, Some(&mut message)));
    });
    true
}

fn string(s: &CefStringUserfree) -> String {
    CefString::from(s).to_string()
}
