//! Everything on screen. Each window: tab strip (also the title bar), toolbar, page.

use crate::content::{Hole, Page as PageProgram};
use crate::downloads::State;
use crate::engine::{Answer, Ask, DialogKind, EngineKind, ExtensionIcon, Hide, Instead, MenuItem, Permission};
use crate::remote::protocol::Manage;
use crate::field::field;
use crate::glass::{self, Glass, Opening};
use crate::icons::Icon;
use crate::sleep::Sleep;
use crate::settings::{self, Drm, GlassChoice, SearchEngine, SideRest, StartPicture, ThemeChoice, WebsiteTheme};
use crate::style::Look;
use crate::updates::{INSTALL, Installed, Release, installed};
use crate::updating::State as Updating;
use crate::{Hiding, ImportState, LoginMenu, Offer, SaveLogin, TabAction, TabMenu, passwords, places, sync};
use crate::{ADDRESS, Browser, Shared, Category, DIALOG, DIALOG_SECRET, FIND, Message, NEW_TAB_SEARCH, Page, PageDialog, PageMenu, Popup, Held, SETTINGS, SettingChange, Tab, address, blocker, certificate, clock, lists, motion, parts, scene};
use iced::widget::{
    button, center, checkbox, column, container, hover, image, mouse_area, opaque, pick_list, pin, popover, row, rule, scrollable, shader, space,
    stack, svg, text, text_input, transition,
};
use iced::animation::{Animation, Easing};
use iced::{Alignment, Element, Fill, Length, Padding, Widget, mouse, window};

use std::time::Duration;

const EXTENSIONS: &str = "chrome://extensions/";
const STORE: &str = "https://chromewebstore.google.com/";
const GECKO_STORE: &str = "https://addons.mozilla.org/firefox/";

/// The side tabs' edge, which changes their width.
const EDGE: f32 = 5.0;
const TAB_WIDTH: f32 = 220.0;
const MIN_TAB_WIDTH: f32 = 64.0;
/// Glass: the space around the page and the side tabs, and their corners.
const GAP: f32 = 8.0;
pub const PAGE_RADIUS: f32 = 16.0;

/// All of the window under an open menu: a press there closes the menu, and does nothing else.
fn outside<'a>(close: Message) -> Element<'a, Message> {
    mouse_area(space().width(Fill).height(Fill)).on_press(close.clone()).on_right_press(close.clone()).on_middle_press(close).boxed()
}

