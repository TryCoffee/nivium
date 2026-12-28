//! The start page's picture: mountains, another view each day, drawn here. Nothing is downloaded, and
//! no photographer is owed anything.

use crate::glass::{self, Backdrop};
use iced::widget::image::Handle;

const WIDTH: usize = 2560;
const HEIGHT: usize = 1440;

type Rgb = [f32; 3];

/// The light of a scene. Colours from the top of the sky down, and of the nearest mountain.
struct Light {
    sky: [Rgb; 3],
    sun: Rgb,
    haze: Rgb,
    near: Rgb,
    stars: bool,
}

const fn rgb(hex: u32) -> Rgb {
    [(hex >> 16 & 255) as f32, (hex >> 8 & 255) as f32, (hex & 255) as f32]
}

const fn light(sky: [u32; 3], sun: u32, haze: u32, near: u32, stars: bool) -> Light {
    Light { sky: [rgb(sky[0]), rgb(sky[1]), rgb(sky[2])], sun: rgb(sun), haze: rgb(haze), near: rgb(near), stars }
}

const DARK: [Light; 5] = [
    // Blue night, the moon up.
    light([0x070b1c, 0x14224a, 0x35507f], 0xf2f0e2, 0x3d5a8a, 0x060a16, true),
    // The last red after sunset.
    light([0x141a3a, 0x4a3566, 0xd2735a], 0xffc58a, 0x8d5570, 0x0c0b1b, true),
    // Violet dusk.
    light([0x120f2e, 0x3b2a68, 0x9a5f9e], 0xffd9e6, 0x6d4a86, 0x0b0820, true),
    // Green northern night.
    light([0x04121a, 0x0c3a40, 0x3f8f7c], 0xe6fff2, 0x2c6b66, 0x030d11, true),
    // Before dawn.
    light([0x0b1430, 0x2a3f6d, 0xc98f78], 0xffe0b0, 0x6f6d8c, 0x090e1d, true),
];

const BRIGHT: [Light; 4] = [
    // Clear morning.
    light([0x4d8fd0, 0x9cc7ea, 0xfbe3c4], 0xfffbe8, 0xc9d8e6, 0x2b4a5c, false),
    // Golden afternoon.
    light([0x5b86b8, 0xc6bfc0, 0xffcf94], 0xfff1cf, 0xe5c3a2, 0x3f3a44, false),
    // Rose dawn.
    light([0x7d8fc4, 0xd9b4cc, 0xffd9c2], 0xfff4ea, 0xe0bfcb, 0x46405e, false),
    // Misty day.
    light([0x7fa3b4, 0xb7cdd2, 0xeaf0ea], 0xffffff, 0xd3e0de, 0x2f4d4c, false),
];

/// What the start page shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Scene {
    /// Drawn here: a number (another view for each), and whether it is for the dark theme.
    Drawn(u64, bool),
    /// The user's own picture.
    Own(std::path::PathBuf),
}

impl Scene {
    /// The picture, drawn on a thread of its own. Files are read when they are first shown.
    pub async fn picture(self) -> Option<Handle> {
        match self {
            Scene::Own(path) => Some(Handle::from_path(path)),
            Scene::Drawn(number, dark) => on_a_thread("scene", move || Some(Handle::from_rgba(WIDTH as u32, HEIGHT as u32, draw(number, dark, WIDTH, HEIGHT, true)))).await,
        }
    }
}

/// A drawn picture in a fifth of the memory, once it is on screen: the graphics card has its pixels, and only a further
/// window needs them again.
pub async fn packed(picture: Handle) -> Option<Handle> {
    let Handle::Rgba { width, height, pixels, .. } = picture else { return None };
    on_a_thread("scene", move || {
        // Not while the browser starts.
        std::thread::sleep(std::time::Duration::from_secs(3));
        png(&pixels, width, height).map(Handle::from_bytes)
    })
    .await
}

fn png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    use image::{ImageEncoder, codecs::png};
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut packed = vec![];
    png::PngEncoder::new_with_quality(&mut packed, png::CompressionType::Fast, png::FilterType::Up)
        .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(packed)
}

fn light_of(number: u64, dark: bool) -> &'static Light {
    let lights: &[Light] = if dark { &DARK } else { &BRIGHT };
    &lights[(number % lights.len() as u64) as usize]
}

/// It out of focus, for what lies behind glass: small and quick to draw. For True glass it only stands in for a sharper one
/// (`sharp_backdrop`).
pub fn backdrop(number: u64, dark: bool, sharp: bool) -> Backdrop {
    const W: usize = 96;
    const H: usize = 54;
    let make = if sharp { Backdrop::sharp } else { Backdrop::new };
    make(&draw(number, dark, W, H, !sharp), W, H, dark)
}

/// The one for True glass, on a thread of its own: it takes some 30 ms.
pub async fn sharp_backdrop(number: u64, dark: bool) -> Option<Backdrop> {
    const W: usize = glass::SHARP;
    const H: usize = W * 9 / 16;
    // No stars: this small, they would be blots in other places than on the start page.
    on_a_thread("backdrop", move || Some(Backdrop::sharp(&draw(number, dark, W, H, false), W, H, dark))).await
}

