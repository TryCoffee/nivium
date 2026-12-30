//! All the engines, for the UI. Ladybird and Gecko are in helper processes (`remote.rs`); so is Chromium on Linux
//! (`chromium/near.rs`), while elsewhere it is part of this one (`chromium/mod.rs`).

use crate::engine::{Command, EngineKind, Event, ViewId};
use crate::remote::protocol::Manage;
use iced::futures::channel::mpsc;

impl EngineKind {
    /// Whether it can show real pages here. If not, its tabs say so.
    pub fn available(self) -> bool {
        self == EngineKind::Chromium || crate::remote::program(self).is_some()
    }

    /// Whether its pages can be protected from fingerprinting. Of the builds of CEF only our own can.
    pub fn resists_fingerprinting(self) -> bool {
        match self {
            EngineKind::Chromium => crate::chromium::privacy::can_resist_fingerprinting(),
            EngineKind::Gecko | EngineKind::Ladybird => true,
        }
    }
}

/// The UI's handle to all engines.
pub struct Engines {
    events: mpsc::UnboundedSender<(ViewId, Event)>,
    chromium: Option<&'static crate::chromium::Chromium>,
    remotes: crate::remote::Remotes,
    /// Which engine each open view lives in.
    views: std::collections::HashMap<ViewId, EngineKind>,
    next: u64,
}

impl Engines {
    /// Starts the engine threads. Their events go to `events`.
    pub fn start(events: mpsc::UnboundedSender<(ViewId, Event)>) -> Self {
        let chromium = crate::chromium::get();
        if let Some(c) = chromium {
            c.set_events(events.clone());
        }
        Self { events: events.clone(), chromium, remotes: crate::remote::Remotes::new(events), views: Default::default(), next: 1 }
    }

    pub fn open(&mut self, engine: EngineKind, private: bool) -> ViewId {
        let id = ViewId(self.next);
        self.next += 1;
        self.views.insert(id, engine);
        match engine {
            EngineKind::Chromium => self.send(id, Command::Open { private }),
            _ => self.remotes.open(id, engine, private),
        }
        id
    }

    /// Takes a page that Gecko has made itself ([`Event::Opened`]).
    pub fn adopt(&mut self, view: ViewId, private: bool) {
        self.views.insert(view, EngineKind::Gecko);
        self.remotes.adopt(view, (EngineKind::Gecko, private));
    }

    /// Does something with an extension of Gecko's.
    /// Has Gecko download Widevine, or a newer one: see [`Event::Widevine`].
    pub fn fetch_widevine(&mut self) {
        self.remotes.fetch_widevine();
    }

    /// Whether an engine runs without a tab.
    pub fn is_idle(&self) -> bool {
        #[cfg(target_os = "linux")]
        if self.chromium.is_some_and(|c| c.is_idle()) {
            return true;
        }
        self.remotes.is_idle()
    }

    /// Ends this engine, Gecko or Chromium, if it has no tab and nothing else to do.
    pub fn rest(&mut self, engine: EngineKind) {
        match engine {
            EngineKind::Gecko => self.remotes.rest(),
            #[cfg(target_os = "linux")]
            EngineKind::Chromium => self.chromium.iter().for_each(|c| c.rest()),
            _ => {}
        }
    }

    pub fn rested(&mut self, cookies: String) {
        self.remotes.rested(cookies);
    }

    pub fn manage(&mut self, id: String, what: Manage) {
        self.remotes.manage(id, what);
    }

    pub fn send(&mut self, view: ViewId, command: Command) {
        let engine = self.views.get(&view).copied();
        if matches!(command, Command::Close) {
            self.views.remove(&view);
        }
        match (engine, self.chromium) {
            (Some(EngineKind::Chromium), Some(chromium)) => chromium.send(view, command),
            (Some(_), _) if engine != Some(EngineKind::Chromium) => self.remotes.send(view, command),
            (Some(EngineKind::Chromium), None) if matches!(command, Command::Open { .. }) => {
                let _ = self.events.unbounded_send((view, crate::chromium::unavailable()));
            }
            _ => {}
        }
    }

    /// Asks a page to close; whether its engine can.
    pub fn ask_close(&mut self, view: ViewId) -> bool {
        let can = match self.views.get(&view) {
            Some(EngineKind::Chromium) => self.chromium.is_some(),
            engine => engine == Some(&EngineKind::Gecko),
        } && !self.is_stuck(view);
        if can {
            self.send(view, Command::AskClose);
        }
        can
    }

    /// Finds out which pages may have unsaved changes; whether there is anybody to ask.
    pub fn who_asks(&self) -> bool {
        if let Some(c) = self.chromium {
            match self.remotes.who_asks() {
                Some(others) => drop(std::thread::spawn(move || c.who_asks(others()))),
                None => c.who_asks(vec![]),
            }
        }
        self.chromium.is_some()
    }

    /// Closes every view. What is returned waits for the engines in helper processes.
    pub fn close_all(&mut self) -> impl FnOnce() + Send + 'static {
        for view in self.views.keys().copied().collect::<Vec<_>>() {
            self.send(view, Command::Close);
        }
        self.remotes.quit()
    }

    pub fn cancel_download(&mut self, id: u64) {
        if !self.remotes.cancel_download(id) {
            if let Some(chromium) = &self.chromium {
                chromium.cancel_download(id);
            }
        }
    }

    /// Whether the engine of this page has stopped answering (`pulse.rs`).
    pub fn is_stuck(&self, view: ViewId) -> bool {
        #[cfg(target_os = "linux")]
        if self.views.get(&view) == Some(&EngineKind::Chromium) {
            return self.chromium.is_some_and(|c| c.is_stuck());
        }
        self.remotes.is_stuck(view)
    }

    #[cfg(windows)]
    pub fn tell_stuck(&self) {
        self.remotes.tell_stuck();
    }

    /// The user would rather wait for it.
    pub fn wait_for(&mut self, view: ViewId) {
        #[cfg(target_os = "linux")]
        if self.views.get(&view) == Some(&EngineKind::Chromium) {
            return self.chromium.iter().for_each(|c| c.wait_for());
        }
        self.remotes.wait_for(view);
    }

    /// Ends the engine of this page, without asking it. An [`Event::Restarted`] tells each of its pages.
    pub fn restart(&mut self, view: ViewId) {
        #[cfg(target_os = "linux")]
        if self.views.get(&view) == Some(&EngineKind::Chromium) {
            return self.chromium.iter().for_each(|c| c.restart());
        }
        self.remotes.restart(view);
    }

    /// Passes settings on to the engines in helper processes.
    pub fn configure(&mut self, rules: crate::remote::Rules) {
        self.remotes.configure(rules);
    }
}
