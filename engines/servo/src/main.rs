//! Servo, as a helper of the browser (see ../../protocol.rs): every view is a window in the
//! browser's own compositor, which passes its frames on to the desktop as they are.
//!
//! usage: browser-servo DATA_DIR|--private LISTS_DIR TEMP_DIR UPLOADS_DIR

#[path = "../../../ui/src/blocker.rs"]
#[allow(dead_code)]
mod blocker;
#[path = "../../protocol.rs"]
mod protocol;
#[path = "../../../ui/src/site.rs"]
mod site;

#[cfg_attr(target_os = "macos", path = "confine_mac.rs")]
mod confine;
mod keys;
#[cfg(target_os = "macos")]
mod mac;
mod view;

use embedder_traits::user_contents::UserStyleSheet;
use net_traits::privacy::{self, Privacy};
use protocol::{FromHelper, ToHelper};
use servo::{EventLoopWaker, Opts, PrefValue, Servo, ServoBuilder, Theme, UserContentManager, WebResourceLoad};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, Write};
use std::os::fd::FromRawFd;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use view::View;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

/// To the browser. Not through `println!`: see `claim_output`.
static BROWSER: OnceLock<Mutex<File>> = OnceLock::new();

/// Servo prints to standard output, also what pages log. That must never reach the browser, where it
/// could pass for a message of ours: so we keep the pipe to ourselves and turn the rest to the log.
fn claim_output() {
    // SAFETY: plain calls on our own standard streams, before any other thread runs.
    let pipe = unsafe {
        let pipe = libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 3);
        assert!(pipe >= 0 && libc::dup2(2, 1) == 1, "no standard output");
        File::from_raw_fd(pipe)
    };
    let _ = BROWSER.set(Mutex::new(pipe));
}

fn main() {
    claim_output();
    let mut args = std::env::args_os().skip(1);
    let (Some(data), Some(lists), Some(temp), Some(uploads)) = (args.next(), args.next(), args.next(), args.next()) else {
        eprintln!("This is a part of the browser, which starts it by itself.");
        std::process::exit(2);
    };
    let data = (data != "--private").then(|| PathBuf::from(data));
    let [lists, temp, uploads] = [lists, temp, uploads].map(PathBuf::from);
    let own: Vec<_> = data.iter().chain([&temp]).map(PathBuf::as_path).collect();
    if let Err(e) = confine::confine(&own, &[&lists, &uploads]) {
        // Not without: the browser shows this as the reason.
        eprintln!("servo: cannot be confined: {e}");
        std::process::exit(3);
    }
    rustls::crypto::aws_lc_rs::default_provider().install_default().expect("no other TLS provider");

    let mut events = EventLoop::<Wake>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        // Not in the Dock, no menu, and it never takes the keyboard.
        events.with_activation_policy(ActivationPolicy::Accessory).with_default_menu(false).with_activate_ignoring_other_apps(false);
    }
    let events = events.build().expect("the desktop");
    let proxy = events.create_proxy();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            match serde_json::from_str(&line) {
                Ok(message) => {
                    if proxy.send_event(Wake::Message(message)).is_err() {
                        return;
                    }
                }
                Err(e) => eprintln!("servo: not understood ({e}): {line}"),
            }
        }
        // The browser has gone.
        let _ = proxy.send_event(Wake::Quit);
    });

    let opts = Opts { temporary_storage: data.is_none(), config_dir: data, ..Default::default() };
    let servo = ServoBuilder::default().opts(opts).event_loop_waker(Box::new(Waker(events.create_proxy()))).build();
    let style = Rc::new(UserContentManager::new(&servo));
    style.add_stylesheet(Rc::new(UserStyleSheet::new(LIGHT.into(), url::Url::parse("about:style").unwrap())));
    let mut helper = Helper { shared: Rc::new(Shared { servo, style, clipboard: RefCell::default(), theme: Cell::new(Theme::Light), https_only: Cell::new(true) }), lists, lists_from: vec![], views: HashMap::new(), windows: HashMap::new(), #[cfg(target_os = "macos")] places: HashMap::new(), privacy: Privacy::default() };
    if let Err(e) = events.run_app(&mut helper) {
        eprintln!("servo: {e}");
    }
    // Pages first, then Servo, which saves cookies and the like as it goes.
    helper.views.drain().for_each(|(_, view)| view.close());
}

