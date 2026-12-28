//! Colours and widget styles. Flat and quiet: the page is the point, the frame stays out of the way.

use crate::engine::EngineKind;
use iced::overlay::menu;
use iced::widget::{button, container, pick_list, svg, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector, color};

/// The browser's own palette, one per theme.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub dark: bool,
    /// Panes on a soft background (`glass.rs`).
    pub glass: bool,
    /// And they are True glass, not frosted.
    pub liquid: bool,
    /// Tab strip and toolbar.
    pub chrome: Color,
    /// The active tab, the address field, popups.
    pub surface: Color,
    pub hover: Color,
    pub pressed: Color,
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    pub accent: Color,
    pub danger: Color,
    pub private: Color,
}

impl Look {
    pub const DARK: Look = Look {
        dark: true,
        glass: false,
        liquid: false,
        chrome: color!(0x161719),
        surface: color!(0x25272b),
        hover: color!(0x2c2e33),
        pressed: color!(0x34373c),
        text: color!(0xe7e8eb),
        muted: color!(0x9a9ea6),
        border: color!(0x303338),
        accent: color!(0x7aa2f7),
        danger: color!(0xf07178),
        private: color!(0xb48ef0),
    };

    pub const LIGHT: Look = Look {
        dark: false,
        glass: false,
        liquid: false,
        chrome: color!(0xeceef1),
        surface: color!(0xffffff),
        hover: color!(0xdfe2e7),
        pressed: color!(0xd3d7dd),
        text: color!(0x1c1e22),
        muted: color!(0x5f656e),
        border: color!(0xd3d7dd),
        accent: color!(0x2f66d0),
        danger: color!(0xc8323c),
        private: color!(0x7a4fd0),
    };

    /// The same, as glass on a background of this tone.
    pub fn glassed(self, tone: Color, liquid: bool) -> Look {
        let look = Look { liquid, ..self };
        look.on_panes(tone)
    }

    fn on_panes(self, tone: Color) -> Look {
        let (light, shade) = (|a| Color::WHITE.scale_alpha(a), |a| Color::BLACK.scale_alpha(a));
        // As the panes show it: what lies flat on them has to match.
        let through = |low: f32, high: f32| {
            let c = |v: f32| (low + v * (high - low)).clamp(0.0, 1.0);
            Color::from_rgb(c(tone.r), c(tone.g), c(tone.b))
        };
        if self.dark {
            Look { glass: true, chrome: tone, surface: through(0.055, 0.46), hover: light(0.055), pressed: light(0.10), border: light(0.10), text: color!(0xf5f5fa), muted: color!(0xc6c6d1), accent: color!(0x93b4ff), ..self }
        } else {
            Look { glass: true, chrome: tone, surface: through(0.72, 1.03), hover: shade(0.07), pressed: shade(0.13), border: shade(0.12), text: color!(0x16181d), muted: color!(0x484d57), ..self }
        }
    }

    /// On its way in (0 to 1): all of it lets through what is behind.
    pub fn faded(self, t: f32) -> Look {
        let f = |c: Color| c.scale_alpha(t);
        Look {
            chrome: f(self.chrome),
            surface: f(self.surface),
            hover: f(self.hover),
            pressed: f(self.pressed),
            text: f(self.text),
            muted: f(self.muted),
            border: f(self.border),
            accent: f(self.accent),
            danger: f(self.danger),
            private: f(self.private),
            ..self
        }
    }

