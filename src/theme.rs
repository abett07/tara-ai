use std::sync::OnceLock;

use rune::{Color, TextStyle, color::hex};
use rune_kit::{Kit, PaletteFocus, PaletteSeed};

pub const WORDMARK: TextStyle = TextStyle::new(15.0, 650.0).lh(20.0);
// Premium calm type scale (swarm2-1800 front-design spec):
// title 28/34, section 20/26, body-lg 16/24, body 15/22, meta 13/18,
// eyebrow 11/14 caps tracked +0.08em (tracking applied at call site).
pub const TITLE: TextStyle = TextStyle::new(28.0, 700.0).lh(34.0);
pub const SECTION: TextStyle = TextStyle::new(20.0, 650.0).lh(26.0);
pub const BODY_LG: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0);
pub const BODY: TextStyle = TextStyle::new(15.0, 400.0).lh(22.0);
pub const META: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);
pub const EYEBROW: TextStyle = TextStyle::new(11.0, 650.0).lh(14.0);
// Spacing scale 4/8/12/16/24/32/48 only; radius card 20, bubble 18,
// input 14, tile 16, chip/pill 999.
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const SPACE_XL: f32 = 24.0;
pub const SPACE_2XL: f32 = 32.0;
pub const SPACE_3XL: f32 = 48.0;
pub const RADIUS_SM: f32 = 14.0;
pub const RADIUS_MD: f32 = 18.0;
pub const RADIUS_LG: f32 = 20.0;
pub const RADIUS_TILE: f32 = 16.0;
pub const RADIUS_PILL: f32 = 999.0;
pub const TOUCH_TARGET: f32 = 44.0;
pub const MIN_TEXT_CONTRAST: f32 = 4.5;
// Accent for small text (feed topic, artifact eyebrow). The dark
// bg_accent #2f7bff is large-text/icon/focus only (4.24:1 on card
// #1f1f1f), so small accent text gets its own AA token: light
// #0866d9 (5.23:1 page #fcfcfc, 5.37:1 card #ffffff, 4.87:1 raised
// #f3f4f5), dark #168bff (5.41:1 page #141414, 4.84:1 card #1f1f1f).
pub const ACCENT_TEXT_LIGHT: &str = "#0866d9";
pub const ACCENT_TEXT_DARK: &str = "#168bff";

pub fn accent_text(kit: &Kit) -> Color {
    ink(if kit.dark {
        ACCENT_TEXT_DARK
    } else {
        ACCENT_TEXT_LIGHT
    })
}