impl Browser {
    pub fn view<'a>(&'a self, app: &'a Shared) -> Element<'a, Message> {
        let look = app.look();
        let hidden = app.settings.side_rest() == SideRest::Hidden;
        // Glass: the page lies in the window like everything else. The side tabs' edge is a gap, too.
        let inset = if look.glass && !self.fullscreen { Padding { top: 2.0, right: GAP, bottom: GAP, left: if app.settings.side_tabs && !hidden { GAP - EDGE } else { GAP } } } else { Padding::ZERO };
        let page = self.page(app, look);
        let page = match self.update_box(app, look).filter(|_| !self.fullscreen) {
            Some(update) => stack![page, update].boxed(),
            None => page,
        };
        let page = container(page).width(Fill).height(Fill).padding(inset).style(look.page());
        let body: Element<'_, Message> = if self.fullscreen {
            page.boxed()
        } else if app.settings.side_tabs {
            let top = container(column![self.toolbar(app, look), self.bookmarks_bar(app, look), self.progress(look)]).style(look.chrome());
            if app.settings.side_slim {
                let resting = space().width(if hidden { self.side_strip(look) } else { settings::NARROW + EDGE }).height(Fill);
                let resting = if hidden { container(resting).style(look.chrome()).boxed() } else { resting.boxed() };
                column![top, stack![row![resting, page], self.slim_tabs(app, look)]].boxed()
            } else {
                column![top, row![self.side_tabs(app, look, app.settings.side_width, 1.0), page]].boxed()
            }
        } else {
            let chrome = container(column![self.tab_strip(app, look), self.toolbar(app, look), self.bookmarks_bar(app, look), self.progress(look)]).style(look.chrome());
            column![chrome, page].boxed()
        };
        let body = container(body).width(Fill).height(Fill);
        let body = if look.glass { glass::window(look, body).boxed() } else { body.boxed() };
        let menu = match &self.tab_menu {
            Some(menu) => Some(self.tab_menu(look, menu)),
            None => self.field_menu.is_some().then(|| outside(Message::CloseFieldMenu)),
        };
        // The same shape with and without: text fields keep their state.
        let body = stack![body, menu].boxed();
        let body = if self.maximized || self.fullscreen || cfg!(target_os = "macos") { body } else { stack![body, resize_edges()].boxed() };
        container(body).id(self.root.clone()).boxed()
    }

    fn tab_strip<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        // Tabs share the strip, minus room for the new-tab button, the window buttons and a
        // place to grab the window.
        let room = (self.size.width - 8.0 - 36.0 - 3.0 * 42.0 - 80.0).max(MIN_TAB_WIDTH);
        let width = (room / self.tabs.len() as f32 - 2.0).clamp(MIN_TAB_WIDTH, TAB_WIDTH);
        let mut tabs = motion::Strip::across(2.0);
        for (i, tab) in self.tabs.iter().enumerate() {
            tabs = tabs.push(tab.key(), self.tab_button(look, tab, i == self.active, width));
        }
        let new_tab = icon_button(look, Icon::Plus, 15.0).on_press(Message::NewTab { private: false });
        let tabs = tabs.push(u64::MAX, container(new_tab).padding(Padding { left: 2.0, ..Padding::ZERO }).boxed()).active(self.tab().key(), look);
        // The empty part of the strip is the window's title bar.
        let grip = title_grip(Fill, Fill);
        container(row![tabs, grip, self.window_controls(look)].spacing(4).align_y(Alignment::Center))
            .padding(Padding { top: 6.0, right: 6.0, bottom: 0.0, left: 8.0 + NATIVE_BUTTONS })
            .height(if app.settings.compact { 36 } else { 42 })
            .boxed()
    }

    fn window_controls(&self, look: Look) -> Element<'_, Message> {
        if cfg!(target_os = "macos") {
            return space().boxed();
        }
        row![
            window_button(look, Icon::Minimize, Message::Minimize, false),
            window_button(look, if self.maximized { Icon::Restore } else { Icon::Maximize }, Message::ToggleMaximize, false),
            window_button(look, Icon::Close, Message::CloseWindow, true),
        ]
        .spacing(2)
        .boxed()
    }

    /// A tab's own menu, where it was right-clicked.
    fn tab_menu<'a>(&'a self, look: Look, menu: &'a TabMenu) -> Element<'a, Message> {
        let Some(tab) = self.tabs.iter().find(|t| t.id == menu.id) else { return space().boxed() };
        let item = |label: &'static str, action: TabAction| {
            button(text(label).size(13)).padding(Padding { top: 6.0, right: 10.0, bottom: 6.0, left: 10.0 }).width(Fill).style(look.row(false)).on_press(Message::TabAction(menu.id, action))
        };
        let list = column![
            item("Reload", TabAction::Reload),
            item("Duplicate", TabAction::Duplicate),
            // Never a window's last tab.
            (self.tabs.len() > 1).then(|| item("Move to new window", TabAction::NewWindow)),
            item(if tab.pinned { "Unpin" } else { "Pin" }, TabAction::Pin),
            item(if tab.muted { "Unmute site" } else { "Mute site" }, TabAction::Mute),
            rule::horizontal(1),
            item("Close other tabs", TabAction::CloseOthers),
            item("Close tabs to the right", TabAction::CloseRight),
            item("Close", TabAction::Close),
        ]
        .spacing(1);
        let width = 220.0;
        let left = menu.at.x.min(self.size.width - width - 4.0).max(0.0);
        stack![outside(Message::ClosePopup), container(motion::drop_in(look, container(list).padding(4).width(width).style(look.popup()).boxed(), look.popup_radius())).padding(Padding { top: menu.at.y + 4.0, right: 0.0, bottom: 0.0, left })].boxed()
    }

    /// The tabs in a column on the left, with an edge that changes its width.
    /// `open`: how far slim ones have opened (0 to 1).
    fn side_tabs<'a>(&'a self, app: &'a Shared, look: Look, width: f32, open: f32) -> Element<'a, Message> {
        let slim = app.settings.side_slim;
        let narrow = !slim && width <= settings::NARROW;
        let mut list = motion::Strip::down(2.0);
        for (i, tab) in self.tabs.iter().enumerate() {
            list = list.push(tab.key(), self.side_tab(app, look, tab, i == self.active, narrow, open));
        }
        let new_tab = button(row![icon(Icon::Plus, look.muted, 14.0), if narrow { space().boxed() } else { container(text("New tab").size(13).color(look.muted.scale_alpha(open)).wrapping(text::Wrapping::None)).width(Fill).clip(true).boxed() }].spacing(10).align_y(Alignment::Center))
            .padding(Padding { top: 7.0, right: if slim { 0.0 } else { 8.0 }, bottom: 7.0, left: if slim && look.glass { 10.0 } else if slim { 14.0 } else if narrow { 12.0 } else { 10.0 } })
            .width(Fill)
            .style(look.plain())
            .on_press(Message::NewTab { private: false });
        let column = column![scrollable(list.push(u64::MAX, new_tab.boxed()).active(self.tab().key(), look)).spacing(4).height(Fill)].padding(if look.glass { Padding::new(5.0) } else { Padding { top: 6.0, right: 4.0, bottom: 6.0, left: 6.0 } });
        let edge = mouse_area(container(space()).width(EDGE).height(Fill).style(look.bar(if look.glass { iced::Color::TRANSPARENT } else { look.border })))
            .on_press(Message::SideResizeStart)
            .interaction(mouse::Interaction::ResizingHorizontally);
        if look.glass {
            // A pane with space around it, as wide in all as without. Open over the page, it casts a menu's shadow, and none
            // on the page at rest (True glass has the longer one).
            let glass = if slim && look.liquid { Glass::smoke(look).flat() } else { Glass::smoke(look) };
            let pane = glass::on(glass.raised(look, if slim { open } else { 0.0 }), PAGE_RADIUS, container(column).width(width - GAP).height(Fill));
            return row![container(pane).padding(Padding { top: 2.0, right: 0.0, bottom: GAP, left: GAP }), edge].boxed();
        }
        row![container(column).width(width).height(Fill).style(look.chrome()), edge].boxed()
    }

    /// Hidden side tabs: what stays of our window beside the page, to notice the pointer. On Linux it passes through the
    /// page to us, and glass has a gap there. Elsewhere the page's window takes it; on Windows the first pixels of a
    /// window that is not maximized resize it.
    fn side_strip(&self, look: Look) -> f32 {
        if cfg!(target_os = "linux") || look.glass {
            0.0
        } else if cfg!(windows) && !self.maximized {
            8.0
        } else {
            4.0
        }
    }

    /// The side tabs where they rest as a strip of marks, or hidden: they open over the page, which stays as it is.
    fn slim_tabs<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let hidden = app.settings.side_rest() == SideRest::Hidden;
        // Where the pointer opens hidden ones: beyond the edge that resizes the window.
        let edge = if self.maximized { 8.0 } else { 10.0 };
        let bar = move |open: f32| {
            if hidden {
                // They slide in whole. Further out than they are wide, for their shadow.
                let width = settings::open_width(app.settings.side_width);
                let all = container(self.side_tabs(app, look, width, 1.0)).height(Fill).style(look.over_page(open));
                let away = ((width + EDGE + 40.0) * (1.0 - open)).round();
                return pin(all).x(-away).width((width + EDGE - away).max(edge)).height(Fill).boxed();
            }
            let width = settings::NARROW + (settings::open_width(app.settings.side_width) - settings::NARROW) * open;
            container(self.side_tabs(app, look, width.round(), open)).height(Fill).style(look.over_page(open)).boxed()
        };
        let bar: Element<'_, Message> = if motion::on() {
            let start = move || Animation::new(self.side_open).duration(Duration::from_millis(150)).easing(Easing::EaseOutCubic);
            transition(self.side_open, start, move |a, now| bar(a.interpolate(0.0, 1.0, now))).on_finish(Message::SideSettled).boxed()
        } else {
            bar(if self.side_open { 1.0 } else { 0.0 })
        };
        mouse_area(opaque(bar)).on_enter(Message::SideHover(true)).on_exit(Message::SideHover(false)).boxed()
    }

    fn side_tab<'a>(&'a self, app: &'a Shared, look: Look, tab: &'a Tab, active: bool, narrow: bool, open: f32) -> Element<'a, Message> {
        let slim = app.settings.side_slim;
        let marker = self.tab_marker(look, tab);
        let content: Element<'a, Message> = if narrow {
            container(marker).center_x(Fill).boxed()
        } else {
            let label = text(tab.label()).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End);
            let label = label.color(if active { look.text } else { look.muted }.scale_alpha(open));
            // Not while there is no room: it would take the click meant for the tab.
            let close = (open > 0.7).then(|| button(icon(Icon::Close, look.muted, 12.0)).padding(3).style(look.plain()).on_press(Message::CloseTab(tab.id)));
            row![marker, container(label).width(Fill), close].spacing(8).align_y(Alignment::Center).boxed()
        };
        // Slim ones: their marks are in the middle of the strip, and stay there when it opens.
        tab_area(look, tab, active, content, Fill, Length::Fixed(34.0), if slim && look.glass { 9.0 } else if slim { 13.0 } else { 10.0 })
    }

    fn tab_button<'a>(&'a self, look: Look, tab: &'a Tab, active: bool, width: f32) -> Element<'a, Message> {
        let marker = self.tab_marker(look, tab);
        let close = button(icon(Icon::Close, look.muted, 12.0))
            .padding(3)
            .style(look.plain())
            .on_press(Message::CloseTab(tab.id));
        let label = text(tab.label()).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End);
        let content = row![marker, container(label).width(Fill), close].spacing(8).align_y(Alignment::Center);
        self.tab_width.set(width);
        // Pinned tabs: their mark only.
        let (content, width): (Element<'a, Message>, f32) = if tab.pinned { (container(self.tab_marker(look, tab)).center_x(Fill).boxed(), 40.0) } else { (content.boxed(), width) };
        tab_area(look, tab, active, content, Length::Fixed(width), Length::Shrink, 10.0)
    }

    /// What a tab shows before its title: private, recording, or its engine's colour.
    fn tab_marker<'a>(&'a self, look: Look, tab: &'a Tab) -> Element<'a, Message> {
        // As wide in every state: the title stays where it is.
        let marker = container(self.tab_mark(look, tab)).center_x(16).boxed();
        if tab.muted {
            row![marker, icon(Icon::Muted, look.muted, 12.0)].spacing(3).align_y(Alignment::Center).boxed()
        } else {
            marker
        }
    }

    fn tab_mark<'a>(&'a self, look: Look, tab: &'a Tab) -> Element<'a, Message> {
        if tab.recording {
            icon(Icon::Record, look.danger, 14.0)
        } else if tab.private {
            icon(Icon::Mask, look.private, 14.0)
        } else if let (Some(icon), None) = (&tab.icon, tab.progress) {
            // Fainter while its page is not loaded.
            image(icon.at(16.0 * self.scale)).width(16).height(16).opacity(if tab.asleep { 0.5f32 } else { 1.0 }).boxed()
        } else if tab.page == Page::Web && tab.progress.is_some() && motion::on() {
            motion::spinner(look.engine(tab.engine)).boxed()
        } else if tab.page == Page::Web {
            // The engine's colour, dimmed while loading.
            let c = look.engine(tab.engine);
            container(space().width(8).height(8))
                .style(Look::dot(if tab.progress.is_some() || tab.asleep { c.scale_alpha(0.35) } else { c }))
                .boxed()
        } else {
            icon(if matches!(tab.page, Page::Settings(_)) { Icon::Settings } else { Icon::Search }, look.muted, 14.0)
        }
    }

    fn toolbar<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let tab = self.tab();
        let web = tab.page == Page::Web;
        let reload = if tab.progress.is_some() {
            icon_button(look, Icon::Close, 16.0).on_press(Message::Stop)
        } else {
            icon_button(look, Icon::Reload, 16.0).on_press_maybe(web.then_some(Message::Reload))
        };
        let nav = row![
            icon_button(look, Icon::Back, 18.0).on_press_maybe((web && tab.back).then_some(Message::Back)),
            icon_button(look, Icon::Forward, 18.0).on_press_maybe((web && tab.forward).then_some(Message::Forward)),
            reload,
        ]
        .spacing(2);
        let nav = glass::if_glass(look, Glass::smoke, 17.0, container(nav).padding(if look.glass { Padding::from([2, 5]) } else { Padding::ZERO }));
        let menu = popover(
            stack![
                icon_button(look, Icon::Menu, 18.0).on_press(Message::Toggle(Popup::Menu)),
                // A newer version is out.
                app.update.as_ref().map(|_| container(container(space().width(7).height(7)).style(Look::dot(look.accent))).align_right(30).padding(Padding { top: 4.0, right: 4.0, ..Padding::ZERO })),
            ],
            (self.popup == Some(Popup::Menu)).then(|| self.menu(app, look)),
        )
        .position(popover::Position::Bottom)
        .gap(6)
        .on_close(Message::ClosePopup);
        let running: Vec<_> = app.downloads.iter().filter(|d| d.state == State::Running).collect();
        let downloads: Element<'_, Message> = if app.downloads.is_empty() && self.popup != Some(Popup::Downloads) {
            space().boxed()
        } else {
            let color = if running.is_empty() && !app.downloads_news { look.text } else { look.accent };
            let total: Option<u64> = running.iter().map(|d| d.total).sum();
            let received: u64 = running.iter().map(|d| d.received).sum();
            let permille = total.filter(|t| *t > 0).map(|total| (received.min(total) * 1000 / total) as u16);
            let mut mark = column![motion::pulse(icon(Icon::Download, color, 18.0), app.downloads.len() as u64).boxed()].spacing(2).align_x(Alignment::Center);
            let done: Element<'_, Message> = match permille {
                Some(permille) => {
                    mark = mark.push(container(progress(look, permille)).width(18).boxed());
                    text(format!("{}%", permille / 10)).size(12).color(look.muted).boxed()
                }
                None => space().boxed(),
            };
            let button = button(row![mark, done].spacing(4).align_y(Alignment::Center))
                // Less above and below while the bar is there, so that the toolbar stays as it is.
                .padding(Padding::from([if permille.is_some() { 3 } else { 6 }, 6]))
                .style(look.plain())
                .on_press(Message::Toggle(Popup::Downloads));
            popover(button, (self.popup == Some(Popup::Downloads)).then(|| self.downloads_popup(app, look)))
                .position(popover::Position::Bottom)
                .gap(6)
                .on_close(Message::ClosePopup)
                .boxed()
        };
        let mut bar = row![nav, self.address_field(app, look), self.extension_buttons(app, look), downloads, menu].spacing(8).align_y(Alignment::Center);
        if app.settings.side_tabs {
            // No tab strip: the toolbar is the title bar.
            let grip = title_grip(24.into(), 30.into());
            bar = bar.push(grip).push(self.window_controls(look));
        }
        container(bar)
            // With the tabs at the side, the toolbar is at the window's top left.
            .padding(Padding { top: 6.0, right: 8.0, bottom: 6.0, left: 8.0 + if app.settings.side_tabs { NATIVE_BUTTONS } else { 0.0 } })
            .style(look.page())
            .boxed()
    }

    /// Which engine's extensions belong to the tab, and whether they are at work on its page.
    fn extensions_here(&self) -> (EngineKind, bool) {
        let tab = self.tab();
        let engine = if tab.engine == EngineKind::Gecko { EngineKind::Gecko } else { EngineKind::Chromium };
        // Gecko's private tabs have a process of their own, without any.
        (engine, tab.page == Page::Web && tab.engine == engine && !(engine == EngineKind::Gecko && tab.private))
    }

    fn extension_buttons<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let (engine, here) = self.extensions_here();
        let tab = self.tab();
        // Extensions do nothing on such a page: say so instead of showing them.
        if tab.page == Page::Web && !here {
            if app.extensions.is_empty() && app.gecko_extensions.is_empty() {
                return space().boxed();
            }
            let words = row![icon(Icon::Puzzle, look.muted, 18.0), text(if tab.engine == engine { "off in private tabs" } else { "not supported" }).size(12).color(look.muted)]
                .spacing(6)
                .align_y(Alignment::Center);
            return motion::slide_in(look, container(words).center_y(30.0).padding([0, 6]).boxed(), tab.engine as u64).boxed();
        }
        let extensions = app.extensions_of(engine);
        if extensions.is_empty() {
            return space().boxed();
        }
        let mut buttons = row![].spacing(2).align_y(Alignment::Center);
        for e in extensions.iter().filter(|e| e.on && e.button && !app.settings.unpinned.contains(&e.id)) {
            let state = tab.buttons.get(&e.id);
            let lit = here && state.is_none_or(|s| s.on);
            let face = container(extension_icon(look, state.and_then(|s| s.dark.as_ref().filter(|_| look.dark).or(s.icon.as_ref())).or(e.icon.as_ref()), 18.0, lit)).center(30.0);
            let badge = state.and_then(|s| s.badge.as_ref()).filter(|_| here).map(|b| {
                let color = |[r, g, b, a]: [u8; 4]| iced::Color::from_rgba8(r, g, b, a as f32 / 255.0);
                container(container(text(&b.text).size(9).color(color(b.front)).wrapping(text::Wrapping::None)).padding([0, 3]).style(look.bar(color(b.back))))
                    .align_right(30)
                    .align_bottom(30)
                    .padding(1)
            });
            buttons = buttons.push(
                button(stack![face, badge])
                    .padding(0)
                    .style(look.plain())
                    .on_press_maybe(lit.then(|| Message::PressExtension(e.id.clone())))
                    .boxed(),
            );
        }
        let all = popover(
            icon_button(look, Icon::Puzzle, 18.0).on_press(Message::Toggle(Popup::Extensions)),
            (self.popup == Some(Popup::Extensions)).then(|| self.extensions_popup(app, look)),
        )
        .position(popover::Position::Bottom)
        .gap(6)
        .on_close(Message::ClosePopup);
        buttons.push(all.boxed()).boxed()
    }

    fn extensions_popup<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let (engine, here) = self.extensions_here();
        let tab = self.tab();
        let mut list = column![].spacing(2);
        for e in app.extensions_of(engine).iter().filter(|e| e.on) {
            let pinned = !app.settings.unpinned.contains(&e.id);
            let state = tab.buttons.get(&e.id);
            let lit = here && state.is_none_or(|s| s.on);
            let name = text(&e.name).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End);
            let press = button(row![extension_icon(look, e.icon.as_ref(), 16.0, here), container(name).width(Fill)].spacing(10).align_y(Alignment::Center))
                .padding(Padding { top: 7.0, right: 8.0, bottom: 7.0, left: 8.0 })
                .width(Fill)
                .style(look.row(false))
                .on_press_maybe((lit && e.button).then(|| Message::PressExtension(e.id.clone())));
            let pin: Element<'_, Message> = if e.button {
                button(icon(Icon::Pin, if pinned { look.accent } else { look.muted }, 15.0))
                    .padding(6)
                    .style(look.plain())
                    .on_press(Message::PinExtension(e.id.clone(), !pinned))
                    .boxed()
            } else {
                space().boxed()
            };
            list = list.push(row![press, pin].spacing(2).align_y(Alignment::Center).boxed());
        }
        let note: Element<'_, Message> = if here {
            space().boxed()
        } else {
            text(format!("These work on pages shown with {engine}.")).size(11).color(look.muted).boxed()
        };
        let link = |label: &'static str, press: Message| {
            button(text(label).size(13)).padding(Padding { top: 7.0, right: 8.0, bottom: 7.0, left: 8.0 }).width(Fill).style(look.row(false)).on_press(press)
        };
        let (manage, more) = match engine {
            EngineKind::Gecko => (Message::OpenSettings(Category::Extensions), link("Get more from Firefox Add-ons", Message::OpenIn(engine, GECKO_STORE))),
            _ => (Message::OpenNew(EXTENSIONS), link("Get more from the Chrome Web Store", Message::OpenNew(STORE))),
        };
        let list = container(scrollable(list).spacing(4)).height(iced::Shrink.max(420));
        popup_box(look, column![list, note, rule::horizontal(1), link("Manage extensions", manage), more].spacing(6), 300.0)
    }

    /// The extensions of the engines that have any. Chromium has a page of its own for its.
    fn extension_groups<'a>(&'a self, app: &'a Shared, look: Look) -> Vec<(Option<&'static str>, Vec<Part<'a>>)> {
        let small = |label: &'static str| button(text(label).size(13)).padding(Padding::from([6, 12])).style(look.row(false));
        let mut groups = vec![(Some("In Chromium tabs"), vec![setting(look, "Chrome's extensions", "From the Chrome Web Store. Chromium has its own page for them.",
            row![small("Get more").on_press(Message::OpenNew(STORE)), small("Manage").on_press(Message::OpenNew(EXTENSIONS))].spacing(4).boxed())])];
        if !EngineKind::Gecko.available() {
            return groups;
        }
        let mut lines = vec![setting(look, "Firefox's extensions", "From Mozilla's store. They do not run in private tabs.",
            small("Get more").on_press(Message::OpenIn(EngineKind::Gecko, GECKO_STORE)).boxed())];
        for e in &app.gecko_extensions {
            let Some(more) = &e.more else { continue };
            let id = &e.id;
            let act = |what| Message::ManageExtension(id.clone(), what);
            let about = more.broken.as_deref().unwrap_or_else(|| more.about.lines().next().unwrap_or_default());
            let words = column![
                row![text(&e.name).size(14), text(&more.version).size(11).color(look.muted)].spacing(8).align_y(Alignment::Center),
                (!about.is_empty()).then(|| text(about).size(12).color(look.muted).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End)),
            ];
            let controls = if self.removing.as_ref() == Some(id) {
                row![text("Remove it, with its data?").size(12).color(look.muted), small("Keep").on_press(Message::RemoveExtension(None)), small("Remove").style(look.primary()).on_press(act(Manage::Remove))]
            } else {
                row![
                    (e.on && more.options).then(|| small("Options").on_press(act(Manage::Options))),
                    small("Remove").on_press(Message::RemoveExtension(Some(id.clone()))),
                    more.broken.is_none().then(|| motion::switch(look, e.on).on_toggle(move |on| Message::ManageExtension(id.clone(), if on { Manage::On } else { Manage::Off }))),
                ]
            };
            let line = row![extension_icon(look, e.icon.as_ref(), 24.0, e.on), words.spacing(3).width(Fill), controls.spacing(6).align_y(Alignment::Center)].spacing(12).align_y(Alignment::Center);
            lines.push(Part::Line(format!("{} {}", e.name, more.about), line.boxed()));
        }
        groups.push((Some("In Gecko tabs"), lines));
        groups
    }

    /// A text field of ours, with its menu.
    pub fn with_menu<'a>(&'a self, name: &'static str, value: &str, input: iced::widget::TextInput<'a, Message>, look: Look) -> Element<'a, Message> {
        field(self.id, name, value, input, look, self.field_menu.as_ref(), None)
    }

    fn address_field<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let tab = self.tab();
        let web = tab.page == Page::Web;
        let editing = self.editing.is_some();
        let value: &str = match (&self.editing, tab.page) {
            (Some(text), _) => text,
            (None, Page::Web) => &tab.shown,
            (None, Page::Settings(category)) => category.address(),
            (None, Page::NewTab) => "",
        };
        let input = text_input(app.settings.search.placeholder(), value)
            .on_input(Message::AddressEdited)
            .on_submit(Message::AddressSubmitted)
            .size(14)
            .padding(Padding { top: 6.0, right: 4.0, bottom: 6.0, left: 4.0 })
            .style(look.bare_input());
        // Shown short, copied in full.
        let whole = (web && !editing).then_some((tab.shown.as_str(), tab.url.as_str()));
        let input = field(self.id, ADDRESS, value, input, look, self.field_menu.as_ref(), whole);

        let lead: Element<'_, Message> = if web && !editing {
            let pill = button(row![text(tab.engine.name()).size(12), icon(Icon::Down, look.engine(tab.engine), 11.0)].spacing(4).align_y(Alignment::Center))
                .padding(Padding { top: 3.0, right: 6.0, bottom: 3.0, left: 8.0 })
                .style(look.pill(look.engine(tab.engine)))
                .on_press(Message::Toggle(Popup::Engine));
            let pill = popover(pill, (self.popup == Some(Popup::Engine)).then(|| self.engine_popup(app, look)))
                .position(popover::Position::Bottom)
                .gap(8)
                .on_close(Message::ClosePopup);
            let security = if address::is_secure(&tab.url) && tab.connection.as_ref().is_none_or(|c| c.is_fine()) {
                icon(Icon::Lock, look.muted, 14.0)
            } else {
                icon(Icon::Warning, look.danger, 14.0)
            };
            let security = button(security).padding(3).style(look.plain()).on_press(Message::Toggle(Popup::Site));
            let security = popover(security, (self.popup == Some(Popup::Site)).then(|| self.site_popup(look)))
                .position(popover::Position::Bottom)
                .gap(8)
                .on_close(Message::ClosePopup);
            row![pill, security].spacing(8).align_y(Alignment::Center).boxed()
        } else {
            icon(Icon::Search, look.muted, 15.0)
        };

        let shield: Element<'_, Message> = if web {
            let allowed = tab.site().is_some_and(|s| app.settings.trackers_allowed.contains(&s));
            let on = app.settings.block_trackers && !allowed && blocker::ready();
            let blocked = tab.blocked + tab.turned_away.len() as u32;
            let badge: Element<'_, Message> = if on && blocked > 0 {
                text(blocked.to_string()).size(11).color(look.muted).boxed()
            } else {
                space().boxed()
            };
            let button = button(row![icon(if on { Icon::Shield } else { Icon::ShieldOff }, if on { look.accent } else { look.muted }, 16.0), badge].spacing(3).align_y(Alignment::Center))
                .padding(4)
                .style(look.plain())
                .on_press(Message::Toggle(Popup::Shield));
            popover(button, (self.popup == Some(Popup::Shield)).then(|| self.shield_popup(app, look)))
                .position(popover::Position::Bottom)
                .gap(8)
                .on_close(Message::ClosePopup)
                .boxed()
        } else {
            space().boxed()
        };

        let star: Element<'_, Message> = if web && !editing {
            let on = places::is_bookmarked(&tab.url);
            let star = button(motion::pulse(icon(Icon::Star, if on { look.accent } else { look.muted }, 15.0), on as u64)).padding(4).style(look.plain()).on_press(Message::Bookmarks(crate::bookmarks::Act::Star));
            popover(star, (self.popup == Some(Popup::Bookmark)).then(|| self.in_reach(self.edit_box(look)))).position(popover::Position::Bottom).gap(8).on_close(Message::ClosePopup).boxed()
        } else {
            space().boxed()
        };
        // A page that would like to play something protected, before anybody has clicked in it.
        let protected: Element<'_, Message> = if !web || editing {
            space().boxed()
        } else if tab.fetching {
            text("Downloading Widevine\u{2026}").size(12).color(look.muted).boxed()
        } else if tab.asks.iter().any(|a| a.quiet) {
            button(row![icon(Icon::Play, look.accent, 11.0), text("Protected media").size(12)].spacing(4).align_y(Alignment::Center))
                .padding(Padding { top: 3.0, right: 8.0, bottom: 3.0, left: 6.0 })
                .style(look.pill(look.accent))
                .on_press(Message::ShowQuestion)
                .boxed()
        } else {
            space().boxed()
        };
        let focused = editing;
        let field = container(row![lead, input, protected, star, shield].spacing(6).align_y(Alignment::Center))
            .padding(Padding { top: 2.0, right: 6.0, bottom: 2.0, left: 8.0 })
            .width(Fill)
            .style(look.field(focused));
        let field: Element<'_, Message> = if look.glass { glass::on(Glass::field(look, focused), 18.0, field).gives().boxed() } else { field.boxed() };
        let offers = (editing && !self.offers.is_empty() && tab.page != Page::NewTab).then(|| self.offers_list(app, look, (self.size.width - 360.0).clamp(420.0, 960.0)));
        popover(field, offers).position(popover::Position::Bottom).gap(4).on_close(Message::ClosePopup).boxed()
    }

    /// What the address bar offers for the text being typed.
    fn offers_list<'a>(&'a self, app: &'a Shared, look: Look, width: f32) -> Element<'a, Message> {
        let mut list = column![].spacing(1);
        for (i, offer) in self.offers.iter().enumerate() {
            let (mark, title, detail) = match offer {
                Offer::Tab(_, title, url) => (Icon::Tabs, title.clone(), format!("Switch to tab · {}", address::display(url))),
                Offer::Place(p) => (if p.bookmark { Icon::Star } else { Icon::Clock }, if p.title.is_empty() { address::display(&p.url) } else { p.title.clone() }, address::display(&p.url)),
                Offer::Search(q) => (Icon::Search, q.clone(), format!("Search with {}", app.settings.search)),
            };
            let line = row![
                icon(mark, look.muted, 14.0),
                text(title).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End).width(Length::FillPortion(3)),
                text(detail).size(12).color(look.muted).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End).width(Length::FillPortion(2)),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            list = list.push(button(line).padding(Padding { top: 6.0, right: 10.0, bottom: 6.0, left: 10.0 }).width(Fill).style(look.row(self.offer == Some(i))).on_press(Message::TakeOffer(i)).boxed());
        }
        motion::drop_in(look, container(list).padding(4).width(width).style(look.popup()).boxed(), look.popup_radius()).boxed()
    }

    fn history_page<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let found = places::history(&self.places_query);
        let mut list = column![].spacing(2);
        let mut day = String::new();
        for v in found.iter().take(500) {
            let when = days_ago(v.last);
            if when != day {
                list = list.push(text(when.clone()).size(12).color(look.muted).boxed());
                day = when;
            }
            list = list.push(place_line(look, &v.title, &v.url, (Message::Navigate(v.url.clone()), Message::ForgetVisit(v.url.clone()))));
        }
        if found.is_empty() {
            list = list.push(text(if self.places_query.is_empty() { "Nothing yet. Private tabs are never kept here." } else { "Nothing found." }).size(13).color(look.muted).boxed());
        }
        let sure = self.history_sure;
        let clear = button(text(if sure { "Clear on all computers" } else { "Clear all history" }).size(12).color(if sure { look.danger } else { look.text }));
        let clear = clear.padding(Padding::from([5, 10])).style(look.row(sure)).on_press(Message::ForgetHistory);
        let note = match () {
            _ if app.settings.clear_on_exit => "Cleared when the browser closes (Settings).",
            _ if crate::sync::shares_history() => "The same on all your computers in sync. What you clear here is cleared on all of them.",
            _ => "Kept on this computer only.",
        };
        library(self, look, Category::History.name(), "Search history", note, &self.places_query, list, Some(clear.boxed()))
    }

    fn filters_page<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let mut list = column![].spacing(2);
        for part in self.filter_parts(app, look, &self.places_query) {
            list = list.push(part.element());
        }
        let note = if app.settings.block_trackers { "Each list makes pages a little slower to check: choose what you need. They are fetched from those who keep them, and renewed by themselves." } else { "Tracker blocking is off in Settings: no list is in use." };
        library(self, look, Category::Filters.name(), "Search filter lists", note, &self.places_query, list, None)
    }

    /// The lists that fit the query (all for none), then the user's own.
    fn filter_parts<'a>(&'a self, app: &'a Shared, look: Look, query: &str) -> Vec<Part<'a>> {
        let s = &app.settings;
        let query = query.to_lowercase();
        let fits = |texts: [&str; 2]| query.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&query));
        // How many rules; "on their way" until the list is there.
        let rules = |urls: &[&str]| match blocker::count(urls) {
            Some(n) => format!("{} rules", thousands(n)),
            None => "on its way".to_owned(),
        };
        let entry = |on: bool, name: &str, about: &str, count: Option<String>, change: Option<Message>| {
            let words = column![text(name.to_owned()).size(13), text(about.to_owned()).size(12).color(look.muted)].spacing(1).width(Fill);
            let line = row![checkbox(on).size(16).on_toggle_maybe(change.clone().map(|m| move |_: bool| m.clone())), words, text(count.unwrap_or_default()).size(12).color(look.muted)].spacing(12).align_y(Alignment::Center);
            Part::Line(format!("{name} {about}"), button(line).padding(Padding::from([7, 12])).width(Fill).style(look.row(false)).on_press_maybe(change).boxed())
        };
        let mut lines = vec![];
        let heading = |name: &'static str| Part::Other(container(text(name).size(12).color(look.muted)).padding(Padding { top: 12.0, right: 0.0, bottom: 4.0, left: 12.0 }).boxed());
        if fits(["always in use", "easylist easyprivacy ublock origin"]) {
            lines.push(entry(s.block_trackers, "Ads and trackers", "Always in use. EasyList, EasyPrivacy, uBlock Origin", None, None));
        }
        for group in lists::Group::ALL {
            let some: Vec<_> = lists::ALL.iter().filter(|l| l.group == group && fits([l.name, l.about])).collect();
            if some.is_empty() {
                continue;
            }
            lines.push(heading(group.name()));
            for l in some {
                let on = l.is_on(&s.filter_lists);
                lines.push(entry(on, l.name, l.about, (on && s.block_trackers).then(|| rules(l.from)), Some(Message::ChooseList(l.id, !on))));
            }
        }
        lines.push(heading("Your own"));
        for own in s.own_lists.iter().chain(&s.own_rules) {
            let count = s.own_lists.contains(own).then(|| rules(&[own]));
            lines.push(Part::Other(
                row![
                    text(own.clone()).size(13).width(Fill).wrapping(text::Wrapping::WordOrGlyph),
                    text(count.unwrap_or_default()).size(12).color(look.muted),
                    button(text("Remove").size(12)).padding(Padding::from([4, 8])).style(look.row(false)).on_press(Message::ForgetFilter(own.clone())),
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .padding(Padding::from([3, 12]))
                .boxed(),
            ));
        }
        let typed = text_input("Address of a list (https://...), or a rule such as  example.com##.banner", &self.filter_typed).on_input(Message::FilterEdited).on_submit(Message::AddFilter).size(13).padding(9).style(look.input());
        let typed = self.with_menu("filter", &self.filter_typed, typed, look);
        let add = button(text("Add").size(13)).padding(Padding::from([8, 14])).style(look.row(false)).on_press(Message::AddFilter);
        lines.push(Part::Other(container(row![typed, add].spacing(8).align_y(Alignment::Center)).padding(Padding::from([4, 12])).boxed()));
        if !s.hidden.is_empty() && fits(["hidden by you", "hide parts of pages"]) {
            lines.push(heading("Hidden by you"));
            for (site, hidden) in &s.hidden {
                let count = match parts::count(hidden) {
                    1 => "1 part".to_owned(),
                    n => format!("{n} parts"),
                };
                lines.push(Part::Other(
                    row![
                        text(site.clone()).size(13).width(Fill).wrapping(text::Wrapping::WordOrGlyph),
                        text(count).size(12).color(look.muted),
                        button(text("Show again").size(12)).padding(Padding::from([4, 8])).style(look.row(false)).on_press(Message::ShowHidden(site.clone())),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center)
                    .padding(Padding::from([3, 12]))
                    .boxed(),
                ));
            }
        }
        lines
    }

    fn progress(&self, look: Look) -> Element<'_, Message> {
        let line = motion::progress(self.tab().progress, look.accent, self.tab().key());
        container(line).style(look.page()).boxed()
    }

    /// A page of ours, rising into place in a new tab.
    fn arrives<'a>(&self, look: Look, page: Element<'a, Message>) -> Element<'a, Message> {
        motion::rise(look, page, self.tab().key(), self.tab().is_fresh()).boxed()
    }

    fn page<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let tab = self.tab();
        match tab.page {
            Page::NewTab => self.new_tab_page(app, look),
            Page::Settings(category) => self.arrives(look, self.settings_page(app, look, category)),
            Page::Web => {
                if let Some(why) = tab.crashed.as_ref().filter(|_| tab.view.is_some()) {
                    return self.crashed_page(look, why);
                }
                if let Some(held) = &tab.held {
                    return self.held_page(look, held);
                }
                let Some(view) = tab.view else { return space().boxed() };
                // Not over the page there: the system would leave it to the engine that hangs to pass our clicks on.
                if cfg!(windows) && app.engines.is_stuck(view) {
                    return self.stuck_page(look, tab.engine);
                }
                let page = shader(PageProgram {
                    view,
                    cursor: tab.cursor,
                    on_input: |_, input| Message::Page(input),
                    on_place: Message::PagePlace,
                    on_zoom: |up| Message::ZoomBy(if up { 0.1 } else { -0.1 }),
                })
                .width(Fill)
                .height(Fill);
                // Around a page that is smaller than its area (during a resize) the UI shows.
                let hole = tab.painted.map_or((0.0, 0.0), |(w, h)| (w as f32 / self.page_scale(), h as f32 / self.page_scale()));
                let mut layers = if look.glass && !self.fullscreen {
                    stack![glass::on(Glass::page(look), PAGE_RADIUS, page).beyond(1.0), shader(Opening(PAGE_RADIUS)).width(hole.0).height(hole.1)]
                } else {
                    stack![page, shader(Hole).width(hole.0).height(hole.1)]
                };
                if self.find.is_some() {
                    layers = layers.push(container(self.find_bar(look)).align_right(Fill).padding(12).boxed());
                }
                if app.engines.is_stuck(view) {
                    layers = layers.push(container(self.stuck_bar(look, tab.engine)).center_x(Fill).padding(12).boxed());
                } else if let Some(hiding) = &tab.hiding {
                    layers = layers.push(container(self.hide_bar(look, hiding)).center_x(Fill).padding(12).boxed());
                }
                if let Some(save) = &tab.save_login {
                    layers = layers.push(container(self.save_login_box(look, save)).align_left(Fill).padding(12).boxed());
                } else if let Some(ask) = tab.question() {
                    layers = layers.push(container(self.ask_box(look, ask)).align_left(Fill).padding(12).boxed());
                }
                if let Some(menu) = &tab.login_menu {
                    layers = layers.push(self.login_menu(look, menu));
                }
                if let Some(menu) = &tab.menu {
                    layers = layers.push(self.page_menu(look, menu));
                }
                if let Some(dialog) = &tab.dialog {
                    layers = layers.push(container(self.page_dialog(look, tab, dialog)).center_x(Fill).padding(24).boxed());
                }
                layers.boxed()
            }
        }
    }

    /// A dropdown or menu the page asked for, below its box or, where there is no room, above it.
    fn page_menu<'a>(&self, look: Look, menu: &'a PageMenu) -> Element<'a, Message> {
        const ROW: f32 = 28.0;
        let mut list = column![];
        for (i, item) in menu.items.iter().enumerate() {
            list = list.push(match item {
                MenuItem::Entry { label, enabled, chosen } => {
                    let label = text(label).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End);
                    let label = if *enabled { label } else { label.color(look.muted) };
                    let mark: Element<'_, Message> = if *chosen { icon(Icon::Check, look.accent, 13.0) } else { space().width(13).boxed() };
                    button(row![mark, label].spacing(6).align_y(Alignment::Center))
                        .padding(Padding { top: 0.0, right: 10.0, bottom: 0.0, left: 6.0 })
                        .width(Fill)
                        .height(ROW)
                        .style(look.row(menu.current == Some(i)))
                        .on_press_maybe(enabled.then_some(Message::MenuPick(menu.id, Some(i))))
                        .boxed()
                }
                MenuItem::Heading(label) => container(text(label).size(11).color(look.muted)).padding(6).height(ROW).boxed(),
                MenuItem::Line => container(rule::horizontal(1)).padding(4).boxed(),
            });
        }
        let lines = menu.items.iter().filter(|i| **i == MenuItem::Line).count() as f32;
        let [x, y, w, h] = menu.at.map(|v| v as f32 / self.scale);
        let (area_w, area_h) = self.page_size;
        let longest = menu.items.iter().map(|i| if let MenuItem::Entry { label, .. } = i { label.chars().count() } else { 0 }).max().unwrap_or(0);
        let width = w.max((longest as f32 * 7.5 + 50.0).clamp(120.0, 420.0)).min(area_w);
        let wanted = (menu.items.len() as f32 - lines) * ROW + lines * 9.0 + 10.0;
        let (below, above) = (area_h - (y + h), y);
        let (top, height) = if wanted <= below || below >= above {
            (y + h, wanted.min(below.max(ROW)))
        } else {
            (y - wanted.min(above), wanted.min(above))
        };
        let left = x.min(area_w - width).max(0.0);
        let list = motion::drop_in(look, container(scrollable(list)).padding(4).width(width).height(height).style(look.popup()).boxed(), look.popup_radius()).key(menu.id);
        // A press anywhere else closes it.
        let outside = mouse_area(space().width(Fill).height(Fill))
            .on_press(Message::MenuPick(menu.id, None))
            .on_right_press(Message::MenuPick(menu.id, None));
        stack![outside, container(list).padding(Padding { top: top.max(0.0), right: 0.0, bottom: 0.0, left })].boxed()
    }

    /// The saved logins under a login field.
    fn login_menu<'a>(&self, look: Look, menu: &'a LoginMenu) -> Element<'a, Message> {
        let mut list = column![].spacing(2);
        for name in &menu.names {
            let shown = if name.is_empty() { "(no name)" } else { name.as_str() };
            let row = row![icon(Icon::Key, look.muted, 14.0), column![text(shown).size(13), text("••••••••").size(11).color(look.muted)].spacing(1)].spacing(10).align_y(Alignment::Center);
            list = list.push(button(row).padding(Padding { top: 6.0, right: 10.0, bottom: 6.0, left: 8.0 }).width(Fill).style(look.row(false)).on_press(Message::PickLogin(Some(name.clone()))).boxed());
        }
        if menu.fresh {
            let row = row![icon(Icon::Key, look.accent, 14.0), column![text("Use a strong password").size(13), text("Made up here, saved when you send the form").size(11).color(look.muted)].spacing(1)].spacing(10).align_y(Alignment::Center);
            list = list.push(button(row).padding(Padding { top: 6.0, right: 10.0, bottom: 6.0, left: 8.0 }).width(Fill).style(look.row(false)).on_press(Message::PickLogin(None)).boxed());
        }
        let [x, y, w, h] = menu.at.map(|v| v as f32 / self.scale);
        let width = w.clamp(240.0, 360.0).min(self.page_size.0);
        let left = x.min(self.page_size.0 - width).max(0.0);
        let rows = menu.names.len() + menu.fresh as usize;
        let height = rows as f32 * 44.0 + 12.0;
        let top = if y + h + height <= self.page_size.1 { y + h + 2.0 } else { (y - height - 2.0).max(0.0) };
        let list = motion::drop_in(look, container(list).padding(4).width(width).style(look.popup()).boxed(), look.popup_radius());
        container(list).padding(Padding { top, right: 0.0, bottom: 0.0, left }).boxed()
    }

    /// Above the page while the user hides parts of it.
    fn hide_bar<'a>(&self, look: Look, hiding: &'a Hiding) -> Element<'a, Message> {
        let words = match hiding.parts {
            0 => format!("Click what you want to hide on {}", hiding.site),
            1 => format!("Hidden on {} from now on", hiding.site),
            n => format!("{n} parts hidden on {} from now on", hiding.site),
        };
        let room = words.chars().count() as f32 * 8.0 + 380.0;
        let choice = |label: &'static str, step: Hide| button(text(label).size(13).wrapping(text::Wrapping::None)).padding(Padding::from([6, 12])).on_press(Message::Hide(step));
        let words = row![icon(Icon::Hide, look.muted, 16.0), text(words).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::Middle)].spacing(10).align_y(Alignment::Center);
        let mut choices = row![].spacing(10).align_y(Alignment::Center);
        if hiding.parts > 0 {
            choices = choices.push(choice("Undo", Hide::Back).style(look.row(false)).boxed());
            if hiding.wider {
                choices = choices.push(choice("Hide more around it", Hide::Wider).style(look.row(false)).boxed());
            }
            choices = choices.push(choice("Done", Hide::Done).style(look.primary()).boxed());
        } else {
            choices = choices.push(choice("Cancel", Hide::Done).style(look.row(false)).boxed());
        }
        self.bar_over(look, words.boxed(), choices.boxed(), room)
    }

    /// Above the page while its engine does not answer.
    fn stuck_bar(&self, look: Look, engine: EngineKind) -> Element<'_, Message> {
        let words = column![
            text(format!("{} is not responding", engine.name())).size(13),
            text(AFTER_RESTART).size(12).color(look.muted),
        ]
        .spacing(3);
        self.bar_over(look, words.boxed(), stuck_choices(look, engine), 720.0)
    }

    /// Windows: in the page's place.
    fn stuck_page(&self, look: Look, engine: EngineKind) -> Element<'_, Message> {
        let body = column![
            text(format!("{} is not responding", engine.name())).size(20),
            text(AFTER_RESTART).size(13).color(look.muted),
            stuck_choices(look, engine),
        ]
        .spacing(14)
        .align_x(Alignment::Center);
        center(body).style(look.page()).boxed()
    }

    /// The buttons beside the words where the page is wider than `room`, else below them.
    fn bar_over<'a>(&self, look: Look, words: Element<'a, Message>, choices: Element<'a, Message>, room: f32) -> Element<'a, Message> {
        let bar = if self.page_size.0 > room {
            row![words, choices].spacing(14).align_y(Alignment::Center).boxed()
        } else {
            column![container(words).padding(Padding { top: 4.0, ..Padding::ZERO }), choices].spacing(6).align_x(Alignment::End).boxed()
        };
        let bar = container(bar).padding(Padding { top: 6.0, right: 8.0, bottom: 6.0, left: 14.0 }).style(look.popup());
        opaque(motion::drop_in(look, bar.boxed(), look.popup_radius())).boxed()
    }

    fn save_login_box<'a>(&self, look: Look, save: &'a SaveLogin) -> Element<'a, Message> {
        let site = address::site(&save.origin).unwrap_or_else(|| save.origin.clone());
        let title = if save.update { format!("Update the password for {site}?") } else { format!("Save the password for {site}?") };
        let name = if save.username.is_empty() { "(no name)".to_owned() } else { save.username.clone() };
        let choice = |label: &'static str, answer: Option<bool>| button(text(label).size(13)).padding(Padding { top: 6.0, right: 14.0, bottom: 6.0, left: 14.0 }).on_press(Message::SaveLogin(answer));
        let body = column![
            row![container(text(title).size(14)).width(Fill), icon_button(look, Icon::Close, 14.0).on_press(Message::SaveLogin(Some(false)))].align_y(Alignment::Center),
            row![icon(Icon::Key, look.muted, 14.0), text(name).size(13)].spacing(8).align_y(Alignment::Center),
            text(format!("Kept on this computer only, locked with {}.", passwords::KEYRING)).size(11).color(look.muted),
            row![choice("Never for this site", None).style(look.row(false)), space().width(Fill), choice("Not now", Some(false)).style(look.row(false)), choice(if save.update { "Update" } else { "Save" }, Some(true)).style(look.primary())].spacing(8),
        ]
        .spacing(10);
        popup_box(look, body, 380.0)
    }

    fn passwords_page(&self, look: Look) -> Element<'_, Message> {
        let query = self.passwords_query.to_lowercase();
        let all: Vec<_> = passwords::all().into_iter().filter(|l| query.is_empty() || l.origin.to_lowercase().contains(&query) || l.username.to_lowercase().contains(&query)).collect();
        let status: Element<'_, Message> = match passwords::status() {
            Ok(()) => text(format!("Kept on this computer only, encrypted. The key is in {}.", passwords::KEYRING)).size(12).color(look.muted).boxed(),
            Err(why) => text(format!("Passwords cannot be saved: {why}.")).size(12).color(look.danger).boxed(),
        };
        let search = text_input("Search passwords", &self.passwords_query).on_input(Message::PasswordsQuery).size(14).padding(10).style(look.input());
        let search = self.with_menu("search-passwords", &self.passwords_query, search, look);
        let mut list = column![].spacing(2);
        for l in &all {
            let shown = self.password_shown.as_ref().is_some_and(|(o, n)| *o == l.origin && *n == l.username);
            let secret = if shown { text(l.password.clone()).size(13).font(iced::Font::MONOSPACE) } else { text("••••••••••").size(13).color(look.muted) };
            let small = |label: &'static str, m: Message| button(text(label).size(12)).padding(Padding::from([4, 8])).style(look.row(false)).on_press(m);
            let site = address::site(&l.origin).unwrap_or_else(|| l.origin.clone());
            list = list.push(
                container(
                    row![
                        column![text(site).size(14), text(if l.username.is_empty() { "(no name)".to_owned() } else { l.username.clone() }).size(12).color(look.muted)].spacing(2).width(Length::FillPortion(3)),
                        container(secret).width(Length::FillPortion(2)),
                        small(if shown { "Hide" } else { "Show" }, Message::ShowPassword(l.origin.clone(), l.username.clone())),
                        small("Copy", Message::CopyPassword(l.origin.clone(), l.username.clone())),
                        small("Delete", Message::ForgetPassword(l.origin.clone(), l.username.clone())),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([8, 12]))
                .boxed(),
            );
        }
        if all.is_empty() {
            let none = if self.passwords_query.is_empty() { "No saved passwords yet. When you log in somewhere, the browser offers to save it." } else { "Nothing found." };
            list = list.push(text(none).size(13).color(look.muted).boxed());
        }
        column![text(Category::Passwords.name()).size(24), status, search, card(look, container(list).padding(8).width(Fill))].spacing(16).width(Fill.max(820)).boxed()
    }

    /// alert() and its like: clearly the page's words, not ours.
    fn page_dialog<'a>(&'a self, look: Look, tab: &Tab, dialog: &'a PageDialog) -> Element<'a, Message> {
        let site = tab.site().unwrap_or_else(|| "This page".into());
        if let DialogKind::Leave { reload } = dialog.kind {
            let (title, go) = match (tab.closes(), reload) {
                (true, _) => ("Close this tab?", "Close"),
                (_, true) => ("Load this page again?", "Reload"),
                _ => ("Leave this page?", "Leave"),
            };
            let choice = |label: &'static str, ok: bool| button(text(label).size(13)).padding(Padding::from([6, 16])).on_press(Message::DialogDone(dialog.id, ok));
            let body = column![
                text(title).size(16),
                text("What you changed on this page may not be saved.").size(13).color(look.muted),
                row![space().width(Fill), choice("Stay", false).style(look.row(false)), choice(go, true).style(look.primary())].spacing(8),
            ];
            return popup_box(look, body.spacing(12), 420.0);
        }
        if let DialogKind::Question { title, yes, no } = &dialog.kind {
            let choice = |label: &'a str, ok: bool| button(text(label).size(13)).padding(Padding::from([6, 16])).on_press(Message::DialogDone(dialog.id, ok));
            let refuse = (!no.is_empty()).then(|| choice(no, false).style(look.row(false)));
            let body = column![
                text(title).size(16),
                container(scrollable(text(&dialog.message).size(13))).height(iced::Shrink.max(300)),
                row![space().width(Fill), refuse, choice(yes, true).style(look.primary())].spacing(8),
            ];
            return popup_box(look, body.spacing(12), 420.0);
        }
        if let DialogKind::Login { site, name, safe, .. } = &dialog.kind {
            let field = |hint: &'static str, value: &'a str| text_input(hint, value).size(14).padding(8).style(look.input());
            let done = Message::DialogDone(dialog.id, true);
            let user = name.as_ref().map(|_| {
                let next = if dialog.secret.is_empty() { Message::DialogField(true) } else { done.clone() };
                self.with_menu(DIALOG, &dialog.text, field("Name", &dialog.text).on_input(Message::DialogText).on_submit(next), look)
            });
            let secret = field("Password", &dialog.secret).secure(true).on_input(Message::DialogSecret).on_submit(done.clone());
            let choice = |label: &'static str, message: Message| button(text(label).size(13)).padding(Padding::from([6, 16])).on_press(message);
            let open = (!safe).then(|| text("This connection is not encrypted: others on the network can read the password.").size(12).color(look.danger));
            let body = column![
                text(format!("Log in to {site}")).size(16),
                container(scrollable(text(&dialog.message).size(13).color(look.muted))).height(iced::Shrink.max(200)),
                open,
                user,
                self.with_menu(DIALOG_SECRET, &dialog.secret, secret, look),
                row![space().width(Fill), choice("Cancel", Message::DialogDone(dialog.id, false)).style(look.row(false)), choice("Log in", done).style(look.primary())].spacing(8),
            ];
            return popup_box(look, body.spacing(12), 420.0);
        }
        let mut body = column![
            text(format!("{site} says")).size(12).color(look.muted),
            container(scrollable(text(&dialog.message).size(14))).height(iced::Shrink.max(300)),
        ]
        .spacing(10);
        if matches!(dialog.kind, DialogKind::Prompt(_)) {
            let answer = text_input("", &dialog.text)
                .on_input(Message::DialogText)
                .on_submit(Message::DialogDone(dialog.id, true))
                .size(14)
                .padding(8)
                .style(look.input());
            body = body.push(self.with_menu(DIALOG, &dialog.text, answer, look));
        }
        let choice = |label: &'static str, ok: bool| {
            button(text(label).size(13)).padding(Padding { top: 6.0, right: 16.0, bottom: 6.0, left: 16.0 }).on_press(Message::DialogDone(dialog.id, ok))
        };
        let mut choices = row![space().width(Fill)].spacing(8);
        if dialog.kind != DialogKind::Alert {
            choices = choices.push(choice("Cancel", false).style(look.row(false)).boxed());
        }
        choices = choices.push(choice("OK", true).style(look.primary()).boxed());
        popup_box(look, body.push(choices.boxed()), 420.0)
    }

    /// Before a page opens that the user is asked about first.
    fn held_page<'a>(&self, look: Look, held: &Held) -> Element<'a, Message> {
        let site = address::site(&held.url).unwrap_or_default();
        let choice = |label: &'static str, yes: bool| button(text(label).size(13)).padding(10).on_press(Message::OpenHeld(yes));
        let (title, why) = if held.barred && blocker::follows(&held.url) {
            (format!("{site} is on a list of trackers"), "Links lead through it so that it learns who goes where.")
        } else if held.barred {
            (format!("{site} is on a list of harmful sites"), "It may be a scam, try to steal passwords, spread malware, or show nothing but ads.")
        } else {
            (format!("{site} has no encrypted connection"), "Others on the network could read what you do there, and change what you see.")
        };
        let body = column![
            text(title).size(20),
            text(why).size(13).color(look.muted),
            row![choice("Open anyway", true).style(look.row(false)), choice("Go back", false).style(look.primary())].spacing(8),
            text("\"Open anyway\" holds for this site until you close the browser.").size(11).color(look.muted),
        ]
        .spacing(14)
        .align_x(Alignment::Center);
        center(body).style(look.page()).boxed()
    }

    fn crashed_page<'a>(&self, look: Look, why: &'a str) -> Element<'a, Message> {
        let body = column![
            text("This page is not working").size(20),
            text(why).size(13).color(look.muted),
            button(text("Try again").size(13)).padding(10).style(look.primary()).on_press(Message::Reload),
        ]
        .spacing(14)
        .align_x(Alignment::Center);
        center(body).style(look.page()).boxed()
    }

    fn new_tab_page<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let s = &app.settings;
        let private = self.tab().private;
        let (width, height) = (self.size.width - if s.side_tabs { match s.side_rest() { SideRest::Hidden => 0.0, SideRest::Icons => settings::NARROW, SideRest::Open => s.side_width } } else { 0.0 }, self.size.height);
        let search = text_input(s.search.placeholder(), self.editing.as_deref().unwrap_or(""))
            .on_input(Message::AddressEdited)
            .on_submit(Message::AddressSubmitted)
            .size(17)
            .padding(Padding::from([16, 20]))
            .style(look.input_over());
        let search = self.with_menu(NEW_TAB_SEARCH, self.editing.as_deref().unwrap_or(""), search, look);
        let search = glass::if_glass(look, |look| if look.liquid { Glass::clear(look) } else { Glass::menu(look).raised(look, 0.3) }, 18.0, search);
        let offers = (self.editing.is_some() && !self.offers.is_empty()).then(|| self.offers_list(app, look, 640.0));

        if private {
            let note = column![
                icon(Icon::Mask, look.private, 44.0),
                text("Private tab").size(22),
                text("Nothing from this tab is kept after it closes.").size(13).color(look.muted),
            ]
            .spacing(8)
            .align_x(Alignment::Center);
            return center(column![note, search, offers.unwrap_or_else(|| space().boxed())].spacing(20).width(Fill.max(640)).align_x(Alignment::Center))
                .padding(Padding { top: 0.0, right: 24.0, bottom: 100.0, left: 24.0 })
                .boxed();
        }

        let picture = s.start_picture != StartPicture::None;
        let fresh = self.tab().is_fresh();
        let below = offers.unwrap_or_else(|| if s.start_sites { fade_in(self.tab(), 60, move |t| self.top_sites(look, picture, width, t)) } else { space().boxed() });
        let middle = column![search, below].spacing(22).width(Fill.max(640)).align_x(Alignment::Center);

        // Along the top: what was blocked, and the time. In the corner: buttons. Low windows have room for the
        // search alone.
        let around = fade_in(self.tab(), 0, move |t| {
            let look = look.faded(t);
            let mut top = row![].width(Fill);
            let blocked = places::blocked();
            if s.start_count && blocked > 0 {
                let words = if blocked == 1 { "tracker or ad blocked" } else { "trackers and ads blocked" };
                let number = text(thousands(blocked as usize)).size(34).color(if picture { look.text } else { look.accent });
                top = top.push(column![number, text(words).size(13).color(look.text)].spacing(2).boxed());
            }
            top = top.push(space().width(Fill).boxed());
            if s.start_clock {
                top = top.push(column![text(clock::time()).size(56).line_height(1.0).color(look.text), text(clock::date()).size(14).color(look.text)].spacing(6).align_x(Alignment::End).boxed());
            }
            // The mountains are dark at their foot in either theme.
            let foot = if s.start_picture == StartPicture::Mountains { Look::DARK.faded(t) } else { look };
            let mut corner = row![space().width(Fill)].spacing(6);
            if s.start_picture == StartPicture::Mountains {
                corner = corner.push(button(text("Another picture").size(12)).padding(Padding::from([6, 12])).style(foot.plain()).on_press(Message::NextPicture).boxed());
            }
            corner = corner.push(icon_button(foot, Icon::Settings, 15.0).on_press(Message::OpenSettings(Category::General)).boxed());
            if height > 560.0 { column![top, space().height(Fill), corner].boxed() } else { column![space().height(Fill), corner].boxed() }
        });
        let content = stack![
            container(around).padding(Padding { top: 28.0, right: 36.0, bottom: 14.0, left: 36.0 }).width(Fill).height(Fill),
            container(middle).padding(Padding { top: (height * 0.30).max(40.0), right: 24.0, bottom: 0.0, left: 24.0 }).center_x(Fill),
        ];
        if !picture {
            return content.boxed();
        }
        let radius = if look.glass && !self.fullscreen { PAGE_RADIUS } else { 0.0 };
        let show = move |picture: &image::Allocation| image(picture.handle().clone()).width(Fill).height(Fill).content_fit(iced::ContentFit::Cover).border_radius(radius);
        let colors = move || {
            let (number, dark) = app.mountains();
            let [sky, middle, far, near] = scene::colors(number, dark);
            let fill = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI)).add_stop(0.0, sky).add_stop(0.33, middle).add_stop(0.6, far).add_stop(1.0, near);
            container(space())
                .width(Fill)
                .height(Fill)
                .style(move |_| container::Style { background: Some(fill.into()), border: iced::Border::default().rounded(radius), ..Default::default() })
                .boxed()
        };
        let behind: Element<'_, Message> = match &app.scene {
            Some(ready) => {
                // Another one melts into the one before; in a new tab it settles, from a little closer.
                let melts = motion::on() && app.scene_since.elapsed() < Duration::from_millis(600);
                let whole = Duration::from_millis(if melts { 450 } else { 380 });
                let start = move || Animation::new(!(melts || fresh)).duration(whole).easing(Easing::EaseOutCubic);
                transition(true, start, move |a, now| {
                    let t = a.interpolate(0.0, 1.0, now);
                    let picture = show(ready).opacity(if melts { t } else { 1.0 }).scale(if fresh { 1.05 - 0.05 * t } else { 1.0 });
                    if !melts || t >= 1.0 {
                        // A window opened later has to load it first.
                        return stack![colors(), picture].boxed();
                    }
                    let before = app.scene_before.as_ref().map_or_else(colors, |b| show(b).boxed());
                    stack![before, picture].boxed()
                })
                .key((app.scene_since, self.tab().key()))
                .on_finish(Message::SceneShown)
                .boxed()
            }
            None => colors(),
        };
        let page = stack![behind, content];
        if look.liquid { glass::picture(page).boxed() } else { page.boxed() }
    }

    /// The most visited sites, as tiles.
    fn top_sites(&self, look: Look, picture: bool, width: f32, t: f32) -> Element<'_, Message> {
        let look = look.faded(t);
        const TILE: f32 = 78.0;
        let room = (((width - 80.0).min(8.0 * TILE)) / TILE).floor().max(1.0) as usize;
        let sites = places::top(room);
        if sites.is_empty() {
            return space().boxed();
        }
        let mut tiles = row![];
        for site in sites {
            // A white mark on white, or a black one on black, would not be seen.
            let mut plate = look;
            let mark: Element<'_, Message> = match places::mark(&site.url, 28.0 * self.scale) {
                Some((mark, bright)) => {
                    if bright > 0.85 && !look.dark {
                        plate = Look::DARK.faded(t);
                    } else if bright < 0.15 && look.dark {
                        plate = Look::LIGHT.faded(t);
                    }
                    image(mark).width(28).height(28).opacity(t).boxed()
                }
                None => text(site.host.chars().next().unwrap_or('•').to_uppercase().to_string()).size(20).color(look.text).boxed(),
            };
            let name = address::site_name(&site.host).to_owned();
            let tile = column![
                container(mark).center(50).style(plate.over(if picture { 0.9 } else { 1.0 }, 14.0)),
                text(name).size(11).color(look.text).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End),
            ]
            .spacing(7)
            .align_x(Alignment::Center)
            .width(Fill);
            let tile = button(tile).padding(Padding { top: 10.0, right: 2.0, bottom: 8.0, left: 2.0 }).width(TILE).style(look.plain()).on_press(Message::Navigate(site.url));
            let remove = container(icon_button(look, Icon::Close, 9.0).on_press(Message::HideTop(site.host))).align_right(Fill).padding(2);
            tiles = tiles.push(hover(tile, remove).boxed());
        }
        let panel = container(tiles).padding(6);
        match (picture, look.liquid) {
            (true, true) => glass::on(Glass::clear(look), 20.0, panel).opacity(t).boxed(),
            (true, false) => panel.style(look.over(0.55, 18.0)).boxed(),
            (false, _) => panel.boxed(),
        }
    }

    fn engine_popup<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let tab = self.tab();
        let site = tab.site().unwrap_or_default();
        let remembered = app.settings.site_engines.get(&site).copied();
        let mut list = column![text("Engine for this tab").size(12).color(look.muted)].spacing(4);
        for engine in EngineKind::ALL {
            let selected = engine == tab.engine;
            let dot = container(space().width(8).height(8)).style(move |_| container::Style {
                background: Some(look.engine(engine).into()),
                border: iced::Border::default().rounded(4),
                ..Default::default()
            });
            let check: Element<'_, Message> = if selected { icon(Icon::Check, look.accent, 14.0) } else { space().width(14).boxed() };
            let here = engine.available();
            let note = if here { engine.note() } else { "Not installed" };
            let label = column![text(engine.name()).size(14), text(note).size(11).color(look.muted)].spacing(1);
            list = list.push(
                button(row![dot, container(label).width(Fill), check].spacing(10).align_y(Alignment::Center))
                    .padding(Padding { top: 6.0, right: 8.0, bottom: 6.0, left: 8.0 })
                    .width(Fill)
                    .style(look.row(selected))
                    .on_press_maybe(here.then_some(Message::UseEngine(engine)))
                    .boxed(),
            );
        }
        let remember = labelled(look, remembered.is_some(), format!("Always use {} for {site}", tab.engine.name()), true, Message::RememberEngine);
        let default = text(format!("Other sites: {} (Settings)", app.settings.default_engine.name())).size(11).color(look.muted);
        popup_box(look, column![list, rule::horizontal(1), remember, default].spacing(10), 300.0)
    }

    /// A page's question, at the top of the page area.
    fn ask_box<'a>(&self, look: Look, ask: &'a Ask) -> Element<'a, Message> {
        if let Some(instead) = ask.instead {
            return self.instead_box(look, ask, instead);
        }
        let mut wishes = column![].spacing(4);
        for wish in &ask.wishes {
            wishes = wishes.push(row![text("•").size(13), text(wish.texts().1).size(13).width(Fill)].spacing(8).boxed());
        }
        let answer = |label: &'static str, answer: Answer| {
            button(text(label).size(13)).padding(Padding { top: 6.0, right: 14.0, bottom: 6.0, left: 14.0 }).on_press(Message::Answer(ask.id, answer))
        };
        // Screen sharing is asked for every time, and some answers Chromium does not keep.
        let keeps = !ask.wishes.iter().any(|w| matches!(w, Permission::ShareScreen | Permission::Files | Permission::Storage));
        let note = match (keeps, self.tab().private) {
            _ if ask.id == Ask::PROTECTED && !crate::chromium::protected::loaded() => "Then Nivium has to restart once. Change your answer under the lock in the address bar.",
            (true, false) => "Your answer is kept. Change it under the lock in the address bar.",
            (true, true) => "Your answer is forgotten when you close the browser. Change it under the lock in the address bar.",
            _ => "Only this time.",
        };
        let body = column![
            row![
                container(text(format!("{} wants to", ask.site)).size(14)).width(Fill),
                icon_button(look, Icon::Close, 14.0).on_press(Message::Answer(ask.id, Answer::NotNow)),
            ]
            .align_y(Alignment::Center),
            wishes,
            text(note).size(11).color(look.muted),
            row![space().width(Fill), answer("Block", Answer::Block).style(look.row(false)), answer("Allow", Answer::Allow).style(look.primary())].spacing(8),
        ]
        .spacing(10);
        popup_box(look, body, 340.0)
    }

    /// What the browser can do for a page whose engine cannot play protected media.
    fn instead_box<'a>(&self, look: Look, ask: &'a Ask, instead: Instead) -> Element<'a, Message> {
        let site = &ask.site;
        let (title, words, no, yes) = match instead {
            Instead::Gecko => ("This needs a Gecko tab", format!("{site} wants to play protected video or music. That does not work in {} tabs, but in Gecko tabs it does. The page loads again there.", self.tab().engine.name()), ("Not now", Answer::NotNow), "Switch to Gecko"),
            Instead::Restart => ("Widevine is ready", "Restart Nivium to play protected media in Chromium tabs. Your tabs come back, except private ones. A Gecko tab can play it right away.".into(), ("Switch to Gecko", Answer::Block), "Restart now"),
        };
        let answer = |label: &'static str, answer: Answer| {
            button(text(label).size(13)).padding(Padding { top: 6.0, right: 14.0, bottom: 6.0, left: 14.0 }).on_press(Message::Answer(ask.id, answer))
        };
        let mut body = column![
            row![container(text(title).size(14)).width(Fill), icon_button(look, Icon::Close, 14.0).on_press(Message::Answer(ask.id, Answer::NotNow))].align_y(Alignment::Center),
            text(words).size(13),
        ]
        .spacing(10);
        // Nothing of a private tab is kept.
        if instead == Instead::Gecko && !self.tab().private {
            body = body.push(labelled(look, self.tab().always_gecko, format!("Always open {site} in Gecko"), true, Message::AlwaysGecko));
        }
        let body = body.push(row![space().width(Fill), answer(no.0, no.1).style(look.row(false)), answer(yes, Answer::Allow).style(look.primary())].spacing(8).boxed());
        popup_box(look, body, 340.0)
    }

    fn site_popup(&self, look: Look) -> Element<'_, Message> {
        let tab = self.tab();
        let connection = tab.connection.as_deref().filter(|_| tab.url.starts_with("https://"));
        let title = if !address::is_secure(&tab.url) {
            text("Not secure: others on the network can read and change this page").size(14).color(look.danger)
        } else if let Some(problem) = connection.and_then(|c| c.problem.as_deref()) {
            text(problem).size(14).color(look.danger)
        } else if connection.is_some_and(|c| c.mixed) {
            text("Parts of this page are not encrypted: others on the network can read or change them").size(14).color(look.danger)
        } else if connection.is_some() {
            text("The connection to this site is encrypted").size(14)
        } else if tab.url.starts_with("https://") {
            // Nothing told by the engine: no page yet, an error, or Ladybird, which never says.
            text("This address only loads over an encrypted connection").size(14)
        } else {
            text("This page comes from your own computer").size(14)
        };
        let mut list = column![].spacing(6);
        for (permission, given) in &tab.permissions {
            list = list.push(
                row![
                    text(permission.texts().0).size(13).width(Fill),
                    text(if *given { "Allowed" } else { "Blocked" }).size(12).color(if *given { look.accent } else { look.muted }),
                    button(text("Ask again").size(12)).padding(4).style(look.row(false)).on_press(Message::ForgetPermission(*permission)),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .boxed(),
            );
        }
        if tab.permissions.is_empty() {
            list = list.push(text("It has no special permissions.").size(12).color(look.muted).boxed());
        }
        let certificate = connection.map(|c| self.certificate(look, c));
        let wide = self.certificate_details && certificate.is_some();
        popup_box(look, column![title, certificate, rule::horizontal(1), list].spacing(10), if wide { 460.0 } else { 320.0 })
    }

    /// Who the site is, and who says so.
    fn certificate(&self, look: Look, connection: &certificate::Connection) -> Element<'_, Message> {
        let fact = |label: &'static str, value: String| {
            row![text(label).size(12).color(look.muted).width(90), text(value).size(12).width(Fill).wrapping(text::Wrapping::WordOrGlyph)].spacing(8).boxed()
        };
        let Some(site) = connection.chain.first() else {
            return if connection.protocol.is_empty() { space().boxed() } else { fact("Encryption", connection.protocol.clone()) };
        };
        let when = match site.days_left {
            ..0 => format!("{} (expired)", site.until),
            0 => format!("{} (today)", site.until),
            1 => format!("{} (1 day left)", site.until),
            n => format!("{} ({n} days left)", site.until),
        };
        let mut facts = column![fact("Certificate", site.name.clone())].spacing(5);
        if let Some(organization) = &site.organization {
            facts = facts.push(fact("Belongs to", organization.clone()));
        }
        facts = facts.push(fact("Issued by", site.issuer.clone())).push(fact("Valid until", when));
        if self.certificate_details {
            let mut sites = site.sites.iter().take(12).cloned().collect::<Vec<_>>().join(", ");
            if site.sites.len() > 12 {
                sites += &format!(" and {} more", site.sites.len() - 12);
            }
            facts = facts
                .push(fact("Valid from", site.from.clone()))
                .push(fact("For", sites))
                .push(fact("Encryption", connection.protocol.clone()))
                .push(fact("Key", site.key.clone()))
                .push(fact("Serial", site.serial.clone()))
                .push(fact("SHA-256", site.fingerprint.clone()));
            for (i, above) in connection.chain.iter().skip(1).enumerate() {
                facts = facts.push(fact(if i == 0 { "Vouched by" } else { "" }, format!("{}, valid until {}", above.name, above.until)));
            }
        }
        let more = button(text(if self.certificate_details { "Less" } else { "Certificate details" }).size(12).color(look.accent)).padding(Padding::from([2, 0])).style(look.plain()).on_press(Message::CertificateDetails);
        facts.push(more.boxed()).boxed()
    }

    fn shield_popup<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let tab = self.tab();
        let site = tab.site().unwrap_or_default();
        let allowed = app.settings.trackers_allowed.contains(&site);
        let header = if !app.settings.block_trackers {
            text("Tracker blocking is off in Settings").size(14)
        } else if allowed {
            text(format!("Trackers allowed on {site}")).size(14)
        } else if !blocker::ready() {
            text("Nothing is blocked yet: the blocklists are still being downloaded").size(14)
        } else {
            text(match tab.blocked {
                0 => "No trackers found on this page".to_owned(),
                1 => "1 tracker blocked on this page".to_owned(),
                n => format!("{n} trackers blocked on this page"),
            })
            .size(14)
        };
        // Ads that wanted to open as pages of their own; a wrong guess is one click away.
        let mut closed = column![].spacing(4);
        for url in &tab.turned_away {
            let name = text(format!("Pop-up closed: {}", address::site(url).unwrap_or_default())).size(12).color(look.muted).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::Middle);
            let open = button(text("Open").size(12)).padding(Padding::from([3, 8])).style(look.row(false)).on_press(Message::OpenPopup(url.clone()));
            closed = closed.push(row![container(name).width(Fill), open].spacing(8).align_y(Alignment::Center).boxed());
        }
        let mut header = column![header.boxed()].spacing(8);
        if !tab.turned_away.is_empty() {
            header = header.push(closed.boxed());
        }
        let blocks = app.settings.block_trackers;
        // Never claim more than the tab's engine does: Ladybird's cookies are its own affair.
        let what = if tab.engine == EngineKind::Ladybird { "Block trackers on this site" } else { "Block trackers and foreign cookies on this site" };
        let trackers = labelled(look, blocks && !allowed, what.into(), blocks, |on| Message::AllowTrackers(!on));
        let mut switches = column![trackers].spacing(10);
        if tab.engine.resists_fingerprinting() {
            let s = &app.settings;
            switches = switches.push(
                labelled(look, s.resist_fingerprinting && !s.fingerprinting_allowed.contains(&site), "Protect from fingerprinting on this site".into(), s.resist_fingerprinting, |on| Message::AllowFingerprinting(!on)),
            );
        }
        let mut body = column![header, rule::horizontal(1), switches].spacing(10);
        let hidden = app.settings.hidden.get(&site).map_or(0, |h| parts::count(h));
        if tab.hides(&app.settings) {
            let hide = button(row![icon(Icon::Hide, look.text, 16.0), text("Hide something on this page").size(13)].spacing(10).align_y(Alignment::Center));
            let hide = hide.padding(Padding::from([7, 8])).width(Fill).style(look.row(false)).on_press(Message::Hide(Hide::Choose));
            body = body.push(rule::horizontal(1).boxed()).push(hide.boxed());
            if hidden > 0 {
                let words = text(if hidden == 1 { "You have hidden 1 part".to_owned() } else { format!("You have hidden {hidden} parts") }).size(12).color(look.muted);
                let show = button(text("Show again").size(12)).padding(Padding::from([3, 8])).style(look.row(false)).on_press(Message::ShowHidden(site));
                body = body.push(row![container(words).width(Fill), show].spacing(8).align_y(Alignment::Center).padding(Padding { left: 8.0, ..Padding::ZERO }).boxed());
            }
        }
        popup_box(look, body, 320.0)
    }

    fn downloads_popup<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let running = app.downloads.iter().filter(|d| d.state == State::Running).count();
        let title = if app.quit_asked && running > 0 {
            text(match running {
                1 => "A download is still running. Close again to stop it.".to_owned(),
                n => format!("{n} downloads are still running. Close again to stop them."),
            })
            .size(14)
            .color(look.danger)
        } else {
            text(if app.downloads.is_empty() { "No downloads yet" } else { "Downloads" }).size(14)
        };
        let clear: Element<'_, Message> = if app.downloads.len() > running {
            button(text("Clear list").size(12).color(look.muted)).padding(4).style(look.plain()).on_press(Message::ClearDownloads).boxed()
        } else {
            space().boxed()
        };
        let mut list = column![].spacing(2);
        for d in &app.downloads {
            let name = text(d.name()).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::Middle);
            let status = text(d.status()).size(11).color(if matches!(d.state, State::Failed(_)) { look.danger } else { look.muted });
            let mut about = column![name, status].spacing(2);
            if let (State::Running, Some(total)) = (&d.state, d.total) {
                about = about.push(progress(look, (d.received.min(total) * 1000 / total.max(1)) as u16));
            }
            let action: Element<'_, Message> = match d.state {
                State::Running => icon_button(look, Icon::Close, 14.0).on_press(Message::CancelDownload(d.id)).boxed(),
                State::Done => icon_button(look, Icon::Folder, 16.0).on_press(Message::ShowDownload(d.id)).boxed(),
                _ => space().boxed(),
            };
            let open = button(container(about).width(Fill))
                .padding(Padding { top: 6.0, right: 8.0, bottom: 6.0, left: 8.0 })
                .width(Fill)
                .style(look.row(false))
                .on_press_maybe((d.state == State::Done).then_some(Message::OpenDownload(d.id)));
            list = list.push(row![open, action].spacing(4).align_y(Alignment::Center).boxed());
        }
        let list = container(scrollable(list).spacing(4)).height(iced::Shrink.max(420));
        popup_box(look, column![row![container(title).width(Fill), clear].align_y(Alignment::Center), list].spacing(8), 360.0)
    }

    fn menu<'a>(&'a self, app: &'a Shared, look: Look) -> Element<'a, Message> {
        let item = |label: &'static str, keys: &'static str, message: Message| {
            button(row![text(label).size(13).width(Fill), text(keys_here(keys)).size(12).color(look.muted)].align_y(Alignment::Center))
                .padding(Padding { top: 7.0, right: 10.0, bottom: 7.0, left: 10.0 })
                .width(Fill)
                .style(look.row(false))
                .on_press(message)
        };
        // Only what this tab's engine can do.
        let here = self.tab().engine;
        let zoom = self.tab().zoom;
        let zoom_row = row![
            text("Zoom").size(13).width(Fill),
            button(text("−").size(14)).padding(Padding::from([2, 10])).style(look.plain()).on_press(Message::ZoomBy(-0.1)),
            button(text(format!("{:.0}%", zoom * 100.0)).size(12)).padding(Padding::from([2, 6])).style(look.plain()).on_press(Message::ZoomReset),
            button(text("+").size(14)).padding(Padding::from([2, 10])).style(look.plain()).on_press(Message::ZoomBy(0.1)),
        ]
        .align_y(Alignment::Center)
        .padding(Padding { top: 0.0, right: 4.0, bottom: 0.0, left: 10.0 });
        popup_box(
            look,
            column![
                app.update.as_ref().map(|u| {
                    let label = match app.updating {
                        Some(Updating::Getting(done)) => format!("Getting {}: {:.0}%", u.version, done * 100.0),
                        Some(Updating::Ready) => format!("Restart to use {}", u.version),
                        _ => format!("Update to {}", u.version),
                    };
                    let label = text(label).size(13).color(look.accent).width(Fill);
                    button(label).padding(Padding { top: 7.0, right: 10.0, bottom: 7.0, left: 10.0 }).width(Fill).style(look.row(false)).on_press(Message::ShowUpdate(true))
                }),
                item("New tab", "Ctrl+T", Message::NewTab { private: false }),
                item("New window", "Ctrl+N", Message::NewWindow),
                item("New private tab", "Ctrl+Shift+P", Message::NewTab { private: true }),
                item("Reopen closed tab", "Ctrl+Shift+T", Message::ReopenTab),
                rule::horizontal(1),
                item("Downloads", "Ctrl+J", Message::Toggle(Popup::Downloads)),
                here.finds().then(|| item("Find in page", "Ctrl+F", Message::FindOpen)),
                item("Full screen", "F11", Message::ToggleFullscreen),
                here.prints().then(|| item("Print", "Ctrl+P", Message::Print)),
                here.saves().then(|| item("Save page", "Ctrl+S", Message::SavePage)),
                item("Page source", "Ctrl+U", Message::ViewSource),
                here.has_tools().then(|| item("Developer tools", "F12", Message::DevTools)),
                zoom_row,
                item("History", if cfg!(target_os = "macos") { "Ctrl+Y" } else { "Ctrl+H" }, Message::OpenSettings(Category::History)),
                item("Bookmarks", "Ctrl+Shift+O", Message::OpenSettings(Category::Bookmarks)),
                item("Passwords", "", Message::OpenSettings(Category::Passwords)),
                sync::view().others.iter().any(|(_, c)| !c.windows.is_empty()).then(|| item("Tabs of other computers", "", Message::OpenSettings(Category::Sync))),
                item("Extensions", "", if self.extensions_here().0 == EngineKind::Gecko { Message::OpenSettings(Category::Extensions) } else { Message::OpenNew(EXTENSIONS) }),
                rule::horizontal(1),
                item("Settings", "Ctrl+,", Message::OpenSettings(Category::General)),
                item("Quit", "Ctrl+Q", Message::Quit),
            ]
            .spacing(2),
            260.0,
        )
    }

    fn find_bar(&self, look: Look) -> Element<'_, Message> {
        let Some(find) = &self.find else { return space().boxed() };
        let count = if find.query.is_empty() {
            String::new()
        } else if find.matches == 0 {
            "No matches".into()
        } else {
            format!("{} of {}", find.active, find.matches)
        };
        let query = text_input("Find in page", &find.query)
            .on_input(Message::FindEdited)
            .on_submit(Message::FindNext(true))
            .size(13)
            .padding(7)
            .width(220)
            .style(look.input());
        let bar = row![
            self.with_menu(FIND, &find.query, query, look),
            text(count).size(12).color(look.muted).width(72),
            icon_button(look, Icon::Up, 15.0).on_press(Message::FindNext(false)),
            icon_button(look, Icon::Down, 15.0).on_press(Message::FindNext(true)),
            icon_button(look, Icon::Close, 14.0).on_press(Message::FindClose),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        opaque(motion::drop_in(look, container(bar).padding(8).style(look.popup()).boxed(), look.popup_radius())).boxed()
    }

    /// The settings: a column of categories, and the chosen one's content, or what the search found.
    fn settings_page<'a>(&'a self, app: &'a Shared, look: Look, category: Category) -> Element<'a, Message> {
        let narrow = self.size.width < NARROW_SETTINGS;
        // Narrow, there is no room for the search field.
        let query = if narrow { "" } else { self.settings_query.trim() };
        let mut side = column![].spacing(2);
        if !narrow {
            let search = text_input("Search settings", &self.settings_query).on_input(Message::SettingsQuery).size(13).padding(8).style(look.input());
            let search = self.with_menu("search-settings", &self.settings_query, search, look);
            side = side.push(container(search).padding(Padding { bottom: 10.0, ..Padding::ZERO }).boxed());
        }
        for c in Category::ALL {
            let chosen = c == category && query.is_empty();
            let mark = icon(c.icon(), look.text, 16.0);
            let entry = if narrow { mark } else { row![mark, text(c.name()).size(13)].spacing(10).align_y(Alignment::Center).boxed() };
            side = side.push(button(entry).padding(Padding::from([8, 12])).width(Fill).style(look.row(chosen)).on_press(Message::OpenSettings(c)).boxed());
        }
        let side = container(side).width(if narrow { 56 } else { 220 }).padding(Padding { top: if look.glass { 8.0 } else { 32.0 }, right: 8.0, bottom: 8.0, left: 8.0 });
        let side = if look.glass { glass::on(Glass::smoke(look), PAGE_RADIUS, side.height(Fill)).boxed() } else { side.boxed() };
        let (content, key) = if query.is_empty() { (self.category(app, look, category), category as u64 + 1) } else { (self.found(app, look, query), 0) };
        let content = scrollable(container(content).center_x(Fill).padding(32)).id(SETTINGS).width(Fill).height(Fill).boxed();
        let fresh = self.settings_switched.is_some_and(|t| t.elapsed() < Duration::from_millis(350));
        row![side, (!look.glass).then(|| rule::vertical(1)), motion::rise(look, content, key, fresh)].boxed()
    }

    /// A category's content, under its name.
    fn category<'a>(&'a self, app: &'a Shared, look: Look, category: Category) -> Element<'a, Message> {
        match category {
            Category::Filters => self.filters_page(app, look),
            Category::Passwords => self.passwords_page(look),
            Category::Bookmarks => self.bookmarks_page(look),
            Category::History => self.history_page(app, look),
            _ => {
                let mut content = column![text(category.name()).size(24)].spacing(24).width(Fill.max(720));
                for (title, parts) in self.groups(app, look, category) {
                    content = content.push(section(look, title.map(|t| text(t).size(15).boxed()), column(parts.into_iter().map(Part::element)).spacing(14), 16));
                }
                content.boxed()
            }
        }
    }

    /// The lines of every category that have all the query's words, under their category's name, which opens it.
    fn found<'a>(&'a self, app: &'a Shared, look: Look, query: &str) -> Element<'a, Message> {
        let query = query.to_lowercase();
        let has = |words: &str| {
            let words = words.to_lowercase();
            query.split_whitespace().all(|w| words.contains(w))
        };
        let mut content = column![].spacing(24).width(Fill.max(720));
        let mut any = false;
        for c in Category::ALL {
            let (parts, padding, spacing) = match c {
                Category::Filters => (self.filter_parts(app, look, ""), 8, 2),
                _ => (self.groups(app, look, c).into_iter().flat_map(|(_, parts)| parts).collect(), 16, 14),
            };
            let lines: Vec<_> = parts.into_iter().filter_map(|p| if let Part::Line(words, line) = p { has(&words).then_some(line) } else { None }).collect();
            if lines.is_empty() && !has(c.name()) {
                continue;
            }
            any = true;
            let name = button(text(c.name()).size(15)).padding(0).style(look.plain()).on_press(Message::OpenSettings(c));
            content = if lines.is_empty() { content.push(name.boxed()) } else { content.push(section(look, Some(name.boxed()), column(lines).spacing(spacing), padding)) };
        }
        if !any {
            content = content.push(text("Nothing found").size(13).color(look.muted).boxed());
        }
        content.boxed()
    }

    /// The settings of a category made of them, in groups (with a title or not). Others have none.
    fn groups<'a>(&'a self, app: &'a Shared, look: Look, category: Category) -> Vec<(Option<&'static str>, Vec<Part<'a>>)> {
        let s = &app.settings;
        match category {
            Category::General => {
                let note = self.default_note.clone().unwrap_or_else(|| "Opens web links from other programs.".into());
                let start = vec![
                    setting(look, "Default browser", note, button(text("Make default").size(13)).padding(Padding::from([6, 12])).style(look.row(false)).on_press(Message::MakeDefault).boxed()),
                    setting(look, "Bring tabs back", "The tabs open when the browser closed, or crashed, come back when it starts. Never private tabs, and not with \"Clear data on exit\".",
                        motion::switch(look, s.restore_tabs).on_toggle(|on| Message::Set(SettingChange::RestoreTabs(on))).boxed()),
                    setting(look, "Put unused tabs to sleep", "Tabs you have not looked at for this long give their memory back, sooner when the computer runs short of it. They load again when you open them. Pinned tabs, Ladybird tabs, and pages that play sound, use the camera or hold something you typed, stay awake.",
                        pick_list(Some(Sleep(s.sleep_after)), Sleep::choices(s.sleep_after), Sleep::to_string).on_select(|c| Message::Set(SettingChange::SleepAfter(c.0))).text_size(13).style(look.list()).menu_style(look.list_menu()).boxed()),
                ];
                let mut groups = vec![(None, start)];
                groups.push((Some("Updates"), self.update_lines(app, look)));
                if !app.imports.is_empty() {
                    let lines = app.imports.iter().map(|i| {
                        let control = match i.state {
                            ImportState::Running => text("Importing...").size(13).color(look.muted).boxed(),
                            _ => button(text("Import").size(13)).padding(Padding::from([6, 12])).style(look.row(false)).on_press(Message::Import(i.profile.id.clone())).boxed(),
                        };
                        let hint = if let ImportState::Done(note) = &i.state { note.clone() } else { i.profile.counts.to_string() };
                        setting(look, i.profile.name.clone(), hint, control)
                    });
                    groups.push((Some("Import"), lines.collect()));
                }
                groups.push((Some("Search"), vec![
                    setting(look, "Search engine", "Used when the address bar gets words instead of an address.",
                        pick_list(Some(s.search), SearchEngine::ALL, SearchEngine::to_string).on_select(|e| Message::Set(SettingChange::Search(e))).text_size(13).style(look.list()).menu_style(look.list_menu()).boxed()),
                    setting(look, "Search suggestions", "Your search engine suggests searches while you type. It then hears everything typed in the address bar.",
                        motion::switch(look, s.search_suggestions).on_toggle(|on| Message::Set(SettingChange::SearchSuggestions(on))).boxed()),
                ]));
                groups
            }
            Category::Engines => {
                let mut rules = column![].spacing(6);
                if s.site_engines.is_empty() {
                    rules = rules.push(text("No site rules yet. Pick an engine for a site from the address bar.").size(12).color(look.muted).boxed());
                }
                for (site, engine) in &s.site_engines {
                    let site_name = site.clone();
                    rules = rules.push(
                        row![
                            text(site.clone()).size(13).width(Fill),
                            pick_list(Some(*engine), EngineKind::ALL, EngineKind::to_string)
                                .on_select(move |e| Message::Set(SettingChange::SiteEngine(site_name.clone(), e)))
                                .text_size(13).style(look.list()).menu_style(look.list_menu()),
                            icon_button(look, Icon::Close, 13.0).on_press(Message::ForgetSite(site.clone())),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .boxed(),
                    );
                }
                vec![(None, vec![
                    setting(look, "Default engine", "Used for every site without a rule of its own.",
                        pick_list(Some(s.default_engine), EngineKind::ALL.into_iter().filter(|e| e.available()).collect::<Vec<_>>(), EngineKind::to_string)
                            .on_select(|e| Message::Set(SettingChange::DefaultEngine(e)))
                            .text_size(13).style(look.list()).menu_style(look.list_menu())
                            .boxed()),
                    Part::Other(rule::horizontal(1).boxed()),
                    Part::Other(text("Site rules").size(13).color(look.muted).boxed()),
                    Part::Other(rules.boxed()),
                ])]
            }
            Category::Extensions => self.extension_groups(app, look),
            Category::Privacy => {
                let mut lines = vec![
                    setting(look, "Block trackers", "And most ads, which track too. Lists: EasyList, EasyPrivacy, uBlock Origin's and those for your language.",
                        motion::switch(look, s.block_trackers).on_toggle(|on| Message::Set(SettingChange::BlockTrackers(on))).boxed()),
                    setting(look, "Filter lists", "Cookie notices, YouTube Shorts, newsletters, other languages and more.",
                        button(text("Choose").size(13)).padding(Padding::from([6, 12])).style(look.row(false)).on_press(Message::OpenSettings(Category::Filters)).boxed()),
                    setting(look, "Block cookies from other sites", "They follow you from site to site. Some logins need them: allow them per site with the shield.",
                        motion::switch(look, s.block_foreign_cookies).on_toggle(|on| Message::Set(SettingChange::ForeignCookies(on))).boxed()),
                    setting(look, "HTTPS only", "Encrypted connections, except on your own network. Asks before opening a site that has none.",
                        motion::switch(look, s.https_only).on_toggle(|on| Message::Set(SettingChange::HttpsOnly(on))).boxed()),
                ];
                if EngineKind::ALL.iter().any(|e| e.available() && e.resists_fingerprinting()) {
                    lines.push(setting(look, "Protect from fingerprinting", "Sites recognize a computer by its graphics, sound and fonts. Each gets slightly different values, new ones each time the browser starts. If a site misbehaves, switch it off there with the shield.",
                        motion::switch(look, s.resist_fingerprinting).on_toggle(|on| Message::Set(SettingChange::ResistFingerprinting(on))).boxed()));
                }
                if EngineKind::Gecko.available() {
                    let plays = if cfg!(target_os = "linux") { "Lets you play films and music from Netflix, Spotify and others in Chromium and Gecko tabs." } else { "Lets you play films and music from Netflix, Spotify and others in Gecko tabs. Other tabs offer to switch." };
                    lines.push(setting(look, "Protected media", format!("{plays} Each site asks. They need Widevine, a closed program by Google, which is downloaded the first time you say yes. Switching this off deletes it."),
                        motion::switch(look, s.drm == Drm::Ask).on_toggle(|on| Message::Set(SettingChange::Drm(on))).boxed()));
                }
                lines.push(setting(look, "Clear data on exit", "Cookies, logins, history, cache and permission answers go when you close the browser.",
                    motion::switch(look, s.clear_on_exit).on_toggle(|on| Message::Set(SettingChange::ClearOnExit(on))).boxed()));
                vec![(None, lines)]
            }
            Category::Appearance => vec![
                (None, vec![
                    setting(look, "Theme", "",
                        pick_list(Some(s.theme), ThemeChoice::ALL, ThemeChoice::to_string).on_select(|t| Message::Set(SettingChange::Theme(t))).text_size(13).style(look.list()).menu_style(look.list_menu()).boxed()),
                    setting(look, "Websites", "Light or dark, for sites that offer both.",
                        pick_list(Some(s.website_theme), WebsiteTheme::ALL, WebsiteTheme::to_string).on_select(|t| Message::Set(SettingChange::WebsiteTheme(t))).text_size(13).style(look.list()).menu_style(look.list_menu()).boxed()),
                    setting(look, "Tabs on the side", "A column on the left. Drag its edge to make it wider, or narrow down to icons.",
                        motion::switch(look, s.side_tabs).on_toggle(|on| Message::Set(SettingChange::SideTabs(on))).boxed()),
                    setting(look, "Side tabs at rest", "With tabs on the side. Only icons: they open when the pointer is on them. Hidden: nothing is there until the pointer is at the window's left edge.",
                        pick_list(Some(s.side_rest()), SideRest::ALL, SideRest::to_string).on_select(|r| Message::Set(SettingChange::SideRest(r))).text_size(13).style(look.list()).menu_style(look.list_menu()).boxed()),
                    setting(look, "Glass", "Over a soft background, made from the start page's picture. True glass is clear, bends what is behind it and moves like a liquid. Frosted glass is smoked and still.",
                        pick_list(Some(s.glass_choice()), GlassChoice::ALL, GlassChoice::to_string).on_select(|g| Message::Set(SettingChange::Glass(g))).text_size(13).style(look.list()).menu_style(look.list_menu()).boxed()),
                    setting(look, "Bookmarks bar", keys_here("Under the toolbar. Ctrl+Shift+B shows or hides it."),
                        pick_list(Some(s.bookmarks_bar), settings::BookmarksBar::ALL, settings::BookmarksBar::to_string).on_select(|b| Message::Set(SettingChange::BookmarksBar(b))).text_size(13).style(look.list()).menu_style(look.list_menu()).boxed()),
                    setting(look, "Compact", "A lower tab strip.",
                        motion::switch(look, s.compact).on_toggle(|on| Message::Set(SettingChange::Compact(on))).boxed()),
                    setting(look, "Animations", "Small movements in tabs, menus and pages. Nothing waits for them. Also off when your desktop asks for less motion.",
                        motion::switch(look, s.animations).on_toggle(|on| Message::Set(SettingChange::Animations(on))).boxed()),
                ]),
                (Some("Start page"), vec![
                    setting(look, "Picture", "The mountains are drawn by the browser itself; nothing is downloaded.",
                        pick_list(Some(s.start_picture), StartPicture::ALL, StartPicture::to_string).on_select(|p| Message::Set(SettingChange::StartPicture(p))).text_size(13).style(look.list()).menu_style(look.list_menu()).boxed()),
                    setting(look, "Most visited sites", "From your history, which never leaves this computer.",
                        motion::switch(look, s.start_sites).on_toggle(|on| Message::Set(SettingChange::StartSites(on))).boxed()),
                    setting(look, "Clock", "",
                        motion::switch(look, s.start_clock).on_toggle(|on| Message::Set(SettingChange::StartClock(on))).boxed()),
                    setting(look, "Number of blocked trackers and ads", "Clearing the history sets it to zero.",
                        motion::switch(look, s.start_count).on_toggle(|on| Message::Set(SettingChange::StartCount(on))).boxed()),
                ]),
            ],
            Category::Sync => self.sync_groups(app, look),
            Category::Filters | Category::Passwords | Category::Bookmarks | Category::History => vec![],
        }
    }
}