    /// A tile of clear glass: a little lighter than what it lies on, more so above, with a fine rim.
    fn tile(self, radius: f32, strength: f32) -> container::Style {
        let a = |alpha: f32| Color::WHITE.scale_alpha(alpha * strength);
        let (top, bottom, rim, shadow) = if self.dark { (0.100, 0.070, 0.17, 0.0) } else { (0.80, 0.55, 0.95, 0.10) };
        let fill = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI)).add_stop(0.0, a(top)).add_stop(1.0, a(bottom));
        container::Style {
            background: Some(Background::Gradient(fill.into())),
            text_color: Some(self.text),
            border: Border { color: a(rim), width: 1.0, radius: radius.into() },
            shadow: Shadow { color: Color::BLACK.scale_alpha(shadow * strength), offset: Vector::new(0.0, 1.0), blur_radius: 6.0 },
            snap: true,
        }
    }

    /// iced's own theme, for the stock widgets (toggles, lists, radios).
    pub fn theme(self) -> Theme {
        Theme::custom(
            if self.dark { "Browser dark" } else { "Browser light" },
            iced::theme::palette::Seed {
                background: self.surface,
                text: self.text,
                primary: self.accent,
                success: color!(0x3fa66b),
                warning: color!(0xd9a23a),
                danger: self.danger,
            },
        )
    }

    pub fn engine(self, engine: EngineKind) -> Color {
        match (engine, self.dark) {
            (EngineKind::Chromium, true) => color!(0x6f9ef8),
            (EngineKind::Chromium, false) => color!(0x2f6fe0),
            (EngineKind::Ladybird, true) => color!(0xf07272),
            (EngineKind::Ladybird, false) => color!(0xc23b3b),
            (EngineKind::Gecko, true) => color!(0xf0a24a),
            (EngineKind::Gecko, false) => color!(0xb8630a),
        }
    }

    pub fn chrome(self) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style {
            // Glass: it lies on the window's background.
            background: (!self.glass).then(|| self.chrome.into()),
            text_color: Some(self.text),
            ..Default::default()
        }
    }

    pub fn page(self) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style {
            // Glass: our own pages lie on the window's background.
            background: (!self.glass).then(|| self.surface.into()),
            text_color: Some(self.text),
            ..Default::default()
        }
    }

    /// The corners of what lies on a pane, or on none.
    fn inner(self) -> f32 {
        if self.liquid { 11.0 } else { 6.0 }
    }

    /// Icon buttons: transparent until hovered.
    pub fn plain(self) -> impl Fn(&Theme, button::Status) -> button::Style {
        move |_, status| button::Style {
            background: match status {
                button::Status::Hovered => Some(self.hover.into()),
                button::Status::Pressed => Some(self.pressed.into()),
                _ => None,
            },
            text_color: if status == button::Status::Disabled { self.muted.scale_alpha(0.5) } else { self.text },
            border: Border::default().rounded(self.inner()),
            shadow: Shadow::default(),
            snap: true,
        }
    }

    /// The window's close button turns red on hover, as everywhere else.
    pub fn close(self) -> impl Fn(&Theme, button::Status) -> button::Style {
        move |theme, status| match status {
            button::Status::Hovered | button::Status::Pressed => button::Style {
                background: Some(self.danger.into()),
                text_color: Color::WHITE,
                ..self.plain()(theme, status)
            },
            _ => self.plain()(theme, status),
        }
    }

    /// Rows in popups and menus.
    pub fn row(self, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
        move |_, status| button::Style {
            background: match (selected, status) {
                (_, button::Status::Hovered) => Some(self.hover.into()),
                (_, button::Status::Pressed) => Some(self.pressed.into()),
                (true, _) => Some(self.hover.scale_alpha(0.6).into()),
                _ => None,
            },
            text_color: self.text,
            border: Border::default().rounded(self.inner()),
            shadow: Shadow::default(),
            snap: true,
        }
    }

    /// The engine pill in the address field, in the engine's colour.
    pub fn pill(self, c: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
        move |_, status| {
            button::Style {
                background: Some(c.scale_alpha(if status == button::Status::Hovered { 0.28 } else { 0.16 }).into()),
                text_color: c,
                border: Border::default().rounded(self.inner()),
                shadow: Shadow::default(),
                snap: true,
            }
        }
    }

    /// Lists to choose from. On True glass they are part of the pane; else as they come.
    pub fn list(self) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
        move |theme, status| {
            if !self.liquid {
                return pick_list::default(theme, status);
            }
            let lit = matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened { .. });
            pick_list::Style {
                text_color: self.text,
                placeholder_color: self.muted,
                handle_color: self.muted,
                background: if lit { self.pressed } else { self.hover }.into(),
                border: Border { radius: self.inner().into(), width: 1.0, color: self.text.scale_alpha(if lit { 0.22 } else { 0.10 }) },
            }
        }
    }

    pub fn list_menu(self) -> impl Fn(&Theme) -> menu::Style {
        move |theme| {
            if !self.liquid {
                return menu::default(theme);
            }
            menu::Style {
                background: self.surface.into(),
                border: Border { radius: self.inner().into(), width: 1.0, color: self.text.scale_alpha(0.22) },
                text_color: self.text,
                selected_text_color: if self.dark { color!(0x101114) } else { Color::WHITE },
                selected_background: self.accent.into(),
                shadow: Shadow { color: Color::BLACK.scale_alpha(if self.dark { 0.45 } else { 0.18 }), offset: Vector::new(0.0, 8.0), blur_radius: 24.0 },
            }
        }
    }

    pub fn primary(self) -> impl Fn(&Theme, button::Status) -> button::Style {
        move |_, status| button::Style {
            background: Some(
                if status == button::Status::Hovered { self.accent.scale_alpha(0.85) } else { self.accent }.into(),
            ),
            text_color: if self.dark { color!(0x101114) } else { Color::WHITE },
            border: Border::default().rounded(8),
            shadow: Shadow::default(),
            snap: true,
        }
    }

    /// The field around the address: the text input inside it draws nothing of its own.
    pub fn field(self, focused: bool) -> impl Fn(&Theme) -> container::Style {
        move |_| if self.glass {
            // On a pane of its own.
            let ring = if focused { self.accent.scale_alpha(0.75) } else { Color::TRANSPARENT };
            container::Style { text_color: Some(self.text), border: Border { color: ring, width: 1.0, radius: 18.0.into() }, ..Default::default() }
        } else { container::Style {
            background: Some(if focused { self.surface } else { self.chrome }.into()),
            text_color: Some(self.text),
            border: Border { color: if focused { self.accent } else { self.border }, width: 1.0, radius: 10.0.into() },
            ..Default::default()
        } }
    }

    pub fn bare_input(self) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
        move |_, _| text_input::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            placeholder: self.muted,
            value: self.text,
            selection: self.accent.scale_alpha(0.35),
        }
    }

    /// Inputs that stand alone (new tab page, find bar, settings).
    pub fn input(self) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
        move |_, status| text_input::Style {
            // Glass: sunk into what it lies on.
            background: Background::Color(match (self.glass, self.dark) {
                (true, true) => Color::BLACK.scale_alpha(0.38 * self.surface.a),
                (true, false) => Color::WHITE.scale_alpha(0.70 * self.surface.a),
                _ => self.surface,
            }),
            border: Border {
                color: if matches!(status, text_input::Status::Focused { .. }) { self.accent } else { self.border },
                width: 1.0,
                radius: 10.0.into(),
            },
            placeholder: self.muted,
            value: self.text,
            selection: self.accent.scale_alpha(0.35),
        }
    }

    /// What lies behind the active tab: it is raised into the toolbar's colour.
    pub fn active_tab(self) -> container::Style {
        if self.glass {
            return self.tile(11.0, 1.0);
        }
        container::Style { background: Some(self.surface.into()), border: Border::default().rounded(8), ..Default::default() }
    }

    /// Side tabs opening (0 to 1) over the page.
    pub fn over_page(self, open: f32) -> impl Fn(&Theme) -> container::Style {
        move |_| if self.glass { container::Style::default() } else { container::Style {
            shadow: Shadow { color: Color::BLACK.scale_alpha(if self.dark { 0.45 } else { 0.16 } * open), offset: Vector::new(3.0, 0.0), blur_radius: 18.0 },
            ..Default::default()
        } }
    }

    pub fn popup_radius(self) -> f32 {
        if self.glass { 16.0 } else { 12.0 }
    }

    pub fn popup(self) -> impl Fn(&Theme) -> container::Style {
        // Glass: `motion::drop_in` puts a pane beneath.
        move |_| if self.glass { container::Style { text_color: Some(self.text), ..Default::default() } } else { container::Style {
            background: Some(self.surface.into()),
            text_color: Some(self.text),
            border: Border { color: self.border, width: 1.0, radius: self.popup_radius().into() },
            shadow: Shadow {
                color: Color::BLACK.scale_alpha(if self.dark { 0.5 } else { 0.18 }),
                offset: Vector::new(0.0, 6.0),
                blur_radius: 24.0,
            },
            snap: true,
        } }
    }

    pub fn card(self) -> impl Fn(&Theme) -> container::Style {
        move |_| if self.glass {
            self.tile(18.0, if self.dark { 0.42 } else { 0.75 })
        } else { container::Style {
            background: Some(self.chrome.into()),
            text_color: Some(self.text),
            border: Border { color: self.border, width: 1.0, radius: 12.0.into() },
            ..Default::default()
        } }
    }

    /// On the start page's picture: what lies on it, letting it through.
    pub fn over(self, alpha: f32, radius: f32) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style {
            background: Some(self.surface.scale_alpha(alpha).into()),
            text_color: Some(self.text),
            border: Border { color: self.text.scale_alpha(0.08), width: 1.0, radius: radius.into() },
            ..Default::default()
        }
    }

    pub fn input_over(self) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
        move |theme, status| {
            let style = self.input()(theme, status);
            if self.glass {
                // On a pane of its own.
                let ring = if matches!(status, text_input::Status::Focused { .. }) { self.accent.scale_alpha(0.55) } else { Color::TRANSPARENT };
                return text_input::Style { background: Color::TRANSPARENT.into(), border: Border { color: ring, width: 1.0, radius: 18.0.into() }, ..style };
            }
            let background = Color { a: if matches!(status, text_input::Status::Focused { .. }) { 0.96 } else { 0.88 }, ..self.surface };
            text_input::Style { background: background.into(), border: Border { radius: 16.0.into(), ..style.border }, ..style }
        }
    }

    pub fn bar(self, color: Color) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style { background: Some(color.into()), ..Default::default() }
    }

    /// For something as wide as it is high.
    pub fn dot(color: Color) -> impl Fn(&Theme) -> container::Style {
        move |_| container::background(color).border(Border::default().rounded(99))
    }

    pub fn icon(color: Color) -> impl Fn(&Theme, svg::Status) -> svg::Style {
        move |_, _| svg::Style { color: Some(color) }
    }
}
