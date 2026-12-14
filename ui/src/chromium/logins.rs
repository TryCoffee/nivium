//! Login forms in Chromium's pages, for the password manager (`crate::passwords`). `logins.js` runs in
//! each page; it reports login fields and what login forms send, and fills what the user picks. The
//! saved logins never reach the page before that.

use super::Shared;
use crate::engine::{Event, ViewId};
use crate::passwords;
use cef::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// From a page: what happened ("focus", "blur", "sent"), and about what (JSON).
const SEEN: &str = "logins-seen";
/// To a page: a login to fill, name and password (a missing name: a new password).
const FILL: &str = "logins-fill";

// ---------------------------------------------------------------- in the page's process

thread_local! {
    static PAGES: RefCell<HashMap<String, (V8Context, V8Value)>> = RefCell::default();
}

wrap_v8_handler! {
    struct Report;

    impl V8Handler {
        fn execute(&self, _name: Option<&CefString>, _object: Option<&mut V8Value>, arguments: Option<&[Option<V8Value>]>, _retval: Option<&mut Option<V8Value>>, _exception: Option<&mut CefString>) -> ::std::os::raw::c_int {
            let (Some([Some(kind), Some(data)]), Some(frame)) = (arguments, v8_context_get_current_context().and_then(|c| c.frame())) else { return 1 };
            let Some(mut message) = process_message_create(Some(&SEEN.into())) else { return 1 };
            if let Some(args) = message.argument_list() {
                args.set_string(0, Some(&CefString::from(&frame.url())));
                args.set_string(1, Some(&CefString::from(&kind.string_value())));
                args.set_string(2, Some(&CefString::from(&data.string_value())));
            }
            frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            1
        }
    }
}

/// Runs `logins.js` in a fresh page of the main frame.
pub fn install(frame: &Frame, context: &V8Context) {
    if frame.is_main() != 1 || context.enter() != 1 {
        return;
    }
    let (mut script, mut error) = (None, None);
    context.eval(Some(&include_str!("logins.js").into()), None, 0, Some(&mut script), Some(&mut error));
    let send = v8_value_create_function(Some(&"send".into()), Some(&mut Report::new()));
    let fill = script.filter(|s| s.is_function() == 1).and_then(|s| s.execute_function(None, Some(&[send])));
    context.exit();
    if let Some(fill) = fill.filter(|f| f.is_function() == 1) {
        PAGES.with_borrow_mut(|p| p.insert(string(&frame.identifier()), (context.clone(), fill)));
    }
}

pub fn released(frame: &Frame, context: &mut V8Context) {
    let id = string(&frame.identifier());
    let gone = PAGES.with_borrow_mut(|p| {
        let same = p.get(&id).is_some_and(|(c, _)| c.is_same(Some(context)) == 1);
        if same { p.remove(&id) } else { None }
    });
    drop(gone);
}

/// A message from the browser; `false` if it is not for this module.
pub fn fill(frame: &Frame, message: &ProcessMessage) -> bool {
    if string(&message.name()) != FILL {
        return false;
    }
    let page = PAGES.with_borrow(|p| p.get(&string(&frame.identifier())).cloned());
    if let (Some((context, fill)), Some(args)) = (page, message.argument_list())
        && context.enter() == 1
    {
        let name = if args.get_type(0) == ValueType::NULL { v8_value_create_null() } else { v8_value_create_string(Some(&CefString::from(&args.string(0)))) };
        fill.execute_function(None, Some(&[name, v8_value_create_string(Some(&CefString::from(&args.string(1))))]));
        context.exit();
    }
    true
}

// ---------------------------------------------------------------- in the browser process

/// A message from a page; `false` if it is not for this module.
pub fn answer(shared: &Shared, view: ViewId, browser: &Browser, frame: &Frame, message: &ProcessMessage) -> bool {
    if string(&message.name()) != SEEN {
        return false;
    }
    let Some(args) = message.argument_list() else { return true };
    let [url, kind, data] = [0, 1, 2].map(|i| string(&args.string(i)));
    // Only what the tab shows, and only from its main frame (`install`).
    let shown = browser.main_frame().map(|f| string(&f.url())).unwrap_or_default();
    let Some(origin) = passwords::origin(&url).filter(|o| passwords::origin(&shown).as_ref() == Some(o)) else { return true };
    let data: serde_json::Value = serde_json::from_str(&data).unwrap_or_default();
    match kind.as_str() {
        "focus" => {
            let Some(at) = data["at"].as_array().and_then(|a| a.iter().map(|v| v.as_i64().map(|v| v as i32)).collect::<Option<Vec<_>>>()) else { return true };
            let names = passwords::for_origin(&origin).into_iter().map(|l| l.username).collect();
            let fresh = data["fresh"].as_bool().unwrap_or(false);
            if let Some(v) = shared.views.lock().unwrap().get_mut(&view) {
                v.login_frame = Some(frame.clone());
            }
            shared.send(view, Event::LoginField { origin, at: [at[0], at[1], at[2], at[3]], names, fresh });
        }
        "blur" => shared.send(view, Event::LoginFieldGone),
        "sent" => {
            let (username, password) = (data["username"].as_str().unwrap_or_default().to_owned(), data["password"].as_str().unwrap_or_default().to_owned());
            if let Some(update) = passwords::news(&origin, &username, &password) {
                shared.send(view, Event::LoginSent { origin, username, password, update });
            }
        }
        _ => {}
    }
    true
}

/// Fills the login with this name, or (no name) a new password, where the field had the keyboard.
pub fn send_fill(frame: Frame, username: Option<String>, password: String) {
    let Some(mut message) = process_message_create(Some(&FILL.into())) else { return };
    if let Some(args) = message.argument_list() {
        match &username {
            Some(name) => args.set_string(0, Some(&name.as_str().into())),
            None => args.set_null(0),
        };
        args.set_string(1, Some(&password.as_str().into()));
    }
    super::on_ui(move || frame.send_process_message(ProcessId::RENDERER, Some(&mut message)));
}

fn string(s: &CefStringUserfree) -> String {
    CefString::from(s).to_string()
}
