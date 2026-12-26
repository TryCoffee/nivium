//! Text fields of the browser's own, with a menu on a right click. What is chosen there is given to the field as the
//! keys for it, so both ways do the same.

use crate::motion::as_content;
use crate::style::Look;
use crate::Message;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::operation::{Focusable, TextInput};
use iced::advanced::widget::{Id, Meta, Operation, Tree};
use iced::advanced::{Shell, Widget, overlay};
use iced::clipboard::Content;
use iced::keyboard::{self, Key, Location, Modifiers, key};
use iced::widget::{button, column, container, popover, row, space, stack, text};
use iced::Widget as _;
use iced::{Element, Event, Fill, Length, Padding, Rectangle, Renderer, Size, Theme, Vector, mouse, window};
use std::sync::Mutex;

/// An open menu.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub field: &'static str,
    /// Where the pointer was, from the field's left edge.
    x: f32,
    selected: bool,
    empty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// What a field is to do as soon as it is reached.
static ASKED: Mutex<Option<(window::Id, &'static str, Act)>> = Mutex::new(None);

pub fn ask(window: window::Id, menu: &Menu, act: Act) {
    *ASKED.lock().unwrap() = Some((window, menu.field, act));
}

/// `name`: the field's id, too. `value`: what is in it. `whole`: for the text as it is shown, what is to be copied instead when all of it is.
pub fn field<'a>(window: window::Id, name: &'static str, value: &str, input: iced::widget::TextInput<'a, Message>, look: Look, menu: Option<&Menu>, whole: Option<(&'a str, &'a str)>) -> Element<'a, Message> {
    let menu = menu.filter(|m| m.field == name);
    let field = Field { content: input.id(name).boxed(), window, name, empty: value.is_empty(), whole, open: menu.is_some() };
    // The same shape with and without a menu: the field keeps its state.
    stack![field, menu.map(|m| menu_of(m, look))].boxed()
}

fn menu_of<'a>(menu: &Menu, look: Look) -> Element<'a, Message> {
    let item = |label: &'static str, keys: &'static str, message: Message, on: bool| {
        let colour = if on { look.text } else { look.muted.scale_alpha(0.6) };
        button(row![text(label).size(13).color(colour).width(Fill), text(keys).size(11).color(look.muted)].spacing(16).align_y(iced::Center))
            .padding(Padding { top: 6.0, right: 10.0, bottom: 6.0, left: 10.0 })
            .width(Fill)
            .style(look.row(false))
            .on_press_maybe(on.then_some(message))
    };
    let mac = cfg!(target_os = "macos");
    let list = column![
        item("Cut", if mac { "⌘X" } else { "Ctrl+X" }, Message::FieldAct(Act::Cut), menu.selected),
        item("Copy", if mac { "⌘C" } else { "Ctrl+C" }, Message::FieldAct(Act::Copy), menu.selected),
        item("Paste", if mac { "⌘V" } else { "Ctrl+V" }, Message::FieldAct(Act::Paste), true),
        (menu.field == crate::ADDRESS).then(|| item("Paste and go", "", Message::PasteAndGo, true)),
        item("Select all", if mac { "⌘A" } else { "Ctrl+A" }, Message::FieldAct(Act::SelectAll), !menu.empty),
    ]
    .spacing(1);
    let list = crate::motion::drop_in(look, container(list).padding(4).width(200).style(look.popup()).boxed(), look.popup_radius());
    // Under the pointer: a box as wide as the menu, so that the menu begins there.
    let place = popover(space().width(200).height(Fill), Some(list)).position(popover::Position::Bottom).gap(2).on_close(Message::CloseFieldMenu);
    container(place).height(Fill).padding(Padding { left: menu.x, ..Padding::ZERO }).boxed()
}

struct Field<'a> {
    content: Element<'a, Message>,
    window: window::Id,
    name: &'static str,
    empty: bool,
    whole: Option<(&'a str, &'a str)>,
    /// Its menu is.
    open: bool,
}

/// Whether a field has the keyboard.
#[derive(Default)]
struct Glance {
    focused: bool,
}

impl Operation for Glance {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        self.focused = state.is_focused();
    }
}

/// Gives a field the keyboard and selects all of it, as other browsers do; every other field loses it.
pub struct Take(pub &'static str);

impl<T> Operation<T> for Take {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn text_input(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn TextInput) {
        if id == Some(&Id::from(self.0)) {
            state.select_all();
        }
    }

    fn focusable(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        if id == Some(&Id::from(self.0)) { state.focus() } else { state.unfocus() }
    }
}

impl Field<'_> {
    /// Gives the field a key with Ctrl (on a Mac, Cmd).
    fn press(&mut self, letter: &'static str, code: key::Code, tree: &mut Tree, layout: Layout, renderer: &Renderer, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        let key = Key::Character(letter.into());
        let event = Event::Keyboard(keyboard::Event::KeyPressed { key: key.clone(), modified_key: key, physical_key: key::Physical::Code(code), location: Location::Standard, modifiers: Modifiers::COMMAND, text: None, repeat: false });
        self.pass(tree, &event, layout, mouse::Cursor::Unavailable, renderer, shell, viewport);
    }

    fn pass(&mut self, tree: &mut Tree, event: &Event, layout: Layout, cursor: mouse::Cursor, renderer: &Renderer, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        self.content.update(&mut tree.children[0], event, layout, cursor, renderer, shell, viewport);
        if let Some((shown, whole)) = self.whole
            && let Some(Content::Text(copied)) = &mut shell.clipboard_mut().write
            && copied == shown
        {
            *copied = whole.to_owned();
        }
    }
}

impl Meta for Field<'_> {}

impl Widget<Message, Theme, Renderer> for Field<'_> {
    as_content!();

    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout, cursor: mouse::Cursor, renderer: &Renderer, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        let asked = ASKED.lock().unwrap().take_if(|(window, name, _)| (*window, *name) == (self.window, self.name));
        if let Some((.., act)) = asked {
            let (letter, code) = match act {
                Act::Cut => ("x", key::Code::KeyX),
                Act::Copy => ("c", key::Code::KeyC),
                Act::Paste => ("v", key::Code::KeyV),
                Act::SelectAll => ("a", key::Code::KeyA),
            };
            self.press(letter, code, tree, layout, renderer, shell, viewport);
        }
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event
            && let Some(at) = cursor.position_in(layout.bounds())
        {
            let mut glance = Glance::default();
            self.content.operate(&mut tree.children[0], layout, viewport, renderer, &mut glance);
            // What it would copy is what is selected.
            let mut bus = iced::advanced::shell::Bus::new();
            let mut trial = shell.local(&mut bus);
            self.press("c", key::Code::KeyC, tree, layout, renderer, &mut trial, viewport);
            let selected = glance.focused && trial.clipboard_mut().write.is_some();
            shell.publish(Message::FieldMenu(Menu { field: self.name, x: at.x, selected: selected || !glance.focused && !self.empty, empty: self.empty }, !glance.focused));
            shell.capture_event();
            return;
        }
        if self.open && matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) && cursor.is_over(layout.bounds()) {
            shell.publish(Message::CloseFieldMenu);
        }
        self.pass(tree, event, layout, cursor, renderer, shell, viewport);
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout, cursor: mouse::Cursor, viewport: &Rectangle) {
        self.content.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }
}