impl Browser {
    /// The running version, whether to check for newer ones, and a newer one if it is out.
    fn update_lines<'a>(&'a self, app: &'a Shared, look: Look) -> Vec<Part<'a>> {
        let mut lines = vec![
            setting(look, format!("Version {}", crate::updates::VERSION), "", space().boxed()),
            setting(look, "Check for updates", "Once a day, the browser asks GitHub whether a newer version is out. GitHub sees your address, nothing else.",
                motion::switch(look, app.settings.check_updates).on_toggle(|on| Message::Set(SettingChange::CheckUpdates(on))).boxed()),
        ];
        if let Some(u) = &app.update {
            let offer = update_offer(app, u);
            let command = offer.command;
            lines.push(setting(look, update_title(app, u), offer.text.clone(), offer.buttons(look, false)));
            if let Some(command) = command {
                lines.push(Part::Other(self.update_command(look, command)));
            }
        }
        lines
    }

    /// The message about a newer version, on the page's corner below the menu button.
    fn update_box<'a>(&'a self, app: &'a Shared, look: Look) -> Option<Element<'a, Message>> {
        let u = app.update.as_ref().filter(|_| self.update_open)?;
        let offer = update_offer(app, u);
        let done = if let Some(Updating::Getting(done)) = app.updating { Some(done) } else { None };
        let body = column![
            row![container(text(update_title(app, u)).size(14)).width(Fill), icon_button(look, Icon::Close, 14.0).on_press(Message::ShowUpdate(false))].align_y(Alignment::Center),
            text(offer.text.clone()).size(12).color(look.muted),
            offer.command.map(|c| self.update_command(look, c)),
            done.map(|d| motion::progress(Some(d), look.accent, 0).boxed()),
            offer.buttons(look, true),
        ]
        .spacing(10);
        // Below the search on the page, which has the same corner.
        let top = if self.find.is_some() { 70.0 } else { 12.0 };
        Some(container(popup_box(look, body, 400.0)).align_right(Fill).padding(Padding { top, right: 12.0, bottom: 12.0, left: 12.0 }).boxed())
    }

