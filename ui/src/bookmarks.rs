//! Bookmarks on screen: the bar under the toolbar, the box under the star, and their tree in the settings.
//! What they are and how they are kept: `places.rs`.

use crate::icons::Icon;
use crate::places::{self, BAR, Item, Places, Which};
use crate::settings::BookmarksBar;
use crate::style::Look;
use crate::view::{icon, library};
use crate::{Browser, Category, Message, Page, Popup, Shared, direct, motion};
use iced::widget::{button, column, container, image, mouse_area, pick_list, popover, row, scrollable, space, text, text_input};
use iced::{Alignment, Element, Fill, Length, Padding, Point, Task, Widget};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

/// The fields for names, so that they take the keyboard when they come.
const NAME: &str = "bookmark-name";
const FOLDER_NAME: &str = "bookmark-folder";
const RENAME: &str = "bookmark-rename";

/// The bar's height, and its room at the sides.
const HEIGHT: f32 = 32.0;
const SIDE: f32 = 8.0;
const SPACING: f32 = 2.0;
/// A title is cut off beyond this.
const TITLE: f32 = 160.0;
/// What the "»" button takes.
const MORE: f32 = 28.0;
/// Opening more tabs at once asks first.
const MANY: usize = 15;

#[derive(Debug, Clone)]
pub enum Act {
    /// The pointer on the bar (where), or off it.
    Pointer(Option<Point>),
    /// The left button let go on the bar.
    Released,
    /// A click on something on the bar, and on something in one of its lists.
    Click(Which),
    Pick(Which),
    /// A middle click on a bookmark: it opens in a tab behind.
    Behind(String),
    /// A right click on something on the bar, and on something in one of its lists.
    Menu(Which),
    MenuHere(Which),
    /// What does not fit on the bar.
    More,
    /// Back to the folder this one is in, in the bar's list.
    Up,
    NewTab(String),
    /// A folder's bookmarks in tabs; `true`: also if there are many.
    OpenAll(u64, bool),
    Edit(String),
    /// `true`: also a folder with something in it.
    Delete(Which, bool),
    /// Not deleting it after all.
    Cancel,
    Rename(Which),
    Renamed(String),
    RenameDone,
    /// The star, or Ctrl+D.
    Star,
    Name(String),
    Folder(Choice),
    FolderName(String),
    MakeFolder,
    Remove,
    Done,
    /// The settings' tree.
    Expand(u64),
    MoveTo(Which, Choice),
    NewFolder,
    /// Ctrl+Shift+B.
    ToggleBar,
}

fn m(act: Act) -> Message {
    Message::Bookmarks(act)
}

/// A folder in a list to choose from; `None`: a new one.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    id: Option<u64>,
    label: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// The bar first, then every folder after the one it is in, indented; not `without` and what is in it.
fn choices(p: &Places, without: Option<u64>, new: bool) -> Vec<Choice> {
    let bar = Choice { id: Some(BAR), label: "Bookmarks bar".into() };
    let folders = p.folder_tree(without).into_iter().map(|(depth, f)| Choice { id: Some(f.id), label: format!("{}{}", "    ".repeat(depth + 1), f.name) });
    let new = new.then(|| Choice { id: None, label: "New folder...".into() });
    std::iter::once(bar).chain(folders).chain(new).collect()
}

/// What the bar's popup hangs from.
#[derive(Debug, Clone, PartialEq)]
enum Anchor {
    Item(Which),
    More,
}

/// What it shows.
#[derive(Debug, Clone, PartialEq)]
enum Panel {
    /// A folder; the folders above it, up to the one on the bar.
    List(Vec<u64>),
    More,
    Menu(Which),
    OpenAll(u64),
    Delete(Which),
    Rename,
    Edit,
}

/// Where something dragged along the bar would go.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    /// Before what is there now (the bar's items, in order).
    Before(usize),
    Into(u64),
}

/// The bookmark in the box under the star.
struct Edit {
    url: String,
    name: String,
    heading: &'static str,
    /// A new folder being named.
    new_folder: Option<String>,
}

