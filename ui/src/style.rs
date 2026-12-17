//! Colours and widget styles. Flat and quiet: the page is the point, the frame stays out of the way.

use crate::engine::EngineKind;
use iced::widget::{button, container, svg, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector, color};

/// The browser's own palette, one per theme.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub dark: bool,
    /// "True glass": translucent, over the blurred desktop.
    pub glass: bool,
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

    /// The same, as glass: everything lets the (blurred) desktop through, edges catch the light.
    pub fn glassed(self, on: bool) -> Look {
        if !on {
            return self;
        }
        let a = |c: Color, alpha: f32| Color { a: alpha, ..c };
        let (light, shade) = (Color::WHITE, Color::BLACK);
        Look {
            glass: true,
            chrome: a(self.chrome, if self.dark { 0.52 } else { 0.46 }),
            surface: a(self.surface, if self.dark { 0.88 } else { 0.86 }),
            hover: if self.dark { a(light, 0.10) } else { a(shade, 0.06) },
            pressed: if self.dark { a(light, 0.16) } else { a(shade, 0.10) },
            border: a(light, if self.dark { 0.16 } else { 0.60 }),
            ..self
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

    /// A pane of glass: light from above, a bright rim, a soft shadow beneath.
    fn pane(self, radius: f32, strength: f32) -> (Background, Border, Shadow) {
        let a = |c: Color, alpha: f32| Color { a: alpha * strength, ..c };
        let (top, bottom) = if self.dark { (a(Color::WHITE, 0.17), a(Color::WHITE, 0.06)) } else { (a(Color::WHITE, 0.90), a(Color::WHITE, 0.55)) };
        let fill = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI)).add_stop(0.0, top).add_stop(1.0, bottom);
        let rim = Border { color: a(Color::WHITE, if self.dark { 0.24 } else { 0.85 }), width: 1.0, radius: radius.into() };
        let shadow = Shadow { color: Color::BLACK.scale_alpha(if self.dark { 0.28 } else { 0.10 } * strength), offset: Vector::new(0.0, 2.0), blur_radius: 10.0 };
        (Background::Gradient(fill.into()), rim, shadow)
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
            (EngineKind::Servo, true) => color!(0x3cc2b4),
            (EngineKind::Servo, false) => color!(0x15877c),
            (EngineKind::Ladybird, true) => color!(0xf07272),
            (EngineKind::Ladybird, false) => color!(0xc23b3b),
        }
    }

    /// The whole window as glass: its one tint.
    pub fn frame(self) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style { background: self.glass.then(|| self.chrome.into()), text_color: Some(self.text), ..Default::default() }
    }

    pub fn chrome(self) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style {
            // Glass: one tint for the whole window (`frame`), nothing stacked on it.
            background: (!self.glass).then(|| self.chrome.into()),
            text_color: Some(self.text),
            ..Default::default()
        }
    }

    pub fn page(self) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style {
            // Glass: the page floats in the frame, and our own pages sit on the glass.
            background: (!self.glass).then(|| self.surface.into()),
            text_color: Some(self.text),
            ..Default::default()
        }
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
            border: Border::default().rounded(6),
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
            border: Border::default().rounded(6),
            shadow: Shadow::default(),
            snap: true,
        }
    }

    /// The engine pill in the address field, in the engine's colour.
    pub fn pill(self, engine: EngineKind) -> impl Fn(&Theme, button::Status) -> button::Style {
        move |_, status| {
            let c = self.engine(engine);
            button::Style {
                background: Some(c.scale_alpha(if status == button::Status::Hovered { 0.28 } else { 0.16 }).into()),
                text_color: c,
                border: Border::default().rounded(6),
                shadow: Shadow::default(),
                snap: true,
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
            let (background, mut border, shadow) = self.pane(18.0, if focused { 1.0 } else { 0.7 });
            if focused {
                border.color = self.accent.scale_alpha(0.8);
            }
            container::Style { background: Some(background), text_color: Some(self.text), border, shadow, snap: true }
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
            background: Background::Color(self.surface),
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
            let (background, border, shadow) = self.pane(12.0, 1.0);
            return container::Style { background: Some(background), border, shadow, ..Default::default() };
        }
        container::Style { background: Some(self.surface.into()), border: Border::default().rounded(8), ..Default::default() }
    }

    /// Side tabs opening (0 to 1) over the page.
    pub fn over_page(self, open: f32) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style {
            // Glass has no tint of its own there; over a page, words need one.
            background: self.glass.then(|| self.surface.scale_alpha(open).into()),
            shadow: Shadow { color: Color::BLACK.scale_alpha(if self.dark { 0.45 } else { 0.16 } * open), offset: Vector::new(3.0, 0.0), blur_radius: 18.0 },
            ..Default::default()
        }
    }

    pub fn popup_radius(self) -> f32 {
        if self.glass { 16.0 } else { 12.0 }
    }

    pub fn popup(self) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style {
            background: Some(self.surface.into()),
            text_color: Some(self.text),
            border: Border { color: self.border, width: 1.0, radius: self.popup_radius().into() },
            shadow: Shadow {
                color: Color::BLACK.scale_alpha(if self.dark { 0.5 } else { 0.18 }),
                offset: Vector::new(0.0, 6.0),
                blur_radius: 24.0,
            },
            snap: true,
        }
    }

    pub fn card(self) -> impl Fn(&Theme) -> container::Style {
        move |_| if self.glass {
            let (background, border, shadow) = self.pane(16.0, 0.6);
            container::Style { background: Some(background), text_color: Some(self.text), border, shadow, snap: true }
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
            // `surface` is solid but on its way in.
            background: Some(Color { a: alpha * if self.glass { 1.0 } else { self.surface.a }, ..self.surface }.into()),
            text_color: Some(self.text),
            border: Border { color: self.text.scale_alpha(0.08), width: 1.0, radius: radius.into() },
            ..Default::default()
        }
    }

    pub fn input_over(self) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
        move |theme, status| {
            let style = self.input()(theme, status);
            let background = Color { a: if matches!(status, text_input::Status::Focused { .. }) { 0.96 } else { 0.88 }, ..self.surface };
            text_input::Style { background: background.into(), border: Border { radius: 16.0.into(), ..style.border }, ..style }
        }
    }

    pub fn bar(self, color: Color) -> impl Fn(&Theme) -> container::Style {
        move |_| container::Style { background: Some(color.into()), ..Default::default() }
    }

    pub fn icon(color: Color) -> impl Fn(&Theme, svg::Status) -> svg::Style {
        move |_, _| svg::Style { color: Some(color) }
    }
}