    fn update_command<'a>(&self, look: Look, command: &'static str) -> Element<'a, Message> {
        let copy = button(text(if self.update_copied { "Copied" } else { "Copy" }).size(12)).padding(Padding::from([4, 8])).style(look.row(false)).on_press(Message::CopyUpdateCommand(command));
        container(row![text(command).size(12).font(iced::Font::MONOSPACE).width(Fill), copy].spacing(8).align_y(Alignment::Center)).padding(8).style(look.card()).boxed()
    }
}

/// How this copy gets a newer version: in words, with a command for a terminal, with buttons (the last one is the
/// one to press, if it says so).
struct UpdateOffer {
    text: String,
    command: Option<&'static str>,
    buttons: Vec<(&'static str, Message)>,
    main: bool,
}

fn update_title(app: &Shared, u: &Release) -> String {
    format!("{} {} is {}", crate::NAME, u.version, if app.updating == Some(Updating::Ready) { "ready" } else { "out" })
}

fn update_offer(app: &Shared, u: &Release) -> UpdateOffer {
    let new = ("What's new", Message::OpenRelease(u.page.clone()));
    let later = ("Not now", Message::PutOffUpdate);
    let (text, command, buttons, main) = match (installed(), &app.updating) {
        (Installed::AppImage(_), Some(Updating::Getting(done))) => (format!("Downloading: {:.0}%. You can go on browsing.", done * 100.0), None, vec![("Cancel", Message::StopUpdate)], false),
        (Installed::AppImage(_), Some(Updating::Ready)) => ("The next time you open the browser, it is the new version.".into(), None, vec![("Restart now", Message::Restart)], true),
        (Installed::AppImage(_), Some(Updating::Failed(why))) => ((*why).into(), None, vec![new, later, ("Try again", Message::GetUpdate)], true),
        (Installed::AppImage(_), None) => {
            let size = u.size.map(|s| format!(" {} MB", s / 1_000_000)).unwrap_or_default();
            (format!("Downloads{size} while you go on browsing. The next time you open the browser, it is the new version."), None, vec![new, later, ("Update", Message::GetUpdate)], true)
        }
        (Installed::Elsewhere, _) => {
            let file = u.file.clone().unwrap_or_else(|| u.page.clone());
            ("The browser may not change the file it runs from. Download the new one and put it in its place.".into(), None, vec![new, later, ("Download", Message::OpenRelease(file))], true)
        }
        #[cfg(not(target_os = "linux"))]
        (Installed::App, _) => {
            let file = u.file.clone().unwrap_or_else(|| u.page.clone());
            let how = if cfg!(windows) { "Download it and open it: it takes the place of this version, and your tabs come back." } else { "Download it, close the browser and drag the new one to Applications." };
            (how.into(), None, vec![new, later, ("Download", Message::OpenRelease(file))], true)
        }
        (Installed::Package(command), _) => ("It comes with your system's updates. To have it now, run this in a terminal, then restart the browser:".into(), Some(*command), vec![new, later], false),
        (Installed::Loose, _) => ("Run this in a terminal, then restart the browser. Later versions come with your system's updates:".into(), Some(INSTALL), vec![new, later], false),
        (Installed::Source, _) => ("Its source and what changed are on its page.".into(), None, vec![new, later], false),
    };
    UpdateOffer { text, command, buttons, main }
}

impl UpdateOffer {
    /// `wide`: over the whole width, the main one at its end. "Cancel" is at the other: "Restart now" takes its place
    /// at any moment, and must not be under a pointer that was about to press it.
    fn buttons<'a>(self, look: Look, wide: bool) -> Element<'a, Message> {
        let last = self.buttons.len() - 1;
        let mut line = row![].spacing(8);
        for (i, (label, message)) in self.buttons.into_iter().enumerate() {
            if wide && (i == 1 || last == 0 && self.main) {
                line = line.push(space().width(Fill).boxed());
            }
            let label = button(text(label).size(13)).padding(Padding::from([6, 14])).on_press(message);
            line = line.push(if self.main && i == last { label.style(look.primary()).boxed() } else { label.style(look.row(false)).boxed() });
        }
        line.boxed()
    }
}

/// Narrower windows show the settings' categories by their icons only.
const NARROW_SETTINGS: f32 = 900.0;

/// A piece of a settings category.
pub enum Part<'a> {
    /// A line the settings' search finds, by these words (its label and hint).
    Line(String, Element<'a, Message>),
    /// Headings and the like: only in the category itself.
    Other(Element<'a, Message>),
}

impl<'a> Part<'a> {
    fn element(self) -> Element<'a, Message> {
        match self {
            Part::Line(_, element) | Part::Other(element) => element,
        }
    }
}

/// A settings line, found by its label and hint.
pub fn setting<'a>(look: Look, label: impl Into<String>, hint: impl Into<String>, control: Element<'a, Message>) -> Part<'a> {
    let (label, hint) = (label.into(), hint.into());
    Part::Line(format!("{label} {hint}"), line_owned(look, label, hint, control))
}

