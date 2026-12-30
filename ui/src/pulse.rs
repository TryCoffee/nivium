//! Notices when an engine in a process of its own has stopped answering: its pages stay as they are then, whatever the user
//! does. The browser says so above the page and offers to end the engine (`view::stuck_bar`). A page that is busy does not
//! count: its engine still answers.
//!
//! The engine is asked every few seconds, but only while a page of it is on screen: otherwise this does not even wake up.

use crate::engine::{Event, ViewId};
use iced::futures::channel::mpsc::UnboundedSender;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(4);
/// For so many rounds it may leave a question open. Not a time: the computer may have been asleep meanwhile.
const PATIENCE: u32 = 3;
/// Before its first answer, as it may take long to start, and when the user wants to wait.
const MORE: u32 = 15;

/// Ends with what it belongs to.
pub struct Pulse(Arc<Inner>);

struct Inner {
    state: Mutex<State>,
    changed: Condvar,
    stuck: AtomicBool,
    /// It was stuck, and has not answered since, also if the user would rather wait.
    silent: AtomicBool,
    events: UnboundedSender<(ViewId, Event)>,
}

struct State {
    /// Its pages on screen.
    shown: HashSet<ViewId>,
    /// It has been asked, and has not answered.
    asked: bool,
    left: u32,
    over: bool,
}

impl Pulse {
    /// `ask`: asks the engine for a sign of life; then somebody calls [`Beat::answered`].
    pub fn start(events: UnboundedSender<(ViewId, Event)>, ask: impl Fn() + Send + 'static) -> Self {
        Self::every(EVERY, events, ask)
    }

    fn every(time: Duration, events: UnboundedSender<(ViewId, Event)>, ask: impl Fn() + Send + 'static) -> Self {
        let state = State { shown: HashSet::new(), asked: false, left: MORE, over: false };
        let inner = Arc::new(Inner { state: Mutex::new(state), changed: Condvar::new(), stuck: AtomicBool::new(false), silent: AtomicBool::new(false), events });
        let its = inner.clone();
        if let Err(e) = std::thread::Builder::new().name("pulse".into()).spawn(move || its.watch(time, ask)) {
            eprintln!("nobody will notice an engine that hangs: {e}");
        }
        Self(inner)
    }

    /// For whoever hears its answers.
    pub fn beat(&self) -> Beat {
        Beat(self.0.clone())
    }

    pub fn is_stuck(&self) -> bool {
        self.0.stuck.load(Relaxed)
    }

    #[cfg(windows)]
    pub fn is_silent(&self) -> bool {
        self.0.silent.load(Relaxed)
    }

    /// Whether this page of its is on screen.
    pub fn shows(&self, view: ViewId, on: bool) {
        let mut state = self.0.state.lock().unwrap();
        if on { state.shown.insert(view) } else { state.shown.remove(&view) };
        self.0.changed.notify_all();
    }

    /// The user would rather wait: not a word for a minute.
    pub fn wait(&self) {
        self.0.state.lock().unwrap().left = MORE;
        self.0.turn(false);
    }
}

impl Drop for Pulse {
    fn drop(&mut self) {
        self.0.end();
    }
}

pub struct Beat(Arc<Inner>);

impl Beat {
    pub fn answered(&self) {
        let mut state = self.0.state.lock().unwrap();
        (state.asked, state.left) = (false, PATIENCE);
        drop(state);
        if self.0.silent.swap(false, Relaxed) {
            self.0.stuck.store(false, Relaxed);
            self.0.tell();
        }
    }

    /// It has ended: that is noticed by itself.
    pub fn over(&self) {
        self.0.end();
        self.0.turn(false);
    }
}

impl Inner {
    fn end(&self) {
        self.state.lock().unwrap().over = true;
        self.changed.notify_all();
    }