async fn on_a_thread<T: Send + 'static>(name: &str, work: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    let (done, made) = iced::futures::channel::oneshot::channel();
    std::thread::Builder::new().name(name.into()).spawn(move || drop(done.send(work()))).ok()?;
    made.await.ok().flatten()
}

/// The same of the user's own picture, read on a thread of its own.
pub async fn own_backdrop(path: std::path::PathBuf, dark: bool, sharp: bool) -> Option<Backdrop> {
    on_a_thread("backdrop", move || {
        let picture = image::ImageReader::open(&path).ok()?.with_guessed_format().ok()?.decode().ok()?;
        let most = if sharp { glass::SHARP as u32 } else { 192 };
        let p = picture.thumbnail(most, most).into_rgba8();
        let make = if sharp { Backdrop::sharp } else { Backdrop::new };
        Some(make(&p, p.width() as usize, p.height() as usize, dark))
    })
    .await
}

/// Its colours from top to bottom, to show until it is drawn.
pub fn colors(number: u64, dark: bool) -> [iced::Color; 4] {
    let light = light_of(number, dark);
    [light.sky[0], light.sky[1], mix(light.haze, light.near, 0.3), light.near].map(|c| iced::Color::from_rgb(c[0] / 255.0, c[1] / 255.0, c[2] / 255.0))
}