#[derive(Default)]
pub struct State {
    open: Option<(Anchor, Panel)>,
    pointer: Option<Point>,
    /// Where the left button went down on the bar; whether it went down elsewhere and came onto the bar.
    down: Option<Point>,
    foreign: bool,
    drag: Option<(Which, Target)>,
    edit: Option<Edit>,
    /// The settings' tree: open folders; a name being changed; a folder about to be deleted.
    expanded: HashSet<u64>,
    renaming: Option<(Which, String)>,
    asking: Option<Which>,
    /// Titles' widths, measured once each.
    widths: RefCell<HashMap<String, f32>>,
}

/// The name shown for a bookmark: its title, else its address.
fn title(b: &places::Bookmark) -> String {
    if b.title.trim().is_empty() { crate::address::display(&b.url) } else { b.title.clone() }
}

fn name(item: &Item) -> String {
    match item {
        Item::Page(b) => title(b),
        Item::Folder(f) => f.name.clone(),
    }
}

impl Browser {
    pub fn bookmarks_bar_shown(&self, app: &Shared) -> bool {
        !self.fullscreen
            && match app.settings.bookmarks_bar {
                BookmarksBar::Always => true,
                BookmarksBar::NewTabs => self.tab().page == Page::NewTab,
                BookmarksBar::Never => false,
            }
    }

    /// How wide a title is on the bar.
    fn title_width(&self, title: &str) -> f32 {
        use iced::advanced::text::Paragraph as _;
        if let Some(w) = self.bookmarks.widths.borrow().get(title) {
            return *w;
        }
        let text = iced::advanced::Text {
            content: title,
            bounds: iced::Size::INFINITE,
            size: 13.into(),
            line_height: Default::default(),
            font: iced::Font::DEFAULT,
            align_x: Default::default(),
            align_y: iced::alignment::Vertical::Top,
            shaping: Default::default(),
            wrapping: iced::advanced::text::Wrapping::None,
            ellipsis: Default::default(),
            hint_factor: None,
        };
        let w = iced::advanced::graphics::text::Paragraph::with_text(text).min_width().ceil();
        self.bookmarks.widths.borrow_mut().insert(title.to_owned(), w);
        w
    }

    /// What the bar shows, each where it begins and how wide it is; and whether the rest needs "»".
    fn bar_layout(&self) -> (Vec<(Item, f32, f32)>, bool) {
        let items = places::look(|p| p.items(BAR));
        let widths: Vec<f32> = items.iter().map(|i| 34.0 + self.title_width(&name(i)).min(TITLE)).collect();
        let room = self.size.width - 2.0 * SIDE;
        let all: f32 = widths.iter().map(|w| w + SPACING).sum();
        let room = if all > room { room - MORE - SPACING } else { room };
        let (mut x, mut shown) = (SIDE, vec![]);
        for (item, w) in items.into_iter().zip(widths) {
            if x + w > room + SIDE {
                return (shown, true);
            }
            shown.push((item, x, w));
            x += w + SPACING;
        }
        (shown, false)
    }