pub fn tell(message: FromHelper) {
    if let (Some(browser), Ok(line)) = (BROWSER.get(), serde_json::to_string(&message)) {
        // Fails only when the browser has gone, which standard input tells, too.
        let _ = browser.lock().unwrap().write_all(format!("{line}\n").as_bytes());
    }
}

enum Wake {
    Servo,
    Message(ToHelper),
    Quit,
}

struct Waker(EventLoopProxy<Wake>);

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(Waker(self.0.clone()))
    }

    fn wake(&self) {
        let _ = self.0.send_event(Wake::Servo);
    }
}

/// In a dark theme Servo gives every page light text that does not say it is not made for that, and its background stays
/// white. So for Servo pages are light, unless they bring dark colours of their own.
const LIGHT: &str = ":root { color-scheme: light !important }";

pub struct Shared {
    pub servo: Servo,
    /// For every page (`LIGHT`).
    pub style: Rc<UserContentManager>,
    pub clipboard: RefCell<String>,
    pub theme: Cell<Theme>,
    pub https_only: Cell<bool>,
}

impl Shared {
    /// Before a page loads. Servo turns every http address into https when told to, also those of
    /// the local network, where https is rarely there: not while going to such a page.
    pub fn heading_for(&self, url: &url::Url) {
        let secure = self.https_only.get() && !site::is_local(url.as_str());
        self.servo.set_preference("network_enforce_tls_enabled", PrefValue::Bool(secure));
    }
}

struct Helper {
    shared: Rc<Shared>,
    lists: PathBuf,
    /// When the blocklists on disk were written that are in use.
    lists_from: Vec<std::time::SystemTime>,
    views: HashMap<u64, Rc<View>>,
    windows: HashMap<WindowId, u64>,
    /// Where the browser wants the pages.
    #[cfg(target_os = "macos")]
    places: HashMap<u64, (winit::dpi::PhysicalSize<u32>, f64, [f64; 2])>,
    privacy: Privacy,
}