    fn watch(&self, time: Duration, ask: impl Fn()) {
        let mut state = self.state.lock().unwrap();
        loop {
            state = self.changed.wait_while(state, |s| s.shown.is_empty() && !s.over).unwrap();
            if !state.over && !std::mem::replace(&mut state.asked, true) {
                // Whoever is asked may hold what others hold while they wait for `state`.
                drop(state);
                ask();
                state = self.state.lock().unwrap();
            }
            state = self.changed.wait_timeout_while(state, time, |s| !s.over).unwrap().0;
            if state.over {
                return;
            }
            if state.asked && state.left > 0 {
                state.left -= 1;
                if state.left == 0 {
                    self.silent.store(true, Relaxed);
                    self.turn(true);
                }
            }
        }
    }

    fn turn(&self, stuck: bool) {
        if self.stuck.swap(stuck, Relaxed) != stuck {
            self.tell();
        }
    }

    fn tell(&self) {
        let _ = self.events.unbounded_send((ViewId(0), Event::Stuck));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::channel::mpsc::unbounded;
    use std::sync::atomic::AtomicU32;

    const ROUND: Duration = Duration::from_millis(20);

    fn rounds(n: u32) {
        std::thread::sleep(ROUND * n);
    }

    /// Waits for it, but not forever: other tests may take the processor.
    fn soon(what: impl Fn() -> bool) -> bool {
        (0..500).any(|_| what() || { std::thread::sleep(Duration::from_millis(10)); false })
    }

    #[test]
    fn only_an_engine_on_screen_that_does_not_answer_is_stuck() {
        let (events, mut news) = unbounded();
        let (asked, alive) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(true)));
        let beat: Arc<Mutex<Option<Beat>>> = Arc::default();
        let pulse = Pulse::every(ROUND, events, {
            let (asked, alive, beat) = (asked.clone(), alive.clone(), beat.clone());
            move || {
                asked.fetch_add(1, Relaxed);
                if alive.load(Relaxed) && let Some(beat) = &*beat.lock().unwrap() {
                    beat.answered();
                }
            }
        });
        *beat.lock().unwrap() = Some(pulse.beat());
        // Nothing of it is on screen: it is left alone.
        rounds(10);
        assert_eq!(asked.load(Relaxed), 0);
        pulse.shows(ViewId(1), true);
        assert!(soon(|| asked.load(Relaxed) > 5));
        assert!(!pulse.is_stuck());
        alive.store(false, Relaxed);
        assert!(soon(|| pulse.is_stuck()));
        assert!(matches!(news.try_recv(), Ok((ViewId(0), Event::Stuck))));
        // It is not asked again and again.
        let n = asked.load(Relaxed);
        rounds(5);
        assert_eq!((asked.load(Relaxed), pulse.is_stuck()), (n, true));
        // Its answer comes after all.
        alive.store(true, Relaxed);
        pulse.beat().answered();
        assert!(!pulse.is_stuck() && news.try_recv().is_ok());
        assert!(soon(|| asked.load(Relaxed) > n + 2));
        pulse.shows(ViewId(1), false);
        rounds(3);
        let n = asked.load(Relaxed);
        rounds(10);
        assert_eq!(asked.load(Relaxed), n);
    }

    #[test]
    fn it_has_longer_to_start_and_when_the_user_waits() {
        let (events, mut news) = unbounded();
        let pulse = Pulse::every(ROUND, events, || {});
        let since = std::time::Instant::now();
        pulse.shows(ViewId(1), true);
        assert!(soon(|| pulse.is_stuck()));
        assert!(since.elapsed() >= ROUND * MORE);
        let since = std::time::Instant::now();
        pulse.wait();
        assert!(!pulse.is_stuck());
        assert!(soon(|| pulse.is_stuck()));
        assert!(since.elapsed() >= ROUND * (MORE - 1));
        // It answers while the user waits: the news is worth telling, too.
        pulse.wait();
        while news.try_recv().is_ok() {}
        pulse.beat().answered();
        assert!(news.try_recv().is_ok());
    }
}
