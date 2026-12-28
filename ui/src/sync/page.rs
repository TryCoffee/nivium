//! Settings > Sync.

use super::round::Computer;
use super::{Joined, Trouble};
use crate::settings::Settings;
use crate::style::Look;
use crate::view::{Part, days_ago, setting};
use crate::{Browser, Message, Shared, address, motion, sync};
use iced::widget::{button, column, container, row, space, text, text_input};
use iced::{Alignment, Fill, Padding, Task, Widget};

const GUIDE: &str = "https://github.com/TryCoffee/nivium/blob/master/docs/SYNC.md";

/// What the user types and opens there, in one window.
#[derive(Debug, Default)]
pub struct Form {
    address: String,
    password: String,
    code: String,
    /// This computer's.
    name: String,
    /// The server is being asked.
    busy: bool,
    /// What went wrong, and whether that was with the code.
    wrong: Option<(bool, String)>,
    code_shown: bool,
    copied: bool,
    /// "Delete" was pressed once.
    sure: bool,
    /// The computer whose tabs are shown.
    open: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Act {
    Address(String),
    Password(String),
    Code(String),
    SetUp,
    Join,
    /// The server's answer to one of those, and whether it was `Join`.
    Answered(bool, Result<(), String>),
    Name(String),
    Bookmarks(bool),
    Settings(bool),
    Tabs(bool),
    History(bool),
    ShowCode(bool),
    CopyCode,
    TryAgain,
    Leave,
    /// Deletes everything on the server, once it is pressed for the second time.
    Delete,
    Deleted(Result<(), String>),
    /// Shows a computer's tabs, or no more.
    Open(String),
    Remove(String),
    /// Opens one of its tabs here.
    Visit(String),
}

fn m(act: Act) -> Message {
    Message::Sync(act)
}

/// Does something that takes a while on a thread of its own.
fn ask<T: Send + 'static>(what: impl FnOnce() -> Result<T, String> + Send + 'static, then: impl Fn(Result<T, String>) -> Act + Send + 'static) -> Task<Message> {
    let (done, came) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || drop(done.send(what())));
    Task::perform(came, move |came| m(then(came.unwrap_or_else(|_| Err("It did not work.".into())))))
}

impl Browser {
    pub fn sync_act(&mut self, app: &mut Shared, act: Act) -> Task<Message> {
        let form = &mut self.sync;
        let sure = std::mem::take(&mut form.sure);
        match act {
            Act::Address(t) => form.address = t,
            Act::Password(t) => form.password = t,
            Act::Code(t) => form.code = t,
            Act::SetUp if !form.busy => {
                (form.busy, form.wrong) = (true, None);
                let (address, password) = (form.address.clone(), form.password.clone());
                return ask(move || sync::set_up(&address, &password), |r| Act::Answered(false, r));
            }
            Act::Join if !form.busy => {
                (form.busy, form.wrong) = (true, None);
                let code = form.code.clone();
                return ask(move || sync::join(&code), |r| Act::Answered(true, r));
            }
            Act::SetUp | Act::Join => {}
            // Neither the password nor the code stays anywhere.
            Act::Answered(_, Ok(())) => {
                *form = Form::default();
                self.sync_opened();
            }
            Act::Answered(code, Err(why)) => (form.busy, form.wrong) = (false, Some((code, why))),
            Act::Name(name) => {
                form.name.clone_from(&name);
                sync::change(|j| j.name = name);
            }
            Act::Bookmarks(on) => sync::change(|j| j.bookmarks = on),
            Act::Settings(on) => sync::change(|j| j.settings = on),
            Act::Tabs(on) => sync::change(|j| j.tabs = on),
            Act::History(on) => sync::change(|j| j.history = on),
            Act::ShowCode(on) => (form.code_shown, form.copied) = (on, false),
            Act::CopyCode => {
                form.copied = true;
                return sync::code().map_or_else(Task::none, |code| iced::clipboard::write(code).discard());
            }
            Act::TryAgain => sync::hurry(),
            Act::Leave => {
                sync::leave();
                *form = Form::default();
            }
            Act::Delete if sure => {
                (form.busy, form.wrong) = (true, None);
                return ask(sync::delete_all, Act::Deleted);
            }
            Act::Delete => form.sure = true,
            Act::Deleted(Ok(())) => *form = Form::default(),
            Act::Deleted(Err(why)) => (form.busy, form.wrong) = (false, Some((false, why))),
            Act::Open(device) => form.open = if form.open.as_ref() == Some(&device) { None } else { Some(device) },
            Act::Remove(device) => sync::remove(device),
            Act::Visit(url) => return self.open_like(app, url, false, None),
        }
        Task::none()
    }

