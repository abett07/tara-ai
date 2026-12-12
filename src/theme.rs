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

/// Workspace appearance preferences. Each palette has a readable dark/light pair.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatPalette {
    #[default]
    Blue,
    Violet,
    Rose,
    Teal,
    Slate,
}
impl ChatPalette {
    pub const ALL: [Self; 5] = [
        Self::Blue,
        Self::Violet,
        Self::Rose,
        Self::Teal,
        Self::Slate,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Blue => "Blue",
            Self::Violet => "Violet",
            Self::Rose => "Rose",
            Self::Teal => "Teal",
            Self::Slate => "Slate",
        }
    }
    pub fn from_label(label: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|p| p.label() == label)
            .unwrap_or_default()
    }
    pub fn bubble(self, dark: bool) -> Color {
        ink(match (self, dark) {
            (Self::Blue, true) => "#145db2",
            (Self::Blue, false) => "#b8dbfe",
            (Self::Violet, true) => "#7044a8",
            (Self::Violet, false) => "#e1d1fb",
            (Self::Rose, true) => "#a63866",
            (Self::Rose, false) => "#f9d5e3",
            (Self::Teal, true) => "#176c68",
            (Self::Teal, false) => "#bce9e2",
            (Self::Slate, true) => "#536171",
            (Self::Slate, false) => "#d9e2ec",
        })
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AvatarScale {
    Small,
    #[default]
    Standard,
    Large,
}
impl AvatarScale {
    pub const ALL: [Self; 3] = [Self::Small, Self::Standard, Self::Large];
    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Standard => "Standard",
            Self::Large => "Large",
        }
    }
    pub fn from_label(label: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|v| v.label() == label)
            .unwrap_or_default()
    }
    pub fn header(self) -> f32 {
        match self {
            Self::Small => 36.,
            Self::Standard => 46.,
            Self::Large => 60.,
        }
    }
    pub fn profile(self) -> f32 {
        match self {
            Self::Small => 96.,
            Self::Standard => 128.,
            Self::Large => 144.,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AvatarBackdrop {
    #[default]
    System,
    Warm,
    Cool,
}
impl AvatarBackdrop {
    pub const ALL: [Self; 3] = [Self::System, Self::Warm, Self::Cool];
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Warm => "Warm",
            Self::Cool => "Cool",
        }
    }
    pub fn from_label(label: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|v| v.label() == label)
            .unwrap_or_default()
    }
    pub fn color(self, kit: &Kit) -> Color {
        match self {
            Self::System => kit.c.layer_01,
            Self::Warm => ink(if kit.dark { "#554138" } else { "#efddd0" }),
            Self::Cool => ink(if kit.dark { "#30465a" } else { "#d7e8f4" }),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presentation {
    pub palette: ChatPalette,
    pub avatar_scale: AvatarScale,
    pub avatar_backdrop: AvatarBackdrop,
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
                outgoing: ChatPalette::Blue.bubble(true),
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