/// What settings and lists lie on.
fn card<'a, W: Widget<Message> + 'a>(look: Look, content: iced::widget::Container<'a, W>) -> Element<'a, Message> {
    if look.liquid { glass::on(Glass::card(look), 18.0, content.style(look.page())).boxed() } else { content.style(look.card()).boxed() }
}

/// Settings in a card, with a heading above it or not.
fn section<'a>(look: Look, heading: Option<Element<'a, Message>>, body: iced::widget::Column<Element<'a, Message>>, padding: u16) -> Element<'a, Message> {
    column![heading, card(look, container(body).padding(padding).width(Fill))].spacing(8).boxed()
}

/// What a new tab shows besides its search field, fading in (0 to 1) after some milliseconds.
fn fade_in<'a>(tab: &Tab, after: u64, build: impl Fn(f32) -> Element<'a, Message> + 'a) -> Element<'a, Message> {
    let fresh = tab.is_fresh();
    let start = move || Animation::new(!fresh).duration(Duration::from_millis(260)).delay(Duration::from_millis(after)).easing(Easing::EaseOutCubic);
    transition(true, start, move |a, now| build(a.interpolate(0.0, 1.0, now))).key(tab.key()).boxed()
}

pub fn icon<'a>(icon: Icon, color: iced::Color, size: f32) -> Element<'a, Message> {
    svg(icon.handle()).width(size).height(size).style(Look::icon(color)).boxed()
}

fn extension_icon<'a>(look: Look, which: Option<&ExtensionIcon>, size: f32, lit: bool) -> Element<'a, Message> {
    let opacity = if lit { 1.0 } else { 0.4_f32 };
    match which {
        Some(ExtensionIcon::Png(png)) => image(png.clone()).width(size).height(size).opacity(opacity).boxed(),
        Some(ExtensionIcon::File(path)) if path.extension().is_some_and(|e| e == "svg") => svg(svg::Handle::from_path(path)).width(size).height(size).opacity(opacity).boxed(),
        Some(ExtensionIcon::File(path)) => image(path.clone()).width(size).height(size).opacity(opacity).boxed(),
        None => icon(Icon::Puzzle, look.muted, size),
    }
}

/// A category that is a list with a search of its own.
pub fn library<'a>(browser: &'a Browser, look: Look, title: &'static str, placeholder: &'static str, note: &'static str, query: &'a str, list: iced::widget::Column<Element<'a, Message>>, extra: Option<Element<'a, Message>>) -> Element<'a, Message> {
    let search = text_input(placeholder, query).on_input(Message::PlacesQuery).size(14).padding(10).style(look.input());
    let search = browser.with_menu("search-places", query, search, look);
    let head = row![column![text(title).size(24), text(note).size(12).color(look.muted)].spacing(4).width(Fill)].push(extra.unwrap_or_else(|| space().boxed())).align_y(Alignment::Center);
    column![head, search, card(look, container(list).padding(8).width(Fill))].spacing(16).width(Fill.max(820)).boxed()
}