fn hash(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// 0 to 1, the same for the same numbers.
fn chance(seed: u64, n: i64) -> f32 {
    (hash(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ n as u64) >> 40) as f32 / (1u64 << 24) as f32
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn noise(seed: u64, x: f32) -> f32 {
    let i = x.floor();
    let t = smooth(x - i);
    chance(seed, i as i64) * (1.0 - t) + chance(seed, i as i64 + 1) * t
}

fn noise2(seed: u64, x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let (t, u) = (smooth(x - i), smooth(y - j));
    let at = |dx: i64, dy: i64| chance(seed, (i as i64 + dx).wrapping_mul(7_919) ^ (j as i64 + dy).wrapping_mul(104_729));
    (at(0, 0) * (1.0 - t) + at(1, 0) * t) * (1.0 - u) + (at(0, 1) * (1.0 - t) + at(1, 1) * t) * u
}

/// A ridge's line, 0 to 1: broad shapes with sharp crests, then ever finer ones.
fn ridge(seed: u64, x: f32) -> f32 {
    let (mut sum, mut size, mut scale, mut all) = (0.0, 1.0, 1.0, 0.0);
    for octave in 0..7 {
        let n = noise(seed + octave, x * scale);
        // Folded in the middle: crests instead of hills.
        let n = if octave < 4 { 1.0 - (2.0 * n - 1.0).abs() } else { n };
        sum += n * size;
        all += size;
        size *= 0.47;
        scale *= 2.07;
    }
    sum / all
}

/// How far firs stick out above a slope at `x` (pixels).
fn firs(seed: u64, x: f32, tall: f32) -> f32 {
    let step = tall * 0.30;
    let cell = (x / step).floor() as i64;
    let tree = |n: i64| {
        let middle = (n as f32 + 0.2 + 0.6 * chance(seed, n)) * step;
        let height = tall * (0.45 + 0.55 * chance(seed + 1, n));
        // Branches: the outline steps in and out on the way up.
        let off = (x - middle).abs() / (height * 0.21);
        let saw = 0.10 * ((off * 5.0).fract() - 0.5);
        height * (1.0 - off - saw).max(0.0)
    };
    (cell - 2..=cell + 2).map(tree).fold(0.0, f32::max)
}

struct Layer {
    /// The height of its upper edge at each column.
    edge: Vec<f32>,
    color: Rgb,
    /// How much mist lies at its foot.
    mist: f32,
}

fn draw(number: u64, dark: bool, width: usize, height: usize, stars: bool) -> Vec<u8> {
    let seed = hash(number.wrapping_add(0x5ce7e) ^ if dark { 0 } else { 0xb1 });
    let light = light_of(number, dark);
    let (w, h) = (width as f32, height as f32);
    let sun = (w * (0.18 + 0.64 * chance(seed, 1)), h * (0.20 + 0.20 * chance(seed, 2)));
    let round = h * if light.stars { 0.026 } else { 0.034 };

    const LAYERS: usize = 7;
    let layers: Vec<Layer> = (0..LAYERS).map(|i| {
        let near = i as f32 / (LAYERS - 1) as f32;
        let seed = seed.wrapping_add(1000 * (i as u64 + 1));
        // Far ones are broad and high, near ones low and calm, with trees.
        let base = h * (0.52 + 0.44 * near.powf(1.15));
        let swing = h * (0.30 - 0.17 * near);
        let across = 2.2 + 2.6 * near;
        let trees = match i { 4 => h * 0.016, 5 => h * 0.034, 6 => h * 0.075, _ => 0.0 };
        let edge = (0..width).map(|x| {
            let x = x as f32;
            let line = base - swing * (ridge(seed, x / w * across + 9.0) - 0.45);
            if trees > 0.0 { line - firs(seed + 77, x, trees) } else { line }
        }).collect();
        Layer { edge, color: mix(light.haze, light.near, 0.10 + 0.90 * near.powf(0.85)), mist: 0.62 * (1.0 - near) + 0.08 }
    }).collect();

    let column = |x: usize, y: usize| -> Rgb {
        let (fx, fy) = (x as f32, y as f32);
        let down = fy / (h * 0.66);
        let mut color = if down < 0.5 { mix(light.sky[0], light.sky[1], smooth(down * 2.0)) } else { mix(light.sky[1], light.sky[2], smooth(down * 2.0 - 1.0)) };
        let away = ((fx - sun.0).powi(2) + (fy - sun.1).powi(2)).sqrt();
        // Its glow, wide and narrow.
        color = mix(color, light.sun, 0.34 * (-away / (h * 0.30)).exp() + 0.40 * (-away / (h * 0.060)).exp());
        if stars && light.stars && fy < h * 0.62 {
            let cell = 26.0;
            let (i, j) = ((fx / cell) as i64, (fy / cell) as i64);
            let n = i * 4_099 + j;
            if chance(seed + 5, n) > 0.80 {
                let (sx, sy) = ((i as f32 + 0.2 + 0.6 * chance(seed + 6, n)) * cell, (j as f32 + 0.2 + 0.6 * chance(seed + 7, n)) * cell);
                let bright = chance(seed + 8, n).powi(3);
                let near = ((fx - sx).powi(2) + (fy - sy).powi(2)).sqrt() / (0.75 + 0.9 * bright);
                color = mix(color, [255.0; 3], (1.0 - near).max(0.0) * (0.35 + 0.65 * bright) * (1.0 - fy / (h * 0.62)));
            }
        }
        // Long thin clouds.
        let cloud = (0..4).map(|o| noise2(seed + 20 + o, fx / w * 3.2 * 2f32.powi(o as i32) + 3.0, fy / h * 15.0 * 2f32.powi(o as i32)) * 0.5f32.powi(o as i32 + 1)).sum::<f32>();
        let veil = smooth((cloud - 0.50) * 4.2) * (0.16 + 0.16 * down.min(1.0));
        color = mix(color, mix(light.sky[2], light.sun, 0.45), veil);
        color = mix(color, light.sun, ((round - away) / 1.6 + 0.5).clamp(0.0, 1.0) * 0.97);

        for layer in &layers {
            let depth = fy - layer.edge[x];
            if depth <= -0.5 {
                continue;
            }
            let foot = smooth(depth / (h * 0.24));
            // A little light on the crests that face the sun.
            let lit = 0.10 * (-depth.max(0.0) / (h * 0.022)).exp() * (-(fx - sun.0).abs() / (w * 0.35)).exp();
            let here = mix(mix(layer.color, light.haze, foot * layer.mist), light.sun, lit);
            color = mix(color, here, depth + 0.5);
        }
        color
    };

    let mut pixels = vec![255u8; width * height * 4];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let rows = height.div_ceil(threads);
    std::thread::scope(|scope| {
        for (part, chunk) in pixels.chunks_mut(rows * width * 4).enumerate() {
            let column = &column;
            scope.spawn(move || {
                for (i, pixel) in chunk.chunks_exact_mut(4).enumerate() {
                    let (x, y) = (i % width, part * rows + i / width);
                    let color = column(x, y);
                    // Grain finer than a step of colour: skies have no stripes.
                    let grain = chance(99, (y * width + x) as i64) - 0.5;
                    for (to, from) in pixel.iter_mut().zip(color) {
                        *to = (from + grain + 0.5).clamp(0.0, 255.0) as u8;
                    }
                }
            });
        }
    });
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_is_the_same_picture() {
        let drawn = draw(3, true, 640, 360, true);
        let packed = png(&drawn, 640, 360).unwrap();
        assert!(packed.len() < drawn.len() / 3);
        assert_eq!(image::load_from_memory(&packed).unwrap().into_rgba8().into_raw(), drawn);
    }

    #[test]
    fn same_day_same_view() {
        assert_eq!(draw(3, true, 64, 36, true), draw(3, true, 64, 36, true));
        assert_ne!(draw(3, true, 64, 36, true), draw(8, true, 64, 36, true));
    }

    /// `SCENES=dir cargo test scenes -- --ignored`: raw RGBA pictures to look at.
    #[test]
    #[ignore]
    fn scenes() {
        let dir = std::env::var("SCENES").unwrap();
        for dark in [true, false] {
            for n in 0..6 {
                let start = std::time::Instant::now();
                std::fs::write(format!("{dir}/{}{n}.rgba", if dark { "dark" } else { "light" }), draw(n, dark, WIDTH, HEIGHT, true)).unwrap();
                println!("{n} {:?}", start.elapsed());
            }
        }
    }
}
