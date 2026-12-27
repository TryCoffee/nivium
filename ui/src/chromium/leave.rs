//! Closing pages. A page that closes is sent to an empty one first, out of sight. So Chromium asks it
//! whether it has unsaved changes, and what pages send at the very end (a draft, for one) gets out:
//! CEF aborts the requests of a page that is simply shut.

use super::*;
use crate::engine::DialogKind;
use std::time::Instant;

const EMPTY: &str = "about:blank";
/// How long the empty page stays, for the last requests of the one before.
const LINGER: Duration = Duration::from_secs(3);

/// The page objects to being left, and Chromium waits for what the user says.
pub struct Question {
    id: u64,
    view: ViewId,
    callback: JsdialogCallback,
}

/// A page whose tab is gone.
pub struct Parting {
    browser: Browser,
    /// Since when it is empty.
    empty: Option<Instant>,
}

/// Whether the page may object to being left. Only our own CEF can tell. On CEF's UI thread.
fn may_ask(browser: &Browser) -> bool {
    type MayAsk = extern "C" fn(libc::c_int) -> libc::c_int;
    // SAFETY: the function has this signature.
    static FUNCTION: std::sync::LazyLock<Option<MayAsk>> =
        std::sync::LazyLock::new(|| own(c"cef_page_may_ask").map(|f| unsafe { std::mem::transmute::<*mut libc::c_void, MayAsk>(f) }));
    FUNCTION.is_some_and(|f| f(browser.identifier()) == 1)
}

pub fn shut(browser: Browser) {
    on_ui(move || {
        if let Some(host) = browser.host() {
            host.close_browser(1);
        }
    });
}

fn go_empty(browser: &Browser) {
    if let Some(frame) = browser.main_frame() {
        frame.load_url(Some(&EMPTY.into()));
    }
}

impl Shared {
    /// The user's answer: leave the page, or stay.
    pub fn answer_question(self: &Arc<Self>, view: ViewId, id: u64, leave: bool) {
        // First of all: from here on no time limit may take it for a page that does not respond.
        let closes = self.views.lock().unwrap().get_mut(&view).is_some_and(|v| v.leaving.take().is_some());
        let question = {
            let mut questions = self.questions.lock().unwrap();
            let Some(i) = questions.iter().position(|q| q.id == id) else { return };
            questions.remove(i)
        };
        let shared = self.clone();
        on_ui(move || {
            if leave && closes {
                shared.wait_empty(view);
            }
            question.callback.cont(leave as _, None);
            if !leave {
                // The address bar already showed where it would have gone.
                let browser = shared.views.lock().unwrap().get(&view).and_then(|v| v.browser.clone());
                // If its window was given the keyboard while the question was open, the page never heard of it.
                #[cfg(target_os = "linux")]
                if let Some(c) = super::get() {
                    c.compositor.send(super::compositor::ToCompositor::Refocus(view));
                }
                shared.still_here(view, browser);
            }
        });
    }

    /// Its questions need no answer any more.
    pub fn drop_questions(&self, view: ViewId) {
        let gone: Vec<Question> = self.questions.lock().unwrap().extract_if(.., |q| q.view == view).collect();
        for q in gone {
            self.send(view, Event::Gone(q.id));
        }
    }

    /// A page begins in the main frame: the empty one we wait for? On CEF's UI thread.
    pub fn page_begins(&self, view: ViewId, browser: &Browser, url: &str) {
        if url != EMPTY {
            return;
        }
        if let Some(p) = self.parting.lock().unwrap().iter_mut().find(|p| p.browser.identifier() == browser.identifier()) {
            p.empty.get_or_insert_with(Instant::now);
            return;
        }
        if !self.owns(view, browser) {
            return;
        }
        let mut views = self.views.lock().unwrap();
        if let Some(v) = views.get_mut(&view).filter(|v| v.leaving.is_some() && !v.empty) {
            v.empty = true;
            drop(views);
            self.send(view, Event::Closed);
        }
    }