/// One page in a list: opens on a click, with a button that takes it out.
fn place_line<'a>(look: Look, title: &str, url: &str, remove: (Message, Message)) -> Element<'a, Message> {
    let title = if title.is_empty() { address::display(url) } else { title.to_owned() };
    let open = button(row![text(title).size(13).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End).width(Length::FillPortion(3)), text(address::display(url)).size(12).color(look.muted).wrapping(text::Wrapping::None).ellipsis(text::Ellipsis::End).width(Length::FillPortion(2))].spacing(12))
        .padding(Padding::from([6, 8]))
        .width(Fill)
        .style(look.row(false))
        .on_press(remove.0);
    row![open, icon_button(look, Icon::Close, 12.0).on_press(remove.1)].spacing(4).align_y(Alignment::Center).boxed()
}

/// Shortcuts named in a text, with the signs of this system: on a Mac, Ctrl's part is Command's.
pub fn keys_here(text: &str) -> String {
    if cfg!(target_os = "macos") { text.replace("Ctrl+Shift+", "⇧⌘").replace("Ctrl+", "⌘") } else { text.into() }
}

/// "12,345"
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let groups: Vec<&str> = (0..digits.len()).rev().step_by(3).map(|end| &digits[end.saturating_sub(2)..=end]).collect();
    groups.into_iter().rev().collect::<Vec<_>>().join(",")
}

