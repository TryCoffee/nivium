//! Before a page gives its memory back (`Command::Sleep`): whether something the user has typed would be lost. Chromium only
//! knows that something was typed at some time, for as long as the document is there; a page that never loads another one
//! would stay awake for good after a single search. So each of the page's frames looks for itself (`typed.js`).

use super::Shared;
use crate::engine::ViewId;
use cef::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// To a page: is something typed still there?
const ASK: &str = "typed-ask";
/// From a page: whether it is.
const ANSWER: &str = "typed-answer";

// ---------------------------------------------------------------- in the page's process

thread_local! {
    /// The function that looks, for each frame (by CEF's frame identifier).
    static PAGES: RefCell<HashMap<String, (V8Context, V8Value)>> = RefCell::default();
}

/// Runs `typed.js` in a fresh page.
pub fn install(frame: &Frame, context: &V8Context) {
    if context.enter() != 1 {
        return;
    }
    // Without a place for the error, eval does nothing.
    let (mut script, mut error) = (None, None);
    context.eval(Some(&include_str!("typed.js").into()), None, 0, Some(&mut script), Some(&mut error));
    let look = script.filter(|s| s.is_function() == 1).and_then(|s| s.execute_function(None, Some(&[])));
    context.exit();
    if let Some(look) = look.filter(|f| f.is_function() == 1) {
        PAGES.with_borrow_mut(|p| p.insert(string(&frame.identifier()), (context.clone(), look)));
    }
}

pub fn released(frame: &Frame, context: &mut V8Context) {
    let id = string(&frame.identifier());
    // The frame's next page may be there already.
    let gone = PAGES.with_borrow_mut(|p| {
        let same = p.get(&id).is_some_and(|(c, _)| c.is_same(Some(context)) == 1);
        if same { p.remove(&id) } else { None }
    });
    drop(gone);
}

/// A message from the browser; `false` if it is not for this module.
pub fn told(frame: &Frame, message: &ProcessMessage) -> bool {
    if string(&message.name()) != ASK {
        return false;
    }
    let page = || PAGES.with_borrow(|p| p.get(&string(&frame.identifier())).cloned());
    let mut found = page();
    let late = found.is_none();
    if late && let Some(context) = frame.v8_context() {
        install(frame, &context);
        found = page();
    }
    let mut typed = None;
    if let Some((context, look)) = found
        && context.enter() == 1
    {
        typed = look.execute_function(None, Some(&[v8_value_create_bool(late as _)])).filter(|v| v.is_bool() == 1).map(|v| v.bool_value() == 1);
        context.exit();
    }
    match typed {
        Some(typed) => say(frame, typed),
        // No script runs there: a frame that its page has locked up, as ads often are.
        None => frame.visit_dom(Some(&mut Fields::new(frame.clone()))),
    }
    true
}

wrap_domvisitor! {
    struct Fields {
        frame: Frame,
    }

    impl Domvisitor {
        fn visit(&self, document: Option<&mut Domdocument>) {
            say(&self.frame, document.and_then(|d| d.document()).is_none_or(|all| filled(&all)));
        }
    }
}

/// Whether a field in this part of a page has other text in it than the page gave it.
fn filled(node: &Domnode) -> bool {
    type Kind = DomFormControlType;
    let text = node.is_form_control_element() == 1 && {
        let kind = node.form_control_element_type();
        let written = [Kind::INPUT_TEXT, Kind::INPUT_EMAIL, Kind::INPUT_NUMBER, Kind::INPUT_PASSWORD, Kind::INPUT_TELEPHONE, Kind::INPUT_URL, Kind::TEXT_AREA].contains(&kind);
        let own = if kind == Kind::TEXT_AREA { string(&node.element_inner_text()) } else { string(&node.element_attribute(Some(&"value".into()))) };
        let value = string(&node.value());
        written && !value.trim().is_empty() && value != own
    };
    let mut next = if text { None } else { node.first_child() };
    while let Some(child) = next {
        if filled(&child) {
            return true;
        }
        next = child.next_sibling();
    }
    text
}

fn say(frame: &Frame, typed: bool) {
    let Some(mut message) = process_message_create(Some(&ANSWER.into())) else { return };
    if let Some(args) = message.argument_list() {
        args.set_bool(0, typed as _);
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
}

// ---------------------------------------------------------------- in the browser process

/// Asks each frame of the page. Once all have said no, the page sleeps (`Shared::sleeps`).
pub fn ask(shared: &Shared, view: ViewId, browser: &Browser) {
    let mut list = CefStringList::new();
    browser.frame_identifiers(Some(&mut list));
    let frames: Vec<Frame> = list.into_iter().filter_map(|id| browser.frame_by_identifier(Some(&id.as_str().into()))).collect();
    if let Some(v) = shared.views.lock().unwrap().get_mut(&view) {
        v.unsure = frames.iter().map(|f| string(&f.identifier())).collect();
    }
    for frame in frames {
        if let Some(mut message) = process_message_create(Some(&ASK.into())) {
            frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
        }
    }
}

/// A message from a page; `false` if it is not for this module.
pub fn answer(shared: &Shared, view: ViewId, browser: &Browser, frame: &Frame, message: &ProcessMessage) -> bool {
    if string(&message.name()) != ANSWER {
        return false;
    }
    let typed = message.argument_list().is_none_or(|args| args.bool(0) == 1);
    let last = {
        let mut views = shared.views.lock().unwrap();
        let Some(v) = views.get_mut(&view) else { return true };
        if typed {
            v.unsure.clear();
        }
        v.unsure.remove(&string(&frame.identifier())) && v.unsure.is_empty()
    };
    if last && !shared.downloading(view) {
        shared.sleeps(view, browser, "Nivium.sleep-untyped");
    }
    true
}

fn string(s: &CefStringUserfree) -> String {
    CefString::from(s).to_string()
}