    /// The settings open, or go from one page to another: no code stays on screen.
    pub fn sync_opened(&mut self) {
        let form = &mut self.sync;
        form.name = sync::view().on.map(|j| j.name).unwrap_or_default();
        (form.code_shown, form.copied, form.sure) = (false, false, false);
    }

    pub fn sync_groups<'a>(&'a self, app: &'a Shared, look: Look) -> Vec<(Option<&'static str>, Vec<Part<'a>>)> {
        let view = sync::view();
        match view.on {
            Some(joined) => self.sync_on(&app.settings, look, joined, view.trouble, view.done, view.others),
            None => self.sync_off(look),
        }
    }

    fn sync_off<'a>(&'a self, look: Look) -> Vec<(Option<&'static str>, Vec<Part<'a>>)> {
        let form = &self.sync;
        let field = |hint, value: &'a str, act: fn(String) -> Act, done: Act| text_input(hint, value).on_input(move |t| m(act(t))).on_submit(m(done)).size(13).padding(8).width(300).style(look.input());
        let press = |label, act: Act, ready: bool| button(text(label).size(13)).padding(Padding::from([7, 14])).style(if ready { Box::new(look.primary()) as Box<dyn Fn(&_, _) -> _> } else { Box::new(look.row(false)) }).on_press_maybe((ready && !form.busy).then(|| m(act)));
        // Under the fields it is about.
        let note = |code: bool| {
            let note = match &form.wrong {
                Some((c, why)) if *c == code => text(why.clone()).color(look.danger),
                _ if form.busy => text("Asking the server...").color(look.muted),
                _ => text(""),
            };
            note.size(12).width(Fill)
        };
        let first = !form.address.trim().is_empty() && !form.password.trim().is_empty();
        let code = !form.code.trim().is_empty();
        vec![
            (None, vec![setting(
                look,
                "The same on all your computers",
                "Bookmarks, history, settings and open tabs, over a server of your own. They are encrypted before they leave this computer: the server cannot read them.",
                button(text("How to run a server").size(13)).padding(Padding::from([6, 12])).style(look.row(false)).on_press(Message::OpenNew(GUIDE)).boxed(),
            )]),
            (Some("Your first computer"), vec![
                setting(look, "Server", "Its address.", field("sync.example.org", &form.address, Act::Address, Act::SetUp).boxed()),
                setting(look, "Server password", "The server shows it when it first starts.", field("", &form.password, Act::Password, Act::SetUp).secure(true).boxed()),
                Part::Other(row![note(false), press("Set up", Act::SetUp, first)].spacing(16).align_y(Alignment::Center).boxed()),
            ]),
            (Some("Another computer syncs already"), vec![
                setting(look, "Code", "It is there under Settings > Sync, \"Add a computer\".", field("", &form.code, Act::Code, Act::Join).boxed()),
                Part::Other(row![note(true), press("Join", Act::Join, code)].spacing(16).align_y(Alignment::Center).boxed()),
            ]),
        ]
    }

    fn sync_on<'a>(&'a self, settings: &Settings, look: Look, joined: Joined, trouble: Option<Trouble>, done: bool, others: Vec<(String, Computer)>) -> Vec<(Option<&'static str>, Vec<Part<'a>>)> {
        let form = &self.sync;
        let small = |label: &'static str, act: Act| button(text(label).size(13)).padding(Padding::from([6, 12])).style(look.row(false)).on_press(m(act)).boxed();
        let switch = |on: bool, act: fn(bool) -> Act| motion::switch(look, on).on_toggle(move |on| m(act(on))).boxed();
        let server = address::display(&joined.server);
        let status = match trouble {
            Some(Trouble::Gone) => setting(look, "Sync has stopped", Trouble::Gone.to_string(), space().boxed()),
            Some(trouble) => setting(look, "Not up to date", trouble.to_string(), small("Try again", Act::TryAgain)),
            None if done => setting(look, "Up to date", format!("With {server}"), space().boxed()),
            None => setting(look, "Connecting...", format!("To {server}"), space().boxed()),
        };
        let name = text_input("Name", &form.name).on_input(|t| m(Act::Name(t))).size(13).padding(8).width(220).style(look.input()).boxed();
        let tabs = if settings.clear_on_exit { "Not from here: this computer clears its data on exit." } else { "The other computers show what is open here. Never private tabs." };
        let history = if settings.clear_on_exit { "Not with this computer: it clears its data on exit." } else { "The pages you visited in the last two years. Never private tabs. What you clear here is cleared on all computers." };
        let mut computers = vec![];
        for (device, computer) in others {
            let count = computer.windows.iter().map(Vec::len).sum::<usize>();
            let open = form.open.as_ref() == Some(&device);
            let what = match count {
                0 => "no tabs".to_owned(),
                1 => "1 tab".to_owned(),
                n => format!("{n} tabs"),
            };
            let mut line = row![].spacing(4);
            if count > 0 {
                line = line.push(small(if open { "Hide tabs" } else { "Show tabs" }, Act::Open(device.clone())));
            }
            line = line.push(small("Remove", Act::Remove(device)));
            computers.push(setting(look, computer.name, format!("{}, {what}. Last heard of: {}", computer.system, days_ago(computer.seen).to_lowercase()), line.boxed()));
            if open {
                let mut list = column![].spacing(2);
                for tab in computer.windows.into_iter().flatten() {
                    let title = if tab.title.is_empty() { address::display(&tab.url) } else { tab.title };
                    let title = text(title).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End).width(Fill);
                    list = list.push(button(title).padding(Padding::from([6, 8])).width(Fill).style(look.row(false)).on_press(m(Act::Visit(tab.url))).boxed());
                }
                computers.push(Part::Other(list.boxed()));
            }
        }
        computers.push(setting(look, "Add a computer", "It asks for a code under Settings > Sync.", small(if form.code_shown { "Hide the code" } else { "Show the code" }, Act::ShowCode(!form.code_shown))));
        if let Some(code) = sync::code().filter(|_| form.code_shown) {
            let copy = button(text(if form.copied { "Copied" } else { "Copy" }).size(12)).padding(Padding::from([4, 8])).style(look.row(false)).on_press(m(Act::CopyCode));
            let code = row![text(code).size(12).font(iced::Font::MONOSPACE).width(Fill), copy].spacing(8).align_y(Alignment::Center);
            computers.push(Part::Other(
                column![container(code).padding(8).style(look.card()), text("Whoever has this code can read all that you sync. Treat it like a password.").size(12).color(look.muted)].spacing(8).boxed(),
            ));
        }
        let delete = button(text(if form.sure { "Delete for good" } else { "Delete" }).size(13).color(if form.sure { look.danger } else { look.text }));
        let wrong = form.wrong.as_ref().map(|(_, why)| Part::Other(text(why.clone()).size(12).color(look.danger).boxed()));
        vec![
            (None, vec![status, setting(look, "This computer", "How the others call it.", name)]),
            (Some("What is the same everywhere"), vec![
                setting(look, "Bookmarks", "And their folders.", switch(joined.bookmarks, Act::Bookmarks)),
                setting(look, "Settings", "Also site rules and filter lists. Not what suits one screen: compact, glass, the picture, zoom.", switch(joined.settings, Act::Settings)),
                setting(look, "Open tabs", tabs, switch(joined.tabs, Act::Tabs)),
                setting(look, "History", history, switch(joined.history, Act::History)),
            ]),
            (Some("Your other computers"), computers),
            (Some("Stop syncing"), [
                setting(look, "Stop on this computer", "What is here stays here, and what is on the server there.", small("Stop", Act::Leave)),
                setting(look, "Delete everything from the server", "All computers stop. Each keeps what it has.", delete.padding(Padding::from([6, 12])).style(look.row(form.sure)).on_press_maybe((!form.busy).then(|| m(Act::Delete))).boxed()),
            ].into_iter().chain(wrong).collect()),
        ]
    }
}