    /// The bar, where it is shown.
    pub fn bookmarks_bar(&self, app: &Shared, look: Look) -> Option<Element<'_, Message>> {
        if !self.bookmarks_bar_shown(app) {
            return None;
        }
        let s = &self.bookmarks;
        let (shown, more) = self.bar_layout();
        let open = |anchor: &Anchor| self.popup == Some(Popup::BookmarksBar) && s.open.as_ref().is_some_and(|(a, _)| a == anchor);
        let mut line = row![].spacing(SPACING).align_y(Alignment::Center);
        let marker = || container(space().width(2).height(18)).style(look.bar(look.accent)).boxed();
        for (i, (item, _, _)) in shown.iter().enumerate() {
            if s.drag.as_ref().is_some_and(|(_, to)| *to == Target::Before(i)) {
                line = line.push(marker());
            }
            let which = item.which();
            let into = matches!(item, Item::Folder(f) if s.drag.as_ref().is_some_and(|(_, to)| *to == Target::Into(f.id)));
            let entry = self.entry(look, item, Some(TITLE), into);
            let entry = mouse_area(button(entry).padding(Padding::from([4, 6])).style(look.row(into)).on_press(m(Act::Click(which.clone()))));
            let entry = match item {
                Item::Page(b) => entry.on_middle_press(m(Act::Behind(b.url.clone()))),
                Item::Folder(_) => entry,
            }
            .on_right_press(m(Act::Menu(which.clone())));
            let anchor = Anchor::Item(which);
            line = line.push(popover(entry, open(&anchor).then(|| self.in_reach(self.panel(look)))).position(popover::Position::Bottom).gap(4).on_close(Message::ClosePopup).boxed());
        }
        if s.drag.as_ref().is_some_and(|(_, to)| *to == Target::Before(shown.len())) {
            line = line.push(marker());
        }
        if shown.is_empty() && !more {
            line = line.push(text("Bookmarks kept on the bar show here.").size(12).color(look.muted).boxed());
        }
        let line = container(line).width(Fill).height(Fill).align_y(Alignment::Center);
        let mut bar = row![line];
        if more {
            let button = button(text("»").size(15)).padding(Padding::from([2, 8])).style(look.plain()).on_press(m(Act::More));
            bar = bar.push(popover(button, open(&Anchor::More).then(|| self.in_reach(self.panel(look)))).position(popover::Position::Bottom).gap(4).on_close(Message::ClosePopup).boxed());
        }
        let bar = container(bar.align_y(Alignment::Center)).padding(Padding { top: 0.0, right: SIDE, bottom: 0.0, left: SIDE }).width(Fill).height(HEIGHT).style(look.page());
        Some(mouse_area(bar).on_move(|p| m(Act::Pointer(Some(p)))).on_exit(m(Act::Pointer(None))).on_release(m(Act::Released)).boxed())
    }

    /// A bookmark's mark (or a folder's) and its name, cut off at `most`.
    fn entry(&self, look: Look, item: &Item, most: Option<f32>, lit: bool) -> Element<'_, Message> {
        let mark = match item {
            Item::Page(b) => match places::mark(&b.url, 16.0 * self.scale) {
                Some((mark, _)) => image(mark).width(16).height(16).boxed(),
                None => icon(Icon::Globe, look.muted, 16.0),
            },
            Item::Folder(_) => icon(Icon::Folder, if lit { look.accent } else { look.muted }, 16.0),
        };
        let label = text(name(item)).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End);
        let label = match most {
            Some(most) => container(label).width(Length::Shrink.max(most)),
            None => container(label).width(Fill),
        };
        row![mark, label].spacing(6).align_y(Alignment::Center).boxed()
    }

    /// What the bar's popup shows.
    fn panel(&self, look: Look) -> Element<'_, Message> {
        let Some((_, panel)) = &self.bookmarks.open else { return space().boxed() };
        let line = |label: String, act: Act| button(text(label).size(13)).padding(Padding::from([7, 10])).width(Fill).style(look.row(false)).on_press(m(act)).boxed();
        let ask = |question: String, yes: &'static str, act: Act| {
            let answers = row![space().width(Fill), button(text("Cancel").size(13)).padding(Padding::from([6, 12])).style(look.row(false)).on_press(Message::ClosePopup), button(text(yes).size(13)).padding(Padding::from([6, 12])).style(look.primary()).on_press(m(act))].spacing(8);
            column![text(question).size(13), answers].spacing(12).padding(6).boxed()
        };
        let body = match panel {
            Panel::List(path) => {
                let folder = *path.last().unwrap();
                let items = places::look(|p| p.items(folder));
                let mut list = column![].spacing(1);
                if path.len() > 1 {
                    let up = places::look(|p| p.folder(path[path.len() - 2]).map(|f| f.name.clone())).unwrap_or_default();
                    list = list.push(button(row![icon(Icon::Back, look.muted, 14.0), text(up).size(13).color(look.muted)].spacing(8).align_y(Alignment::Center)).padding(Padding::from([6, 10])).width(Fill).style(look.row(false)).on_press(m(Act::Up)).boxed());
                }
                if items.is_empty() {
                    list = list.push(container(text("Empty").size(13).color(look.muted)).padding(Padding::from([6, 10])).boxed());
                }
                for item in &items {
                    list = list.push(self.list_line(look, item));
                }
                container(scrollable(list).spacing(4)).height(iced::Shrink.max(480)).boxed()
            }
            Panel::More => {
                let shown = self.bar_layout().0.len();
                let items = places::look(|p| p.items(BAR));
                let list = items[shown.min(items.len())..].iter().fold(column![].spacing(1), |list, item| list.push(self.list_line(look, item)));
                container(scrollable(list).spacing(4)).height(iced::Shrink.max(480)).boxed()
            }
            Panel::Menu(Which::Page(url)) => column![line("Open in new tab".into(), Act::NewTab(url.clone())), line("Edit".into(), Act::Edit(url.clone())), line("Delete".into(), Act::Delete(Which::Page(url.clone()), true))].spacing(1).boxed(),
            Panel::Menu(folder @ Which::Folder(id)) => column![line("Open all in tabs".into(), Act::OpenAll(*id, false)), line("Rename".into(), Act::Rename(folder.clone())), line("Delete".into(), Act::Delete(folder.clone(), false))].spacing(1).boxed(),
            Panel::OpenAll(id) => ask(format!("Open {} tabs?", self.folder_pages(*id).len()), "Open", Act::OpenAll(*id, true)),
            Panel::Delete(which) => ask(self.delete_question(which), "Delete", Act::Delete(which.clone(), true)),
            Panel::Rename => self.rename_field(look),
            Panel::Edit => return self.edit_box(look),
        };
        let width = if matches!(panel, Panel::List(_) | Panel::More) { 300.0 } else { 260.0 };
        motion::drop_in(look, container(body).padding(4).width(width).style(look.popup()).boxed(), look.popup_radius()).boxed()
    }

    /// Something in one of the bar's lists.
    fn list_line(&self, look: Look, item: &Item) -> Element<'_, Message> {
        let which = item.which();
        let line = button(self.entry(look, item, None, false)).padding(Padding::from([6, 10])).width(Fill).style(look.row(false)).on_press(m(Act::Pick(which.clone())));
        let line = mouse_area(line).on_right_press(m(Act::MenuHere(which)));
        match item {
            Item::Page(b) => line.on_middle_press(m(Act::Behind(b.url.clone()))).boxed(),
            Item::Folder(_) => line.boxed(),
        }
    }

    fn folder_pages(&self, id: u64) -> Vec<String> {
        places::look(|p| p.items(id).into_iter().filter_map(|i| if let Item::Page(b) = i { Some(b.url) } else { None }).collect())
    }

    fn delete_question(&self, which: &Which) -> String {
        let Which::Folder(id) = which else { return String::new() };
        let (name, (pages, folders)) = places::look(|p| (p.folder(*id).map(|f| f.name.clone()).unwrap_or_default(), p.count(*id)));
        match (pages, folders) {
            (0, _) => format!("Delete the folder “{name}” and the folders in it?"),
            (1, _) => format!("Delete the folder “{name}” and the bookmark in it?"),
            (n, _) => format!("Delete the folder “{name}” and the {} bookmarks in it?", crate::view::thousands(n)),
        }
    }

    fn rename_field(&self, look: Look) -> Element<'_, Message> {
        let typed = self.bookmarks.renaming.as_ref().map_or("", |(_, n)| n.as_str());
        let field = text_input("Name", typed).on_input(|t| m(Act::Renamed(t))).on_submit(m(Act::RenameDone)).size(13).padding(7).style(look.input());
        let field = self.with_menu(RENAME, typed, field, look);
        row![field, button(text("Done").size(13)).padding(Padding::from([7, 12])).style(look.primary()).on_press(m(Act::RenameDone))].spacing(8).align_y(Alignment::Center).padding(4).boxed()
    }

    /// The box under the star: the bookmark's name and folder.
    pub fn edit_box(&self, look: Look) -> Element<'_, Message> {
        let Some(edit) = &self.bookmarks.edit else { return space().boxed() };
        let (all, now) = places::look(|p| (choices(p, None, true), p.bookmark(&edit.url).map(|b| b.folder)));
        let chosen = all.iter().find(|c| c.id == now && edit.new_folder.is_none()).cloned();
        let name = text_input("Name", &edit.name).on_input(|t| m(Act::Name(t))).on_submit(m(Act::Done)).size(13).padding(8).style(look.input());
        let name = self.with_menu(NAME, &edit.name, name, look);
        let folder = pick_list(chosen, all, Choice::to_string).on_select(|c| m(Act::Folder(c))).placeholder("New folder").text_size(13).width(Fill);
        let mut body = column![text(edit.heading).size(15), name, folder].spacing(10);
        if let Some(typed) = &edit.new_folder {
            let field = text_input("Name of the new folder", typed).on_input(|t| m(Act::FolderName(t))).on_submit(m(Act::MakeFolder)).size(13).padding(8).style(look.input());
            let field = self.with_menu(FOLDER_NAME, typed, field, look);
            body = body.push(row![field, button(text("Make").size(13)).padding(Padding::from([7, 12])).style(look.row(false)).on_press(m(Act::MakeFolder))].spacing(8).align_y(Alignment::Center).boxed());
        }
        let buttons = row![
            space().width(Fill),
            button(text("Remove").size(13)).padding(Padding::from([6, 12])).style(look.row(false)).on_press(m(Act::Remove)),
            button(text("Done").size(13)).padding(Padding::from([6, 14])).style(look.primary()).on_press(m(Act::Done)),
        ]
        .spacing(8);
        motion::drop_in(look, container(body.push(buttons.boxed())).padding(14).width(320).style(look.popup()).boxed(), look.popup_radius()).boxed()
    }

    /// Settings > Bookmarks: the tree, or what the search found.
    pub fn bookmarks_page(&self, look: Look) -> Element<'_, Message> {
        let query = &self.places_query;
        let mut lines = vec![];
        if query.is_empty() {
            self.tree(look, BAR, 0, &mut lines);
        } else {
            for b in places::bookmarks(query) {
                let folder = places::look(|p| p.folder(b.folder).map(|f| f.name.clone())).unwrap_or_else(|| "Bookmarks bar".into());
                lines.push(self.tree_line(look, &Item::Page(b), 0, Some(folder)));
            }
        }
        if lines.is_empty() {
            lines.push(text(if query.is_empty() { crate::view::keys_here("No bookmarks yet. The star in the address bar, or Ctrl+D, keeps a page here.") } else { "Nothing found.".into() }).size(13).color(look.muted).boxed());
        }
        let list = column(lines).spacing(2);
        let new = button(text("New folder").size(12)).padding(Padding::from([5, 10])).style(look.row(false)).on_press(m(Act::NewFolder));
        library(self, look, Category::Bookmarks.name(), "Search bookmarks", if crate::sync::view().on.is_some_and(|j| j.bookmarks) { "The same on all your computers that sync." } else { "Kept on this computer only." }, query, list, Some(new.boxed()))
    }

    /// A folder's content in the settings, open folders with theirs below them.
    fn tree<'a>(&'a self, look: Look, folder: u64, depth: usize, lines: &mut Vec<Element<'a, Message>>) {
        for item in places::look(|p| p.items(folder)) {
            lines.push(self.tree_line(look, &item, depth, None));
            if let Item::Folder(f) = &item {
                if self.bookmarks.asking.as_ref() == Some(&item.which()) {
                    let answers = row![
                        text(self.delete_question(&item.which())).size(13).width(Fill),
                        button(text("Cancel").size(12)).padding(Padding::from([5, 10])).style(look.row(false)).on_press(m(Act::Cancel)),
                        button(text("Delete").size(12)).padding(Padding::from([5, 10])).style(look.primary()).on_press(m(Act::Delete(item.which(), true))),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);
                    lines.push(container(answers).padding(Padding { top: 4.0, right: 8.0, bottom: 8.0, left: 8.0 + 22.0 * (depth + 1) as f32 }).boxed());
                }
                if self.bookmarks.expanded.contains(&f.id) {
                    self.tree(look, f.id, depth + 1, lines);
                }
            }
        }
    }

    /// One line of the tree: opens (a folder: shows what is in it); its name can be changed, it can be moved
    /// and deleted. `folder`: the name of the one it is in, for search results.
    fn tree_line(&self, look: Look, item: &Item, depth: usize, folder: Option<String>) -> Element<'_, Message> {
        let which = item.which();
        let small = |label: &'static str, act: Act| button(text(label).size(12)).padding(Padding::from([4, 8])).style(look.row(false)).on_press(m(act));
        let main: Element<'_, Message> = match (&self.bookmarks.renaming, item) {
            (Some((renamed, typed)), _) if *renamed == which => self.with_menu(RENAME, typed, text_input("Name", typed).on_input(|t| m(Act::Renamed(t))).on_submit(m(Act::RenameDone)).size(13).padding(6).style(look.input()), look),
            (_, Item::Folder(f)) => {
                let open = self.bookmarks.expanded.contains(&f.id);
                let (pages, _) = places::look(|p| p.count(f.id));
                let content = row![
                    icon(if open { Icon::Down } else { Icon::Forward }, look.muted, 12.0),
                    icon(Icon::Folder, look.muted, 15.0),
                    text(f.name.clone()).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End),
                    text(crate::view::thousands(pages)).size(12).color(look.muted),
                ]
                .spacing(8)
                .align_y(Alignment::Center);
                button(content).padding(Padding::from([6, 8])).width(Fill).style(look.row(false)).on_press(m(Act::Expand(f.id))).boxed()
            }
            (_, Item::Page(b)) => {
                let address = text(crate::address::display(&b.url)).size(12).color(look.muted).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End).width(Length::FillPortion(2));
                let title = text(title(b)).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End).width(Length::FillPortion(3));
                let content = row![title, address].push(folder.map_or_else(|| space().boxed(), |f| text(f).size(12).color(look.muted).boxed())).spacing(12).align_y(Alignment::Center);
                button(content).padding(Padding::from([6, 8])).width(Fill).style(look.row(false)).on_press(Message::Navigate(b.url.clone())).boxed()
            }
        };
        let without = if let Item::Folder(f) = item { Some(f.id) } else { None };
        let to = places::look(|p| choices(p, without, false));
        let moving = which.clone();
        let move_to = pick_list(None::<Choice>, to, Choice::to_string).on_select(move |c| m(Act::MoveTo(moving.clone(), c))).placeholder("Move to").text_size(12).padding(Padding::from([4, 8]));
        row![main, small("Rename", Act::Rename(which.clone())), move_to, small("Delete", Act::Delete(which, false))]
            .spacing(4)
            .align_y(Alignment::Center)
            .padding(Padding { left: 22.0 * depth as f32, ..Padding::ZERO })
            .boxed()
    }

    pub fn bookmark(&mut self, app: &mut Shared, act: Act) -> Task<Message> {
        let bar_open = self.popup == Some(Popup::BookmarksBar);
        match act {
            Act::Pointer(at) => {
                let held = direct::LEFT.load(Ordering::Relaxed);
                let s = &mut self.bookmarks;
                // A press that began elsewhere drags nothing here.
                if s.pointer.is_none() && at.is_some() && held {
                    s.foreign = true;
                }
                s.pointer = at;
                if !held || at.is_none() {
                    // Nothing is dragged off the bar.
                    (s.down, s.drag, s.foreign) = (None, None, s.foreign && held);
                    return Task::none();
                }
                let (Some(at), false) = (at, s.foreign) else { return Task::none() };
                let start = *s.down.get_or_insert(at);
                if s.drag.is_none() && (at.x - start.x).abs() + (at.y - start.y).abs() > 6.0 {
                    let (shown, _) = self.bar_layout();
                    let picked = shown.into_iter().find(|(_, x, w)| (*x..x + w).contains(&start.x)).map(|(i, _, _)| i.which());
                    self.bookmarks.drag = picked.map(|w| (w, Target::Before(0)));
                }
                if let Some((which, _)) = self.bookmarks.drag.clone() {
                    let to = self.drop_at(&which, at.x);
                    self.bookmarks.drag = Some((which, to));
                }
            }
            Act::Released => drop(self.dropped()),
            Act::Click(which) => {
                if self.dropped() {
                    return Task::none();
                }
                match which {
                    Which::Page(url) => return self.open(app, url),
                    Which::Folder(id) => {
                        let anchor = Anchor::Item(Which::Folder(id));
                        if bar_open && self.bookmarks.open.as_ref().is_some_and(|(a, _)| *a == anchor) {
                            self.popup = None;
                        } else {
                            self.bookmarks.open = Some((anchor, Panel::List(vec![id])));
                            self.popup = Some(Popup::BookmarksBar);
                        }
                    }
                }
            }
            Act::Pick(Which::Page(url)) => return self.open(app, url),
            Act::Pick(Which::Folder(id)) => {
                if let Some((_, panel)) = &mut self.bookmarks.open {
                    match panel {
                        Panel::List(path) => path.push(id),
                        _ => *panel = Panel::List(vec![id]),
                    }
                }
            }
            Act::Up => {
                if let Some((_, Panel::List(path))) = &mut self.bookmarks.open {
                    path.pop();
                }
            }
            Act::More => {
                if bar_open && self.bookmarks.open.as_ref().is_some_and(|(a, _)| *a == Anchor::More) {
                    self.popup = None;
                } else {
                    self.bookmarks.open = Some((Anchor::More, Panel::More));
                    self.popup = Some(Popup::BookmarksBar);
                }
            }
            Act::Behind(url) => self.open_behind(app, self.active, url),
            Act::NewTab(url) => {
                self.popup = None;
                self.open_behind(app, self.active, url);
            }
            Act::Menu(which) => {
                self.bookmarks.open = Some((Anchor::Item(which.clone()), Panel::Menu(which)));
                self.popup = Some(Popup::BookmarksBar);
            }
            Act::MenuHere(which) => self.show(Panel::Menu(which)),
            Act::OpenAll(id, sure) => {
                let urls = self.folder_pages(id);
                if !sure && urls.len() > MANY {
                    self.show(Panel::OpenAll(id));
                } else {
                    self.popup = None;
                    for url in urls {
                        self.open_behind(app, self.active, url);
                    }
                }
            }
            Act::Edit(url) => {
                self.bookmarks.edit = self.edit_of(url, "Edit bookmark");
                self.show(Panel::Edit);
                return self.take_keys(NAME);
            }
            Act::Delete(which, sure) => {
                let full = matches!(which, Which::Folder(id) if places::look(|p| p.count(id) != (0, 0)));
                if !sure && full {
                    if bar_open {
                        self.show(Panel::Delete(which));
                    } else {
                        self.bookmarks.asking = Some(which);
                    }
                } else {
                    places::change(|p| p.remove(&which));
                    self.bookmarks.asking = None;
                    if bar_open {
                        self.popup = None;
                    }
                }
            }
            Act::Cancel => self.bookmarks.asking = None,
            Act::Rename(which) => {
                let name = places::look(|p| match &which {
                    Which::Page(url) => p.bookmark(url).map(|b| b.title.clone()),
                    Which::Folder(id) => p.folder(*id).map(|f| f.name.clone()),
                });
                self.bookmarks.renaming = name.map(|n| (which, n));
                if bar_open {
                    self.show(Panel::Rename);
                }
                return self.take_keys(RENAME);
            }
            Act::Renamed(typed) => {
                if let Some((_, name)) = &mut self.bookmarks.renaming {
                    *name = typed;
                }
            }
            Act::RenameDone => {
                if let Some((which, name)) = self.bookmarks.renaming.take() {
                    let name = name.trim();
                    // A folder needs a name; a bookmark without one shows its address.
                    if !name.is_empty() || matches!(which, Which::Page(_)) {
                        places::change(|p| p.rename(&which, name));
                    }
                }
                if bar_open {
                    self.popup = None;
                }
            }
            Act::Star => {
                let tab = self.tab();
                if tab.page != Page::Web || !places::worth(&tab.url) {
                    return Task::none();
                }
                let (url, title) = (tab.url.clone(), tab.title.clone());
                let heading = if places::is_bookmarked(&url) {
                    "Edit bookmark"
                } else {
                    places::change(|p| p.add_bookmark(&url, &title));
                    "Bookmark added"
                };
                self.bookmarks.edit = self.edit_of(url, heading);
                self.popup = Some(Popup::Bookmark);
                return self.take_keys(NAME);
            }
            Act::Name(typed) => {
                if let Some(edit) = &mut self.bookmarks.edit {
                    places::change(|p| p.rename(&Which::Page(edit.url.clone()), typed.trim()));
                    edit.name = typed;
                }
            }
            Act::Folder(Choice { id: None, .. }) => {
                if let Some(edit) = &mut self.bookmarks.edit {
                    edit.new_folder = Some(String::new());
                    return self.take_keys(FOLDER_NAME);
                }
            }
            Act::Folder(Choice { id: Some(folder), .. }) => {
                if let Some(edit) = &mut self.bookmarks.edit {
                    edit.new_folder = None;
                    let page = Which::Page(edit.url.clone());
                    places::change(|p| {
                        p.put(&page, folder, usize::MAX);
                        p.choose_folder(folder);
                    });
                }
            }
            Act::FolderName(typed) => {
                if let Some(Edit { new_folder: Some(name), .. }) = &mut self.bookmarks.edit {
                    *name = typed;
                }
            }
            Act::MakeFolder => {
                if let Some(edit) = &mut self.bookmarks.edit
                    && let Some(name) = edit.new_folder.take()
                {
                    let page = Which::Page(edit.url.clone());
                    let name = if name.trim().is_empty() { "New folder" } else { name.trim() };
                    places::change(|p| {
                        let id = p.add_folder(name, BAR);
                        p.put(&page, id, usize::MAX);
                        p.choose_folder(id);
                    });
                }
            }
            Act::Remove => {
                if let Some(edit) = self.bookmarks.edit.take() {
                    places::change(|p| p.remove(&Which::Page(edit.url)));
                }
                self.popup = None;
            }
            Act::Done => {
                if let Some(edit) = &self.bookmarks.edit
                    && edit.new_folder.is_some()
                {
                    return self.bookmark(app, Act::MakeFolder);
                }
                self.popup = None;
            }
            Act::Expand(id) => {
                if !self.bookmarks.expanded.remove(&id) {
                    self.bookmarks.expanded.insert(id);
                }
            }
            Act::MoveTo(which, Choice { id: Some(folder), .. }) => {
                places::change(|p| p.put(&which, folder, usize::MAX));
            }
            Act::MoveTo(_, Choice { id: None, .. }) => {}
            Act::NewFolder => {
                let id = places::change(|p| p.add_folder("New folder", BAR));
                self.bookmarks.renaming = Some((Which::Folder(id), "New folder".into()));
                return self.take_keys(RENAME);
            }
            Act::ToggleBar => {
                app.settings.bookmarks_bar = if app.settings.bookmarks_bar == BookmarksBar::Always { BookmarksBar::Never } else { BookmarksBar::Always };
                app.save();
            }
        }
        Task::none()
    }

    /// The bar's popup shows this now, where it is.
    fn show(&mut self, panel: Panel) {
        if let Some((_, shown)) = &mut self.bookmarks.open {
            *shown = panel;
        }
    }

    fn edit_of(&self, url: String, heading: &'static str) -> Option<Edit> {
        let name = places::look(|p| p.bookmark(&url).map(|b| b.title.clone()))?;
        Some(Edit { url, name, heading, new_folder: None })
    }

    /// Opens a bookmark here, or with Ctrl in a tab behind.
    fn open(&mut self, app: &mut Shared, url: String) -> Task<Message> {
        self.popup = None;
        if direct::CTRL.load(Ordering::Relaxed) {
            self.open_behind(app, self.active, url);
            return Task::none();
        }
        self.handle(app, Message::Navigate(url))
    }

    /// Where something dragged to `x` on the bar would go: onto the middle of a folder is into it.
    fn drop_at(&self, dragged: &Which, x: f32) -> Target {
        let (shown, _) = self.bar_layout();
        for (i, (item, left, w)) in shown.iter().enumerate() {
            if x >= left + w + SPACING {
                continue;
            }
            if let Item::Folder(f) = item
                && item.which() != *dragged
                && (left + w / 4.0..left + w * 3.0 / 4.0).contains(&x)
            {
                return Target::Into(f.id);
            }
            return Target::Before(if x < left + w / 2.0 { i } else { i + 1 });
        }
        Target::Before(shown.len())
    }

    /// Puts what was dragged where it was let go; whether something was.
    fn dropped(&mut self) -> bool {
        self.bookmarks.down = None;
        let Some((which, to)) = self.bookmarks.drag.take() else { return false };
        places::change(|p| match to {
            Target::Into(folder) => p.put(&which, folder, usize::MAX),
            Target::Before(at) => p.put(&which, BAR, at),
        });
        true
    }
}

impl Browser {
    /// A name field takes the keyboard, its text selected.
    fn take_keys(&self, id: &'static str) -> Task<Message> {
        Task::batch([self.focus(id), self.select_all(id)])
    }
}
