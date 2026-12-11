use std::sync::OnceLock;

use rune::{Color, TextStyle, color::hex};
use rune_kit::{Kit, PaletteFocus, PaletteSeed};

pub const WORDMARK: TextStyle = TextStyle::new(15.0, 650.0).lh(20.0);
pub const TITLE: TextStyle = TextStyle::new(24.0, 650.0).lh(32.0);
pub const BODY: TextStyle = TextStyle::new(15.0, 400.0).lh(22.0);
pub const WINDOW_SIZE: (f32, f32) = (1440.0, 900.0);
pub const MIN_WINDOW_SIZE: (f32, f32) = (360.0, 460.0);

pub struct ShellLayout {
    pub handheld: bool,
    pub compact: bool,
    pub rail_width: f32,
    pub sidebar_width: f32,
    pub activity_width: f32,
    pub gutter: f32,
}

impl ShellLayout {
    pub fn for_width(width: f32) -> Self {
        let handheld = width < 900.0;
        Self {
            handheld,
            compact: width < 1200.0,
            rail_width: 72.0,
            sidebar_width: 240.0,
            activity_width: if width >= 1000.0 { 360.0 } else { 288.0 },
            gutter: if handheld { 12.0 } else { 14.0 },
        }
    }
}

pub struct ChatSurfaces {
    pub incoming: Color,
    pub outgoing: Color,
    pub composer: Color,
}

impl ChatSurfaces {
    pub fn new(kit: &Kit) -> Self {
        if kit.dark {
            Self {
                incoming: ink("#292929"),
                outgoing: ink("#0878eb"),
                composer: ink("#303030"),
            }
        } else {
            Self {
                incoming: ink("#e9eaeb"),
                outgoing: ink("#b8dbfe"),
                composer: Color::WHITE,
            }
        }
    }
}

fn ink(value: &str) -> Color {
    hex(value).expect("valid theme color")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    System,
    Light,
    Dark,
}

impl Appearance {
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    pub fn from_label(label: &str) -> Self {
        match label {
            "Light" => Self::Light,
            "Dark" => Self::Dark,
            _ => Self::System,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }

    pub fn kit(self, system_dark: bool) -> &'static Kit {
        static LIGHT: OnceLock<Kit> = OnceLock::new();
        static DARK: OnceLock<Kit> = OnceLock::new();
        let dark = match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => system_dark,
        };
        if dark {
            DARK.get_or_init(|| build("#181818", "#f5f5f5", "#168bff"))
        } else {
            LIGHT.get_or_init(|| build("#fcfcfc", "#111112", "#0866d9"))
        }
    }
}

fn build(background: &str, foreground: &str, accent: &str) -> Kit {
    let mut kit = Kit::from_palette_focus(
        PaletteSeed {
            bg: ink(background),
            fg: ink(foreground),
            accent: ink(accent),
        },
        PaletteFocus::Accent,
    );
    if kit.dark {
        kit.c.page = ink("#181818");
        kit.c.bg_base = kit.c.page;
        kit.c.layer_01 = ink("#232323");
        kit.c.layer_02 = ink("#303030");
        kit.c.border_base = ink("#3b3b3b");
        kit.c.text_muted = ink("#a5a5a5");
        kit.c.icon_base = ink("#eeeeee");
        kit.c.icon_muted = ink("#a5a5a5");
        kit.c.bg_accent = ink("#168bff");
    } else {
        kit.c.page = ink("#fcfcfc");
        kit.c.bg_base = kit.c.page;
        kit.c.layer_01 = ink("#f3f4f5");
        kit.c.layer_02 = ink("#e9eaeb");
        kit.c.border_base = ink("#e1e1e3");
        kit.c.text_muted = ink("#77797e");
        kit.c.icon_base = ink("#202124");
        kit.c.icon_muted = ink("#77797e");
    }
    kit.c.bg_icon_button_contrast = ink("#0878eb");
    kit.c.submit_fg = Color::WHITE;
    kit.c.submit_icon = Color::WHITE;
    kit
}
