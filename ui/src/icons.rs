//! Line icons, drawn for this project (24x24, 2 px strokes). Tinted by the theme when drawn.

use iced::widget::svg;

macro_rules! icons {
    ($($name:ident => $body:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy)]
        pub enum Icon { $($name),* }
        impl Icon {
            const ALL: &[Icon] = &[$(Icon::$name),*];
            fn body(self) -> &'static str {
                match self { $(Icon::$name => $body),* }
            }
        }
    };
}

icons! {
    Back => r#"<path d="M15 5l-7 7 7 7"/>"#,
    Forward => r#"<path d="M9 5l7 7-7 7"/>"#,
    Reload => r#"<path d="M19 12a7 7 0 1 1-2.05-4.95"/><path d="M19 4v4h-4"/>"#,
    Sync => r#"<path d="M5 11a7 7 0 0 1 12.500-3.300L19 9.200"/><path d="M19 5v4.200h-4.200"/><path d="M19 13a7 7 0 0 1-12.500 3.300L5 14.800"/><path d="M5 19v-4.200h4.200"/>"#,
    Close => r#"<path d="M6 6l12 12M18 6L6 18"/>"#,
    Plus => r#"<path d="M12 5v14M5 12h14"/>"#,
    Menu => r#"<circle cx="5" cy="12" r="1.2"/><circle cx="12" cy="12" r="1.2"/><circle cx="19" cy="12" r="1.2"/>"#,
    Shield => r#"<path d="M12 3l7 3v6c0 4.2-3 7.6-7 9-4-1.4-7-4.8-7-9V6z"/>"#,
    ShieldOff => r#"<path d="M12 3l7 3v6c0 4.2-3 7.6-7 9-4-1.4-7-4.8-7-9V6z"/><path d="M4 4l16 16"/>"#,
    Hide => r#"<path d="M3.500 12S7 6 12 6s8.500 6 8.500 6-3.500 6-8.500 6-8.500-6-8.500-6z"/><circle cx="12" cy="12" r="2.200"/><path d="M5 19L19 5"/>"#,
    Lock => r#"<rect x="6" y="11" width="12" height="9" rx="2"/><path d="M9 11V8a3 3 0 0 1 6 0v3"/>"#,
    Warning => r#"<path d="M12 4l9 16H3z"/><path d="M12 10v4M12 17v.5"/>"#,
    Search => r#"<circle cx="11" cy="11" r="6"/><path d="M20 20l-4.5-4.5"/>"#,
    Download => r#"<path d="M12 4v11M7 11l5 5 5-5M5 20h14"/>"#,
    Globe => r#"<circle cx="12" cy="12" r="8"/><path d="M4 12h16M12 4c2.4 2.2 3.5 5 3.5 8s-1.1 5.8-3.5 8c-2.4-2.2-3.5-5-3.5-8s1.1-5.8 3.5-8z"/>"#,
    Folder => r#"<path d="M4 18V7a1 1 0 0 1 1-1h4l2 2h8a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1z"/>"#,
    Record => r#"<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="3.5" fill="black"/>"#,
    Minimize => r#"<path d="M6 12h12"/>"#,
    Maximize => r#"<rect x="6" y="6" width="12" height="12" rx="1"/>"#,
    Restore => r#"<rect x="6" y="9" width="9" height="9" rx="1"/><path d="M9 9V6h9v9h-3"/>"#,
    Play => r#"<path d="M8 5l11 7-11 7z"/>"#,
    Up => r#"<path d="M6 15l6-6 6 6"/>"#,
    Down => r#"<path d="M6 9l6 6 6-6"/>"#,
    Mask => r#"<path d="M3 9c3-2 6-2 9 0 3-2 6-2 9 0-1 5-4 7-6 7-1.5 0-2.3-1.5-3-3-.7 1.5-1.5 3-3 3-2 0-5-2-6-7z"/>"#,
    Puzzle => r#"<path d="M9 5a2 2 0 0 1 4 0v1h4a1 1 0 0 1 1 1v3.5h1a2 2 0 0 1 0 4h-1V19a1 1 0 0 1-1 1h-3.5v-1a2 2 0 0 0-4 0v1H6a1 1 0 0 1-1-1v-3.500h1a2 2 0 0 0 0-4H5V7a1 1 0 0 1 1-1h3z"/>"#,
    Pin => r#"<path d="M9 4h6l-1 6 3 3H7l3-3zM12 13v7"/>"#,
    Key => r#"<circle cx="8" cy="15" r="4"/><path d="M11 12l8-8M16 7l3 3M14 9l2 2"/>"#,
    Star => r#"<path d="M12 4l2.4 5 5.6.6-4.2 3.8 1.2 5.6L12 16.2 7 19l1.2-5.6L4 9.6l5.6-.6z"/>"#,
    Clock => r#"<circle cx="12" cy="12" r="8"/><path d="M12 8v4l3 2"/>"#,
    Tabs => r#"<rect x="4" y="7" width="16" height="12" rx="2"/><path d="M8 4h12v12"/>"#,
    Muted => r#"<path d="M4 10v4h3l5 4V6L7 10z"/><path d="M16 10l4 4M20 10l-4 4"/>"#,
    Check => r#"<path d="M5 12l5 5 9-10"/>"#,
    Sliders => r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>"#,
    Layers => r#"<path d="M12 4l8 4-8 4-8-4z"/><path d="M4 12l8 4 8-4M4 16l8 4 8-4"/>"#,
    Funnel => r#"<path d="M4 5h16l-6 7v6l-4 2v-8z"/>"#,
    Palette => r#"<path d="M12 4a8 8 0 0 0 0 16c1.2 0 1.6-.9 1.2-1.8-.5-1.1.2-2.2 1.5-2.2H17a3 3 0 0 0 3-3c0-5-3.6-9-8-9z"/><circle cx="8" cy="11" r=".5"/><circle cx="12" cy="8" r=".5"/><circle cx="16" cy="11" r=".5"/>"#,
    Settings => r#"<circle cx="12" cy="12" r="3"/><path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1"/>"#,
}

impl Icon {
    /// Parsed once per icon; the renderer caches by handle.
    pub fn handle(self) -> svg::Handle {
        static HANDLES: std::sync::OnceLock<Vec<svg::Handle>> = std::sync::OnceLock::new();
        HANDLES.get_or_init(|| {
            Icon::ALL
                .iter()
                .map(|icon| {
                    let svg = format!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
                        icon.body()
                    );
                    svg::Handle::from_memory(svg.into_bytes())
                })
                .collect()
        })[self as usize]
            .clone()
    }
}
