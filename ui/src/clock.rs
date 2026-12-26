//! The time of day and the date, as the user's clock shows them.

use iced::futures::{SinkExt, Stream};
use std::time::Duration;

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn local() -> libc::tm {
    // SAFETY: both only write to the places given to them.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let t = libc::time(std::ptr::null_mut());
        #[cfg(unix)]
        libc::localtime_r(&t, &mut tm);
        #[cfg(windows)]
        libc::localtime_s(&mut tm, &t);
        tm
    }
}

/// Whether the system's language counts hours to twelve.
fn twelve() -> bool {
    let set = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
    let locale = set("LC_ALL").or_else(|| set("LC_TIME")).or_else(|| set("LANG")).unwrap_or_default();
    ["en_US", "en_CA", "en_AU", "en_NZ", "en_IN", "en_PH"].iter().any(|l| locale.starts_with(l))
}

/// "14:05" or "2:05"
pub fn time() -> String {
    let t = local();
    if twelve() { format!("{}:{:02}", (t.tm_hour + 11) % 12 + 1, t.tm_min) } else { format!("{}:{:02}", t.tm_hour, t.tm_min) }
}

/// "Tuesday, 15 December"
pub fn date() -> String {
    let t = local();
    format!("{}, {} {}", DAYS[t.tm_wday as usize % 7], t.tm_mday, MONTHS[t.tm_mon as usize % 12])
}

/// A number for each day, changing at the user's midnight.
pub fn day() -> u64 {
    let t = local();
    (t.tm_year as u64 * 366) + t.tm_yday as u64
}

/// Something at the beginning of every minute.
pub fn minutes() -> impl Stream<Item = ()> {
    iced::stream::channel(1, async |mut output| {
        loop {
            let (done, wait) = iced::futures::channel::oneshot::channel();
            let left = 60 - local().tm_sec.clamp(0, 59) as u64;
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(left));
                let _ = done.send(());
            });
            if wait.await.is_err() || output.send(()).await.is_err() {
                return;
            }
        }
    })
}