impl Helper {
    fn handle(&mut self, events: &ActiveEventLoop, message: ToHelper) {
        match message {
            ToHelper::Quit => events.exit(),
            ToHelper::Open(_) => {}
            ToHelper::Navigate(id, url) => {
                let Ok(url) = url::Url::parse(&url) else { return };
                self.fresh_lists();
                self.shared.heading_for(&url);
                if let Some(view) = self.views.get(&id) {
                    return view.page().load(url);
                }
                match View::new(id, url, events, self.shared.clone()) {
                    Ok(view) => {
                        self.windows.insert(view.window.id(), id);
                        #[cfg(target_os = "macos")]
                        if let Some((size, scale, at)) = self.places.get(&id) {
                            view.place(*size, *scale, *at);
                        }
                        self.views.insert(id, view);
                    }
                    Err(e) => tell(FromHelper::Crashed(id, e)),
                }
            }
            ToHelper::Back(id) => self.with(id, |v| drop(v.page().go_back(1))),
            ToHelper::Forward(id) => self.with(id, |v| drop(v.page().go_forward(1))),
            ToHelper::Reload(id) => self.with(id, |v| v.page().reload()),
            ToHelper::Zoom(id, zoom) => self.with(id, |v| v.page().set_page_zoom(zoom)),
            ToHelper::Visible(id, on) => self.with(id, |v| v.show(on)),
            ToHelper::Close(id) => {
                #[cfg(target_os = "macos")]
                self.places.remove(&id);
                if let Some(view) = self.views.remove(&id) {
                    self.windows.remove(&view.window.id());
                    view.close();
                }
            }
            ToHelper::Clipboard(text) => *self.shared.clipboard.borrow_mut() = text,
            ToHelper::Dark(dark) => {
                self.shared.theme.set(if dark { Theme::Dark } else { Theme::Light });
                self.views.values().for_each(|v| v.page().notify_theme_change(self.shared.theme.get()));
            }
            ToHelper::HttpsOnly(on) => {
                self.shared.https_only.set(on);
                self.shared.servo.set_preference("network_enforce_tls_enabled", PrefValue::Bool(on));
            }
            ToHelper::Trackers { on, allowed } => blocker::configure(on, &allowed),
            ToHelper::ForeignCookies { block, allowed } => {
                self.privacy.block_foreign = block;
                self.privacy.foreign_allowed = allowed;
                privacy::configure(self.privacy.clone());
            }
            ToHelper::Fingerprinting { resist, allowed } => {
                self.privacy.resist_fingerprinting = resist;
                self.privacy.fingerprinting_allowed = allowed;
                privacy::configure(self.privacy.clone());
            }
            ToHelper::Picked { view, id, item } => self.with(view, |v| v.picked(id, item)),
            ToHelper::Answered { view, id, text } => self.with(view, |v| v.answered(id, text)),
            ToHelper::Files { view, id, paths } => self.with(view, |v| v.files(id, paths)),
            #[cfg(target_os = "macos")]
            ToHelper::Place { view, width, height, scale, at } => {
                self.places.insert(view, (winit::dpi::PhysicalSize::new(width, height), scale, at));
                self.with(view, |v| v.place(winit::dpi::PhysicalSize::new(width, height), scale, at));
            }
            #[cfg(target_os = "macos")]
            ToHelper::Input { view, input } => self.with(view, |v| v.take(input)),
            #[cfg(not(target_os = "macos"))]
            ToHelper::Place { .. } | ToHelper::Input { .. } => {}
            // Its pages start none: the browser has nothing of Servo's to cancel.
            ToHelper::CancelDownload(_) => {}
            // Not asked of this helper.
            ToHelper::Page { .. } | ToHelper::ReloadFresh(_) | ToHelper::Stop(_) | ToHelper::Mute(..) | ToHelper::ExitFullscreen(_) | ToHelper::Find { .. } | ToHelper::StopFind(_) => {}
            ToHelper::Window(..) | ToHelper::Extension(..) | ToHelper::Dismiss(_) | ToHelper::Manage { .. } => {}
        }
    }

    /// The browser renews the blocklists from time to time.
    fn fresh_lists(&mut self) {
        let files = std::fs::read_dir(&self.lists).into_iter().flatten().flatten();
        let mut from: Vec<_> = files.filter_map(|f| f.metadata().ok()?.modified().ok()).collect();
        from.sort();
        if from != self.lists_from {
            blocker::reload(&self.lists);
            self.lists_from = from;
        }
    }

    fn with(&self, id: u64, f: impl FnOnce(&View)) {
        if let Some(view) = self.views.get(&id) {
            f(view);
        }
    }
}

impl ApplicationHandler<Wake> for Helper {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn user_event(&mut self, events: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Servo => {}
            Wake::Message(message) => self.handle(events, message),
            Wake::Quit => return events.exit(),
        }
        self.shared.servo.spin_event_loop();
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let next = self.views.values().filter_map(|v| v.wait_until()).min();
        events.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn window_event(&mut self, _: &ActiveEventLoop, window: WindowId, event: WindowEvent) {
        if let Some(view) = self.windows.get(&window).and_then(|id| self.views.get(id)) {
            view.event(event);
        }
        self.shared.servo.spin_event_loop();
    }
}

/// Blocks a request if it is for a tracker; tells whom it blocked.
pub fn block(load: WebResourceLoad, page: &str) -> Option<String> {
    let request = load.request();
    if request.is_for_main_frame {
        return None;
    }
    let url = request.url.as_str().to_owned();
    let source = request.referrer_url.as_ref().map_or(page, |u| u.as_str()).to_owned();
    let kind = view::kind(&request.destination);
    if blocker::check(&url, page, &source, kind, request.method.as_str()) != blocker::Verdict::Block {
        return None;
    }
    let response = servo::WebResourceResponse::new(request.url.clone().into_url());
    load.intercept(response).cancel();
    site::site(&url)
}