    /// The page is on its way to the empty one. If it does not respond any more, it is not waited for.
    fn wait_empty(self: &Arc<Self>, view: ViewId) {
        let since = Instant::now();
        if let Some(v) = self.views.lock().unwrap().get_mut(&view) {
            v.leaving = Some(since);
        }
        let shared = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            let asking = shared.questions.lock().unwrap().iter().any(|q| q.view == view);
            // This attempt, not one begun after the user had stayed.
            let stuck = shared.views.lock().unwrap().get(&view).is_some_and(|v| v.leaving == Some(since) && !v.empty);
            if stuck && !asking {
                shared.send(view, Event::Closed);
            }
        });
    }

    pub fn is_parting(&self, browser: &Browser) -> bool {
        self.parting.lock().unwrap().iter().any(|p| p.browser.identifier() == browser.identifier())
    }

    /// Shuts a page whose tab is gone, after it has had time to finish.
    pub fn part(self: &Arc<Self>, browser: Browser, empty: bool) {
        self.parting.lock().unwrap().push(Parting { browser: browser.clone(), empty: empty.then(Instant::now) });
        if !empty {
            go_empty(&browser);
        }
        let shared = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(LINGER);
            shared.parting.lock().unwrap().retain(|p| p.browser.identifier() != browser.identifier());
            shut(browser);
        });
    }

    /// When the browser closes: the same, for all pages and in less time.
    pub fn part_all(&self) {
        let start = Instant::now();
        let busy = |p: &Parting| p.empty.is_none_or(|e| e.elapsed() < Duration::from_millis(300));
        super::wait(Duration::from_millis(1200).saturating_sub(start.elapsed()), || !self.parting.lock().unwrap().iter().any(busy));
        for p in self.parting.lock().unwrap().drain(..) {
            shut(p.browser);
        }
    }
}

impl Chromium {
    /// Closes a page unless it objects; then the user is asked. [`Event::Closed`] when it has gone.
    pub(super) fn ask_close(&self, view: ViewId) {
        let browser = {
            let views = self.shared.views.lock().unwrap();
            let Some(v) = views.get(&view) else { return };
            v.browser.clone().filter(|_| v.shown)
        };
        let Some(browser) = browser else { return self.shared.send(view, Event::Closed) };
        self.shared.wait_empty(view);
        go_empty(&browser);
    }

    /// Which pages may object to being closed, with those of the `others`: the answer is [`Event::WouldAsk`].
    pub fn who_asks(&self, others: Vec<ViewId>) {
        if !is_up() {
            return self.shared.send(ViewId(0), Event::WouldAsk(others));
        }
        let shared = self.shared.clone();
        on_ui(move || {
            let pages: Vec<_> = shared.views.lock().unwrap().iter().filter(|(_, v)| !v.closing).filter_map(|(id, v)| Some((*id, v.browser.clone()?))).collect();
            shared.send(ViewId(0), Event::WouldAsk(pages.into_iter().filter(|(_, b)| may_ask(b)).map(|(id, _)| id).chain(others).collect()));
        });
    }
}

wrap_jsdialog_handler! {
    pub struct PageQuestions {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl JsdialogHandler {
        fn on_before_unload_dialog(&self, browser: Option<&mut Browser>, _message_text: Option<&CefString>, is_reload: ::std::os::raw::c_int, callback: Option<&mut JsdialogCallback>) -> ::std::os::raw::c_int {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let (Some(browser), Some(callback)) = (browser, callback) else { return 0 };
            // Its tab is gone: nobody is asked any more.
            let closing = self.shared.views.lock().unwrap().get(&self.view).is_none_or(|v| v.closing);
            if closing || !self.shared.owns(self.view, browser) {
                callback.cont(1, None);
            } else {
                let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.shared.questions.lock().unwrap().push(Question { id, view: self.view, callback: callback.clone() });
                self.shared.send(self.view, Event::Dialog { id, kind: DialogKind::Leave { reload: is_reload == 1 }, message: String::new() });
            }
            1
        }

        fn on_reset_dialog_state(&self, browser: Option<&mut Browser>) {
            if browser.is_some_and(|b| self.shared.owns(self.view, b)) {
                self.shared.drop_questions(self.view);
            }
        }
    }
}