/// A day as people say it.
pub fn days_ago(when: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
    // Days by the local calendar would need the time zone; whole days back from now are near enough.
    match now.saturating_sub(when) / 86_400 {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        n @ 2..=6 => format!("{n} days ago"),
        n @ 7..=13 => if n == 7 { "A week ago".into() } else { "Over a week ago".into() },
        n if n < 60 => format!("{} weeks ago", n / 7),
        n => format!("{} months ago", n / 30),
    }
}

/// A tab: selects on a press (and may be dragged from there), closes on a middle click, has a menu.
fn tab_area<'a>(look: Look, tab: &Tab, active: bool, content: Element<'a, Message>, width: Length, height: Length, left: f32) -> Element<'a, Message> {
    // The active one's background is drawn by the strip: it glides from tab to tab.
    let color = if active { look.text } else { look.muted };
    let body = container(content)
        .padding(Padding { top: 6.0, right: 6.0, bottom: 6.0, left })
        .width(width)
        .height(height)
        .align_y(Alignment::Center)
        .style(move |_| container::Style { text_color: Some(color), ..Default::default() });
    mouse_area(body)
        .on_press(Message::TabPress(tab.id))
        .on_middle_press(Message::CloseTab(tab.id))
        .on_right_press(Message::TabMenu(tab.id))
        .boxed()
}