/// WCAG contrast ratio between two `#rrggbb` colors.
pub fn contrast_ratio_hex(a: &str, b: &str) -> f32 {
    fn lum(v: &str) -> f32 {
        let h = v.trim_start_matches('#');
        let ch = |i: usize| {
            let c = u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f32 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(0) + 0.7152 * ch(2) + 0.0722 * ch(4)
    }
    let (hi, lo) = {
        let (x, y) = (lum(a), lum(b));
        if x >= y { (x, y) } else { (y, x) }
    };
    (hi + 0.05) / (lo + 0.05)
}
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
            gutter: if handheld { SPACE_LG } else { SPACE_XL },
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
                incoming: ink("#1f1f1f"),
                outgoing: ChatPalette::Blue.bubble(true),
                composer: ink("#2a2a2a"),
            }
        } else {
            Self {
                incoming: ink("#f3f4f5"),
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
            DARK.get_or_init(|| build("#141414", "#f5f5f5", "#2f7bff"))
        } else {
            LIGHT.get_or_init(|| build("#fcfcfc", "#171717", "#0866d9"))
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
        // Dark: page #141414, card #1f1f1f, raised #2a2a2a, single accent
        // #2f7bff. Border is the solid equivalent of #ffffff14 over the
        // card/page pair. Accent is for large text/icons/focus (>=3:1);
        // white-on-accent is 3.89:1, so submit keeps #0866d9 below (AA).
        kit.c.page = ink("#141414");
        kit.c.bg_base = kit.c.page;
        kit.c.layer_01 = ink("#1f1f1f");
        kit.c.layer_02 = ink("#2a2a2a");
        kit.c.border_base = ink("#2b2b2b");
        kit.c.text_muted = ink("#a8a8a8");
        kit.c.icon_base = ink("#f5f5f5");
        kit.c.icon_muted = ink("#a8a8a8");
        kit.c.bg_accent = ink("#2f7bff");
    } else {
        // Light: page #fcfcfc, card #ffffff, raised #f3f4f5, text #171717.
        // Accent stays #0866d9: #2f7bff fails AA under white submit text.
        kit.c.page = ink("#fcfcfc");
        kit.c.bg_base = kit.c.page;
        kit.c.layer_01 = ink("#ffffff");
        kit.c.layer_02 = ink("#f3f4f5");
        kit.c.border_base = ink("#e1e1e3");
        kit.c.text_muted = ink("#5f6368");
        kit.c.icon_base = ink("#202124");
        kit.c.icon_muted = ink("#5f6368");
    }
    kit.c.bg_icon_button_contrast = ink("#0866d9");
    kit.c.submit_fg = Color::WHITE;
    kit.c.submit_icon = Color::WHITE;
    kit
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn muted_text_meets_aa_on_all_surfaces() {
        for bg in ["#fcfcfc", "#ffffff", "#f3f4f5"] {
            assert!(
                contrast_ratio_hex("#5f6368", bg) >= MIN_TEXT_CONTRAST,
                "light muted on {bg}"
            );
        }
        for bg in ["#141414", "#1f1f1f", "#2a2a2a"] {
            assert!(
                contrast_ratio_hex("#a8a8a8", bg) >= MIN_TEXT_CONTRAST,
                "dark muted on {bg}"
            );
            assert!(
                contrast_ratio_hex("#f5f5f5", bg) >= MIN_TEXT_CONTRAST,
                "dark text on {bg}"
            );
        }
        for bg in ["#fcfcfc", "#ffffff", "#f3f4f5"] {
            assert!(
                contrast_ratio_hex("#171717", bg) >= MIN_TEXT_CONTRAST,
                "light text on {bg}"
            );
        }
        // Accent: large text/icons/focus only (>=3:1), never body text.
        assert!(contrast_ratio_hex("#2f7bff", "#141414") >= 3.0);
        assert!(contrast_ratio_hex("#2f7bff", "#1f1f1f") >= 3.0);
        assert!(contrast_ratio_hex("#ffffff", "#0866d9") >= MIN_TEXT_CONTRAST);
        // Small accent text (product feed topic / artifact eyebrow)
        // must meet AA on the page and card surfaces it sits on.
        for bg in ["#fcfcfc", "#ffffff", "#f3f4f5"] {
            assert!(
                contrast_ratio_hex(ACCENT_TEXT_LIGHT, bg) >= MIN_TEXT_CONTRAST,
                "light accent text on {bg}"
            );
        }
        for bg in ["#141414", "#1f1f1f"] {
            assert!(
                contrast_ratio_hex(ACCENT_TEXT_DARK, bg) >= MIN_TEXT_CONTRAST,
                "dark accent text on {bg}"
            );
        }
    }
    #[test]
    fn tokens_are_ordered() {
        assert!(
            SPACE_XS < SPACE_SM
                && SPACE_SM < SPACE_MD
                && SPACE_MD < SPACE_LG
                && SPACE_LG < SPACE_XL
                && SPACE_XL < SPACE_2XL
                && SPACE_2XL < SPACE_3XL
        );
        assert!(RADIUS_SM < RADIUS_TILE && RADIUS_TILE < RADIUS_MD && RADIUS_MD < RADIUS_LG);
        assert!(RADIUS_PILL > RADIUS_LG);
        assert!(TOUCH_TARGET >= 44.0);
    }
}
