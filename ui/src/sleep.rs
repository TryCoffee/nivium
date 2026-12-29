//! Tabs nobody has looked at for some time give their memory back: their page is unloaded, and loads again when the
//! tab is shown (`Settings::sleep_after`). Whether a page can go without losing anything is for its engine to say.

use iced::futures::{SinkExt, Stream};
use std::time::Duration;

/// Not looked at for so long, a tab sleeps if the computer is short of memory.
const SHORT: Duration = Duration::from_secs(5 * 60);

/// A choice in the settings: so many minutes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sleep(pub f32);

impl Sleep {
    /// What the settings offer, and what the settings file says if that is something else.
    pub fn choices(now: f32) -> Vec<Self> {
        let mut all = vec![15.0, 30.0, 60.0, 120.0, 240.0, 0.0];
        if !all.contains(&now) {
            all.insert(0, now);
        }
        all.into_iter().map(Self).collect()
    }
}

impl std::fmt::Display for Sleep {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.0 {
            m if m <= 0.0 => write!(f, "Never"),
            60.0 => write!(f, "After 1 hour"),
            m if m > 60.0 => write!(f, "After {} hours", m / 60.0),
            m => write!(f, "After {m} minutes"),
        }
    }
}

/// How long a tab must not have been looked at, right now. None: they never sleep.
pub fn after(minutes: f32) -> Option<Duration> {
    let wanted = Duration::try_from_secs_f32(minutes * 60.0).ok().filter(|d| !d.is_zero())?;
    Some(if wanted > SHORT && low() { SHORT } else { wanted })
}

/// When to look for such tabs. `seconds`: how long they must not have been looked at.
pub fn rounds(seconds: &u64) -> impl Stream<Item = ()> + use<> {
    ticks(Duration::from_secs((seconds / 4).clamp(1, 60)))
}

/// How long an engine stays without a page, in seconds: the next one may come soon.
pub fn patience(minutes: f32) -> u64 {
    if minutes > 0.0 { (minutes * 60.0).clamp(1.0, 60.0) as u64 } else { 60 }
}

/// When to ask it whether it may end.
pub fn idle(patience: &u64) -> impl Stream<Item = ()> + use<> {
    ticks(Duration::from_secs(*patience))
}

fn ticks(every: Duration) -> impl Stream<Item = ()> + use<> {
    iced::stream::channel(1, async move |mut output| {
        loop {
            let (done, wait) = iced::futures::channel::oneshot::channel();
            std::thread::spawn(move || {
                std::thread::sleep(every);
                let _ = done.send(());
            });
            if wait.await.is_err() || output.send(()).await.is_err() {
                return;
            }
        }
    })
}

/// Whether the computer has less than a tenth of its memory left.
#[cfg(target_os = "linux")]
pub fn low() -> bool {
    std::fs::read_to_string("/proc/meminfo").is_ok_and(|all| short(&all))
}

#[cfg(target_os = "linux")]
fn short(meminfo: &str) -> bool {
    let of = |name: &str| meminfo.lines().find_map(|l| l.strip_prefix(name)?.trim().split(' ').next()?.parse::<u64>().ok());
    matches!((of("MemTotal:"), of("MemAvailable:")), (Some(all), Some(left)) if left < all / 10)
}

/// Whether macOS calls memory short.
#[cfg(target_os = "macos")]
pub fn low() -> bool {
    let (mut level, mut size) = (0i32, size_of::<i32>());
    // SAFETY: it writes at most `size` bytes to `level`.
    let ok = unsafe { libc::sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr(), (&raw mut level).cast(), &mut size, std::ptr::null_mut(), 0) } == 0;
    // 1: enough, 2: a warning, 4: critical.
    ok && level >= 2
}

/// Whether the computer has less than a tenth of its memory left.
#[cfg(windows)]
pub fn low() -> bool {
    use ::windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut state = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: it fills `state`, whose size it was told.
    unsafe { GlobalMemoryStatusEx(&mut state) }.is_ok() && state.dwMemoryLoad >= 90
}

#[cfg(test)]
mod tests {
    #[test]
    fn never_means_never() {
        assert_eq!(super::after(0.0), None);
        assert_eq!(super::after(-1.0), None);
        // Shorter than what holds when memory is short: that never makes it longer.
        assert_eq!(super::after(1.0).map(|d| d.as_secs()), Some(60));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn short_of_memory() {
        let left = |kb: u64| super::short(&format!("MemTotal:       32765432 kB\nMemFree:          201234 kB\nMemAvailable:   {kb} kB\n"));
        assert_eq!((left(22_000_000), left(3_000_000)), (false, true));
        assert!(!super::short(""));
    }
}
