//! Where a link leads, in a corner of the page while the pointer rests on it. Drawn here, without the
//! GPU, and shown by our compositor as a small layer over the page: the UI would have to redraw its
//! whole window for it, just when the page needs the GPU.

use super::compositor::ToCompositor;
use crate::engine::ViewId;
use iced::advanced::graphics::text::cosmic_text::{Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, Family, Metrics, Shaping, SwashCache, Wrap};
use iced::advanced::graphics::text::font_system;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

/// A picture: 4 bytes per pixel (blue, green, red, alpha).
pub struct Label {
    /// In the window's own units.
    pub size: (i32, i32),
    /// In pixels.
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

/// Links crossed on the way to somewhere else need no label.
const REST: Duration = Duration::from_millis(120);
const WIDEST: f32 = 760.0;
const HEIGHT: i32 = 26;
const SIDE: i32 = 9;

pub static DARK: AtomicBool = AtomicBool::new(false);

/// The pointer is on a link to this address, or (empty) on none any more.
pub fn hover(view: ViewId, address: String) {
    static TO: OnceLock<mpsc::Sender<(ViewId, String)>> = OnceLock::new();
    let to = TO.get_or_init(|| {
        let (to, from) = mpsc::channel();
        let _ = std::thread::Builder::new().name("link-label".into()).spawn(move || run(from));
        to
    });
    let _ = to.send((view, address));
}

fn run(from: mpsc::Receiver<(ViewId, String)>) {
    let mut cache = SwashCache::new();
    let mut shown = false;
    let show = |view, label| {
        if let Some(c) = super::get() {
            c.compositor.send(ToCompositor::Label(view, label));
        }
    };
    while let Ok(mut now) = from.recv() {
        loop {
            if now.1.is_empty() {
                if std::mem::take(&mut shown) {
                    show(now.0, None);
                }
                break;
            }
            match from.recv_timeout(REST) {
                Ok(next) => now = next,
                Err(_) => {
                    #[cfg(target_os = "linux")]
                    let scale = super::compositor::scale(now.0) as f32;
                    // Not shown there yet.
                    #[cfg(not(target_os = "linux"))]
                    let scale = 1.0;
                    show(now.0, Some(draw(&now.1, scale, &mut cache)));
                    shown = true;
                    break;
                }
            }
        }
    }
}

fn draw(address: &str, scale: f32, cache: &mut SwashCache) -> Label {
    let (back, rim, ink) = if DARK.load(Ordering::Relaxed) { ([46, 43, 42], [74, 70, 68], Color::rgb(222, 224, 228)) } else { ([250, 248, 247], [214, 210, 208], Color::rgb(52, 55, 60)) };
    let text = crate::certificate::clean(address, 400);
    // The UI's fonts, which it needs, too: only for a moment.
    let mut fonts = font_system().write().unwrap_or_else(|e| e.into_inner());
    let fonts = fonts.raw();
    let mut buffer = Buffer::new(fonts, Metrics::new(12.5 * scale, 18.0 * scale));
    buffer.set_wrap(Wrap::None);
    buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
    buffer.set_size(Some(WIDEST * scale), Some(18.0 * scale));
    buffer.set_text(&text, &Attrs::new().family(Family::SansSerif), Shaping::Advanced, None);
    buffer.shape_until_scroll(fonts, false);
    let wide = buffer.layout_runs().map(|r| r.line_w).fold(0.0, f32::max).ceil() as i32;
    let size = ((wide as f32 / scale).ceil() as i32 + 2 * SIDE, HEIGHT);
    let [width, height, side, above] = [size.0, size.1, SIDE, 4].map(|v| (v as f32 * scale).round() as i32);
    let mut pixels = vec![0; (width * height * 4) as usize];
    for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as i32 % width, i as i32 / width);
        let color = if x == 0 || y == 0 || x == width - 1 || y == height - 1 { rim } else { back };
        p.copy_from_slice(&[color[0], color[1], color[2], 255]);
    }
    buffer.draw(fonts, cache, ink, |x, y, w, h, color| {
        for (x, y) in (y..y + h as i32).flat_map(|y| (x..x + w as i32).map(move |x| (x + side, y + above))) {
            if (0..width).contains(&x) && (0..height).contains(&y) {
                let p = &mut pixels[((y * width + x) * 4) as usize..][..3];
                let a = color.a() as u32;
                for (to, from) in p.iter_mut().zip([color.b(), color.g(), color.r()]) {
                    *to = ((from as u32 * a + *to as u32 * (255 - a)) / 255) as u8;
                }
            }
        }
    });
    Label { size, width, height, pixels }
}