/// A switch with its words next to it, which work it, too.
fn labelled<'a>(look: Look, on: bool, label: String, works: bool, change: impl Fn(bool) -> Message + 'a) -> Element<'a, Message> {
    let words = text(label).size(13).color(if works { look.text } else { look.muted });
    let switch = motion::switch(look, on);
    let line = if works {
        let pressed = change(!on);
        row![switch.on_toggle(change), mouse_area(words).on_press(pressed)]
    } else {
        row![switch, words]
    };
    line.spacing(10).align_y(Alignment::Center).boxed()
}

/// A settings line: its label, a few words on it, and its control at the right.
fn line_owned<'a>(look: Look, label: impl text::IntoFragment<'a>, hint: String, control: Element<'a, Message>) -> Element<'a, Message> {
    row![column![text(label).size(14), text(hint).size(12).color(look.muted)].spacing(2).width(Fill), control].spacing(16).align_y(Alignment::Center).boxed()
}

fn icon_button<'a>(look: Look, which: Icon, size: f32) -> button::Button<'a, Message> {
    button(container(icon(which, look.text, size)).center(size + 12.0).boxed())
        .padding(0)
        .style(look.plain())
}

fn window_button<'a>(look: Look, which: Icon, message: Message, close: bool) -> Element<'a, Message> {
    button(container(icon(which, look.text, 14.0)).center_x(40).center_y(28))
        .padding(0)
        .style(if close { Box::new(look.close()) as Box<dyn Fn(&_, _) -> _> } else { Box::new(look.plain()) })
        .on_press(message)
        .boxed()
}

fn popup_box<'a>(look: Look, content: impl Widget<Message> + 'a, width: f32) -> Element<'a, Message> {
    // A click on its background is not one on the page beneath.
    opaque(motion::drop_in(look, container(content).padding(12).width(width).style(look.popup()).boxed(), look.popup_radius())).boxed()
}

const AFTER_RESTART: &str = "After a restart its tabs load again, without what you typed in them.";

/// What to do about an engine that does not answer.
fn stuck_choices<'a>(look: Look, engine: EngineKind) -> Element<'a, Message> {
    let choice = |label: String, message| button(text(label).size(13).wrapping(text::Wrapping::None)).padding(Padding::from([6, 12])).on_press(message);
    row![choice("Wait".into(), Message::WaitForEngine).style(look.row(false)), choice(format!("Restart {}", engine.name()), Message::RestartEngine).style(look.primary())].spacing(10).boxed()
}

/// Room at the top left for the window buttons macOS draws itself.
const NATIVE_BUTTONS: f32 = if cfg!(target_os = "macos") { 72.0 } else { 0.0 };

/// A part of the window that works as its title bar.
fn title_grip<'a>(width: Length, height: Length) -> Element<'a, Message> {
    mouse_area(space().width(width).height(height))
        .on_press(Message::GripPress)
        .on_release(Message::GripRelease)
        .on_move(Message::GripMove)
        .on_exit(Message::GripLeave)
        .on_double_click(Message::ToggleMaximize)
        .boxed()
}

/// Thin areas along the window's edges that resize it (the window has no system frame).
fn resize_edges<'a>() -> Element<'a, Message> {
    use window::Direction as D;
    const E: f32 = 5.0;
    let edge = |w: Length, h: Length, d: D, cursor: mouse::Interaction| -> Element<'a, Message> {
        mouse_area(space().width(w).height(h)).on_press(Message::DragResize(d)).interaction(cursor).boxed()
    };
    let corner = |d: D, cursor| edge(Length::Fixed(E * 2.0), Length::Fixed(E * 2.0), d, cursor);
    column![
        row![
            corner(D::NorthWest, mouse::Interaction::ResizingDiagonallyDown),
            edge(Fill, Length::Fixed(E), D::North, mouse::Interaction::ResizingVertically),
            corner(D::NorthEast, mouse::Interaction::ResizingDiagonallyUp),
        ],
        row![
            edge(Length::Fixed(E), Fill, D::West, mouse::Interaction::ResizingHorizontally),
            space().width(Fill),
            edge(Length::Fixed(E), Fill, D::East, mouse::Interaction::ResizingHorizontally),
        ]
        .height(Fill),
        row![
            corner(D::SouthWest, mouse::Interaction::ResizingDiagonallyUp),
            edge(Fill, Length::Fixed(E), D::South, mouse::Interaction::ResizingVertically),
            corner(D::SouthEast, mouse::Interaction::ResizingDiagonallyDown),
        ],
    ]
    .boxed()
}

/// How far something is, in thousandths, as a thin bar.
fn progress<'a>(look: Look, permille: u16) -> Element<'a, Message> {
    row![
        container(space()).width(Length::FillPortion(permille.max(1))).height(3).style(look.bar(look.accent)),
        container(space()).width(Length::FillPortion(1000 - permille.min(999))).height(3).style(look.bar(look.muted.scale_alpha(0.3))),
    ]
    .boxed()
}
