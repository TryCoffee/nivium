//! Notifications of pages in the helper engines, shown by the desktop.

/// One of them. `site`: where it is from; empty: an extension's.
#[derive(Debug, Clone, Default)]
pub struct Note {
    pub site: String,
    pub title: String,
    pub text: String,
    /// A PNG, or nothing.
    pub icon: Vec<u8>,
    pub silent: bool,
    /// Until the user closes it.
    pub stays: bool,
}

pub use crate::remote::protocol::Notice;

/// Closes the notification when it goes.
pub type Hold = iced::futures::channel::oneshot::Sender<()>;

#[cfg(target_os = "linux")]
pub use desktop::{clicked, show, token};
#[cfg(not(target_os = "linux"))]
pub fn clicked() -> bool {
    false
}

#[cfg(target_os = "linux")]
mod desktop {
    use super::{Hold, Note, Notice};
    use iced::futures::channel::oneshot;
    use iced::futures::{FutureExt, StreamExt, select};
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use zbus::Variant;

    #[zbus::proxy(
        interface = "org.freedesktop.Notifications",
        default_service = "org.freedesktop.Notifications",
        default_path = "/org/freedesktop/Notifications"
    )]
    trait Desktop {
        fn get_capabilities(&self) -> zbus::Result<Vec<String>>;
        #[allow(clippy::too_many_arguments)]
        fn notify(&self, program: &str, replaces: u32, icon: &str, title: &str, text: &str, actions: &[&str], hints: HashMap<&str, Variant<'_>>, milliseconds: i32) -> zbus::Result<u32>;
        fn close_notification(&self, id: u32) -> zbus::Result<()>;
        #[zbus(signal)]
        fn action_invoked(&self, id: u32, action: String) -> zbus::Result<()>;
        #[zbus(signal)]
        fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;
        #[zbus(signal)]
        fn activation_token(&self, id: u32, token: String) -> zbus::Result<()>;
    }

    /// The desktop's leave to bring a window to the front, from the last click on a notification.
    static TOKEN: Mutex<Option<(Instant, String)>> = Mutex::new(None);

    const FRESH: Duration = Duration::from_secs(5);

    /// Whether there is one, from a click just now.
    pub fn clicked() -> bool {
        TOKEN.lock().unwrap().as_ref().is_some_and(|(since, _)| since.elapsed() < FRESH)
    }

    /// That leave. For one use.
    pub fn token() -> Option<String> {
        TOKEN.lock().unwrap().take().filter(|(since, _)| since.elapsed() < FRESH).map(|(_, token)| token)
    }

    /// Shows it until the returned value goes; `tell` hears what becomes of it, on another thread.
    pub fn show(note: Note, tell: impl Fn(Notice) + Send + 'static) -> Hold {
        let (hold, gone) = oneshot::channel();
        std::thread::spawn(move || {
            if let Err(e) = iced::futures::executor::block_on(run(note, gone, &tell)) {
                eprintln!("no notification: {e}");
            }
            tell(Notice::Closed);
        });
        hold
    }

    async fn run(note: Note, gone: oneshot::Receiver<()>, tell: &impl Fn(Notice)) -> zbus::Result<()> {
        let bus = zbus::Connection::session().await?;
        let desktop = DesktopProxy::new(&bus).await?;
        let can = desktop.get_capabilities().await?;
        // Before it is shown: nothing may be missed.
        let mut closed = desktop.receive_notification_closed().await?.fuse();
        let mut clicked = desktop.receive_action_invoked().await?.fuse();
        let mut tokens = desktop.receive_activation_token().await?.fuse();

        let has = |what: &str| can.iter().any(|c| c == what);
        let mut hints = HashMap::from([("desktop-entry", Variant::from(crate::desktop_file::APP_ID))]);
        if has("x-kde-origin-name") && !note.site.is_empty() {
            hints.insert("x-kde-origin-name", Variant::from(note.site.clone()));
        }
        if note.silent {
            hints.insert("suppress-sound", Variant::from(true));
        }
        if let Ok(icon) = image::load_from_memory(&note.icon) {
            let icon = icon.into_rgba8();
            let (w, h) = (icon.width() as i32, icon.height() as i32);
            hints.insert("image-data", Variant::from((w, h, w * 4, true, 8, 4, icon.into_raw())));
        }
        let text = body(&note, has("x-kde-origin-name"), has("body-markup"));
        let id = desktop.notify("Nivium", 0, "", &cut(&note.title, 200), &text, &["default", "Open"], hints, if note.stays { 0 } else { -1 }).await?;
        tell(Notice::Shown);

        let mut gone = gone.fuse();
        loop {
            select! {
                _ = gone => return desktop.close_notification(id).await,
                signal = tokens.next() => if let Some(a) = signal.as_ref().and_then(|s| s.args().ok()).filter(|a| a.id == id) {
                    *TOKEN.lock().unwrap() = Some((Instant::now(), a.token.clone()));
                },
                signal = clicked.next() => if signal.as_ref().and_then(|s| s.args().ok()).is_some_and(|a| a.id == id) {
                    tell(Notice::Clicked);
                },
                signal = closed.next() => match signal {
                    Some(s) if s.args().is_ok_and(|a| a.id != id) => {}
                    _ => return Ok(()),
                },
            }
        }
    }

    fn cut(text: &str, most: usize) -> String {
        text.chars().take(most).collect()
    }

    /// What it says. The site is always named, so that no page can speak for another: `named` where the desktop does that.
    /// `markup`: the desktop takes tags for formatting, which a page has no say in.
    pub fn body(note: &Note, named: bool, markup: bool) -> String {
        let text = cut(&note.text, 1000);
        let text = if named || note.site.is_empty() { text } else { format!("{}\n{text}", note.site) };
        if markup { text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") } else { text }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::{Note, desktop::body};

    #[test]
    fn a_notification_names_its_site_and_formats_nothing() {
        let note = Note { site: "news.example".into(), text: "<b>1 & 2</b>".into(), ..Default::default() };
        assert_eq!(body(&note, false, true), "news.example\n&lt;b&gt;1 &amp; 2&lt;/b&gt;");
        assert_eq!(body(&note, true, false), "<b>1 & 2</b>");
    }
}
