//! Printing from the helper engines. The desktop's own dialog (through the desktop portal) asks on what and how, the helper
//! makes a PDF for that paper, and the desktop prints it. Where there is no such dialog, the PDF is opened: the program for
//! PDFs prints. Chromium has a dialog of its own.

use std::path::PathBuf;

/// In millimetres.
pub struct Paper {
    pub size: [f64; 2],
    /// Top, right, bottom, left.
    pub margins: [f64; 4],
}

const MARGIN: f64 = 10.0;

impl Default for Paper {
    fn default() -> Self {
        let place = ["LC_ALL", "LC_PAPER", "LANG"].iter().find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty())).unwrap_or_default();
        let letter = ["_US", "_CA", "_MX"].iter().any(|c| place.contains(c));
        Self { size: if letter { [215.9, 279.4] } else { [210.0, 297.0] }, margins: [MARGIN; 4] }
    }
}

/// `make` gets the paper, or nothing if there is no printing, and returns once the PDF is there.
pub fn run(title: String, make: impl FnOnce(Option<Paper>) -> Option<PathBuf> + Send + 'static) {
    std::thread::spawn(move || {
        #[cfg(target_os = "linux")]
        let make = match iced::futures::executor::block_on(desktop::prepare()) {
            Ok(Some((desk, paper))) => {
                if let Some(pdf) = make(Some(paper)) {
                    if let Err(e) = iced::futures::executor::block_on(desk.print(&title, &pdf)) {
                        eprintln!("not printed: {e}");
                    }
                    let _ = std::fs::remove_file(pdf);
                }
                return;
            }
            Ok(None) => {
                make(None);
                return;
            }
            Err(e) => {
                eprintln!("no print dialog (is xdg-desktop-portal running?): {e}");
                make
            }
        };
        #[cfg(not(target_os = "linux"))]
        let _ = title;
        if let Some(pdf) = make(Some(Paper::default())) {
            crate::downloads::open(&pdf);
        }
    });
}

#[cfg(target_os = "linux")]
mod desktop {
    use super::{MARGIN, Paper};
    use iced::futures::StreamExt;
    use std::collections::HashMap;
    use std::os::unix::fs::OpenOptionsExt;
    use zbus::{Fd, OwnedObjectPath, OwnedVariant, Variant};

    type Values = HashMap<String, OwnedVariant>;

    // Not through `ashpd`: it refuses the whole answer of a dialog that leaves a value out, as it may.
    #[zbus::proxy(
        interface = "org.freedesktop.portal.Print",
        default_service = "org.freedesktop.portal.Desktop",
        default_path = "/org/freedesktop/portal/desktop"
    )]
    trait Portal {
        fn prepare_print(&self, parent: &str, title: &str, settings: HashMap<&str, Variant<'_>>, page: HashMap<&str, Variant<'_>>, options: HashMap<&str, Variant<'_>>) -> zbus::Result<OwnedObjectPath>;
        fn print(&self, parent: &str, title: &str, file: Fd<'_>, options: HashMap<&str, Variant<'_>>) -> zbus::Result<OwnedObjectPath>;
    }

    #[zbus::proxy(interface = "org.freedesktop.portal.Request", default_service = "org.freedesktop.portal.Desktop")]
    trait Request {
        #[zbus(signal)]
        fn response(&self, code: u32, results: Values) -> zbus::Result<()>;
    }

    pub struct Desk {
        bus: zbus::Connection,
        token: u32,
    }

    /// Where the answer to the question called `name` will come: listened to before it is asked.
    async fn answer(bus: &zbus::Connection, name: &str) -> zbus::Result<ResponseStream> {
        let own = bus.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
        RequestProxy::builder(bus).path(format!("/org/freedesktop/portal/desktop/request/{own}/{name}")).build().await?.receive_response().await
    }

    /// Asks the user; nothing if they do not want to print.
    pub async fn prepare() -> zbus::Result<Option<(Desk, Paper)>> {
        let bus = zbus::Connection::session().await?;
        let mut answers = answer(&bus, "nivium_prepare").await?;
        let options = HashMap::from([("handle_token", Variant::from("nivium_prepare")), ("modal", Variant::from(true))]);
        PortalProxy::new(&bus).await?.prepare_print(&crate::pick::window(), "Print", HashMap::new(), HashMap::new(), options).await?;
        let Some(answer) = answers.next().await else { return Err(zbus::Error::InvalidReply) };
        let mut answer = answer.args()?;
        let Some(token) = answer.results.remove("token").and_then(|t| u32::try_from(t).ok()).filter(|_| answer.code == 0) else { return Ok(None) };
        let page = answer.results.remove("page-setup").and_then(|p| Values::try_from(p).ok()).unwrap_or_default();
        Ok(Some((Desk { bus, token }, paper(&page))))
    }

    impl Desk {
        pub async fn print(&self, title: &str, pdf: &std::path::Path) -> zbus::Result<()> {
            // The helper wrote it: not to be led to another file of the user's.
            let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(pdf).map_err(|e| zbus::Error::Failure(e.to_string()))?;
            let mut answers = answer(&self.bus, "nivium_print").await?;
            let options = HashMap::from([("handle_token", Variant::from("nivium_print")), ("token", Variant::from(self.token))]);
            PortalProxy::new(&self.bus).await?.print(&crate::pick::window(), title, Fd::from(&file), options).await?;
            answers.next().await;
            Ok(())
        }
    }

    fn paper(page: &Values) -> Paper {
        let own = Paper::default();
        let number = |name: &str| page.get(name).and_then(|v| f64::try_from(v).ok());
        let side = |name: &str, own: f64| number(name).filter(|s| (20.0..5000.0).contains(s)).unwrap_or(own);
        let mut size = [side("Width", own.size[0]), side("Height", own.size[1])];
        let wide = page.get("Orientation").and_then(|v| <&str>::try_from(v).ok()).is_some_and(|o| o.contains("landscape"));
        if wide && size[0] < size[1] {
            size.swap(0, 1);
        }
        // Some dialogs say 0 when nobody has set any.
        let margin = |name: &str| number(name).filter(|m| (3.0..200.0).contains(m)).unwrap_or(MARGIN);
        Paper { size, margins: ["MarginTop", "MarginRight", "MarginBottom", "MarginLeft"].map(margin) }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_paper_chosen() {
            let page = [("Width", Variant::from(148.0)), ("Height", Variant::from(210.0)), ("Orientation", Variant::from("landscape")), ("MarginTop", Variant::from(0.0)), ("MarginLeft", Variant::from(25.0))];
            let paper = paper(&page.into_iter().map(|(k, v)| (k.to_owned(), v.try_into().unwrap())).collect());
            assert_eq!((paper.size, paper.margins), ([210.0, 148.0], [10.0, 10.0, 10.0, 25.0]));
        }
    }
}
