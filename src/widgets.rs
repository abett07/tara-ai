//! Native, state-independent pieces for a chat workspace.
use crate::theme::{BODY, ChatSurfaces};

/// Message hover actions (reaction/reply/more) touch size.
pub const HOVER_ACTION_SIZE: f32 = crate::theme::TOUCH_TARGET;
use rune::{El, Icon, Span, col, el, icon, rich, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

// Original 24-point outline symbols. No reference artwork is embedded.
macro_rules! symbol { ($name:ident,$path:literal) => { pub static $name: Icon = Icon { name: stringify!($name), view:24.0, body: concat!(r#"<g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#, $path, "</g>") }; }; }
symbol!(
    CHAT,
    r#"<path d="M21 11c0 5-4 8-9 8-2 0-3 0-5-1l-4 2 1-5c-1-1-1-2-1-4 0-5 4-8 9-8s9 3 9 8Z"/>"#
);
symbol!(
    NOTE,
    r#"<rect x="6" y="3" width="15" height="18" rx="2"/><path d="M3 7v13c0 1 1 1 3 1M10 7h7M10 11h4M10 15h4"/>"#
);
symbol!(
    BULB,
    r#"<path d="M8 17c0-3-3-4-3-8a7 7 0 0 1 14 0c0 4-3 5-3 8ZM9 20h6M10 23h4"/>"#
);
symbol!(
    CHECK,
    r#"<rect x="4" y="3" width="16" height="18" rx="3"/><path d="m8 12 3 3 5-7"/>"#
);
symbol!(
    SHAPES,
    r#"<path d="m7 2 4 5-4 4-4-4ZM15 10l3-7 4 7Z"/><rect x="3" y="15" width="7" height="7" rx="1"/><circle cx="18" cy="18" r="4"/>"#
);
symbol!(
    COMPUTER,
    r#"<rect x="3" y="4" width="18" height="13" rx="2"/><path d="M12 17v4M8 21h8"/>"#
);
symbol!(MENU, r#"<path d="M4 7h16M4 16h16"/>"#);
symbol!(PLUS, r#"<path d="M12 5v14M5 12h14"/>"#);
symbol!(
    MORE,
    r#"<circle cx="5" cy="12" r=".7"/><circle cx="12" cy="12" r=".7"/><circle cx="19" cy="12" r=".7"/>"#
);
symbol!(
    PHONE,
    r#"<path d="m5 3 4 5-2 3c2 3 3 4 6 6l3-2 5 4-2 3C10 23 1 14 2 6Z"/>"#
);
symbol!(
    GIFT,
    r#"<rect x="4" y="10" width="16" height="11" rx="1"/><path d="M3 6h18v4H3ZM12 6v15M12 6C5 7 5 0 9 2l3 4c7 1 7-6 3-4Z"/>"#
);
symbol!(
    MIC,
    r#"<rect x="9" y="2" width="6" height="13" rx="3"/><path d="M6 10v2a6 6 0 0 0 12 0v-2M12 18v4M9 22h6"/>"#
);
symbol!(
    SMILE,
    r#"<circle cx="12" cy="12" r="9"/><path d="M8 14q4 5 8 0M8 8h.1M16 8h.1"/>"#
);
symbol!(
    REPLY,
    r#"<path d="m10 5-7 6 7 6v-4c5 0 8 2 11 6-1-8-4-10-11-10Z"/>"#
);
symbol!(
    LIST,
    r#"<path d="M8 6h13M8 12h13M8 18h13M3 6h1M3 12h1M3 18h1"/>"#
);
symbol!(
    SHIELD,
    r#"<path d="m12 2 8 3v6c0 6-8 11-8 11S4 17 4 11V5ZM8 11l3 3 5-6"/>"#
);
symbol!(
    MAIL,
    r#"<rect x="3" y="5" width="18" height="14" rx="2"/><path d="m3 5 9 8 9-8M3 19l6-8M21 19l-6-8"/>"#
);
symbol!(
    SUN,
    r#"<circle cx="12" cy="12" r="4"/><path d="M12 1v3M12 20v3M1 12h3M20 12h3M4 4l2 2M18 18l2 2M4 20l2-2M18 6l2-2"/>"#
);

pub fn icon_action(glyph: &'static Icon, label: &str) -> IconButton {
    IconButton::from_el_with(move |ink| icon(glyph, 20.0).color(ink))
        .variant(IconButtonVariant::Ghost)
        .label(label)
        .help(label)
        .press_on_return(true)
}
pub fn horizontal_rule(kit: &Kit) -> El {
    el().w_full().h(1.0).fill(kit.c.border_base).a11y_hidden()
}
pub fn status_badge(label: &str, kit: &Kit) -> El {
    text(label).font(kit.ty.small).color(kit.c.text_muted)
}
symbol!(PENCIL, r#"<path d="m4 16-1 5 5-1L20 8l-4-4ZM14 6l4 4"/>"#);
symbol!(
    FINGERPRINT,
    r#"<path d="M4 12a8 8 0 0 1 16 0v4M7 16v-4a5 5 0 0 1 10 0v7M10 20v-8a2 2 0 0 1 4 0v9"/>"#
);
symbol!(
    HEART,
    r#"<path d="M12 20 4 12C-1 5 7 1 12 7c5-6 13-2 8 5Z"/>"#
);
symbol!(FOLDER, r#"<path d="M3 6h7l2 3h9v11H3Z"/>"#);
symbol!(
    DOWNLOAD,
    r#"<path d="M12 3v13m-5-5 5 5 5-5M4 13v8h16v-8"/>"#
);
pub fn profile_avatar(state: &crate::app::State, size: f32, _kit: &Kit) -> El {
    if state.dialog != crate::app::Dialog::AvatarStudio
        && let Some(selection) = state.profile.character
        && let Some(pixels) = state.live_avatar(selection)
    {
        return el()
            .size(size, size)
            .pixels_fit(pixels, rune::SurfaceFit::Fit)
            .a11y_hidden();
    }
    if state
        .profile
        .character
        .is_some_and(|s| s.shape == crate::avatar3d::MAYA)
    {
        return el()
            .size(size, size)
            .radius(size / 2.0)
            .pixels_fit(
                &crate::avatar3d::thumbnails()[crate::avatar3d::MAYA],
                rune::SurfaceFit::Fit,
            )
            .a11y_hidden();
    }
    if let Some(pixels) = &state.profile.pixels {
        return el()
            .size(size, size)
            .radius(size / 2.0)
            .pixels_fit(pixels, rune::SurfaceFit::Fill)
            .a11y_hidden();
    }
    let pixels = crate::profile::default_avatar();
    el().size(size, size)
        .radius(size / 2.0)
        .pixels_fit(pixels, rune::SurfaceFit::Fill)
        .a11y_hidden()
}

pub fn framed_profile_avatar(state: &crate::app::State, size: f32, kit: &Kit) -> El {
    el().size(size, size)
        .radius(size / 2.)
        .fill(state.presentation.avatar_backdrop.color(kit))
        .center()
        .child(profile_avatar(state, (size - 8.).max(24.), kit))
}
pub fn avatar(size: f32, kit: &Kit) -> El {
    el().size(size, size)
        .radius(size / 2.0)
        .border(1.0, kit.c.border_base)
        .fill(kit.c.page)
        .center()
        .child(
            el().size(size * 0.42, size * 0.42)
                .radius(size * 0.21)
                .border(1.0, kit.c.border_base)
                .child(
                    el().size(size * 0.16, size * 0.08)
                        .radius(size * 0.04)
                        .fill(kit.c.layer_02)
                        .absolute(size * 0.12, size * 0.16),
                ),
        )
        .a11y_hidden()
}
#[derive(Clone, Copy)]
pub enum MessageSide {
    Outgoing,
    Incoming,
}

/// Minimal inline rich text, preserving all unmarked provider text verbatim.
fn styled_paragraph(body: &str, kit: &Kit) -> El {
    let mut plain = String::new();
    let mut spans = Vec::new();
    let mut rest = body;
    while !rest.is_empty() {
        let marker = if rest.starts_with("**") {
            Some(("**", false))
        } else if rest.starts_with('`') {
            Some(("`", true))
        } else {
            None
        };
        if let Some((mark, mono)) = marker
            && let Some(end) = rest[mark.len()..].find(mark)
        {
            let start = plain.len();
            plain.push_str(&rest[mark.len()..mark.len() + end]);
            spans.push(if mono {
                Span::new(start, plain.len()).mono()
            } else {
                Span::new(start, plain.len()).bold()
            });
            rest = &rest[mark.len() * 2 + end..];
            continue;
        }
        let ch = rest.chars().next().unwrap();
        plain.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    rich(plain, spans)
        .font(BODY)
        .color(kit.c.text_base)
        .w_full()
        .wrap_anywhere()
}
fn styled_body(body: &str, kit: &Kit) -> El {
    col()
        .w_full()
        .gap(8.0)
        .children(body.split("\n\n").map(|p| {
            if let Some(item) = p.strip_prefix("• ") {
                row()
                    .w_full()
                    .gap(8.0)
                    .child(text("•").font(BODY).color(kit.c.text_base))
                    .child(styled_paragraph(item, kit).grow(1.0).min_w(0.0))
            } else {
                styled_paragraph(p, kit)
            }
        }))
}
pub fn message_bubble(
    key: impl Into<String>,
    side: MessageSide,
    _label: &str,
    body: &str,
    kit: &Kit,
) -> El {
    message_bubble_sized(key, side, body, kit, 0.86)
}
pub fn message_bubble_sized(
    key: impl Into<String>,
    side: MessageSide,
    body: &str,
    kit: &Kit,
    fraction: f32,
) -> El {
    message_bubble_interactive(key, side, body, kit, fraction, false)
}
pub fn message_bubble_interactive(
    key: impl Into<String>,
    side: MessageSide,
    body: &str,
    kit: &Kit,
    fraction: f32,
    reacted: bool,
) -> El {
    message_bubble_colored(
        key,
        side,
        body,
        kit,
        fraction,
        reacted,
        crate::theme::ChatPalette::Blue,
    )
}

pub fn message_bubble_colored(
    key: impl Into<String>,
    side: MessageSide,
    body: &str,
    kit: &Kit,
    fraction: f32,
    reacted: bool,
    palette: crate::theme::ChatPalette,
) -> El {
    let key = key.into();
    let message_index = key
        .strip_prefix("message-")
        .and_then(|id| id.parse::<usize>().ok());
    let surfaces = ChatSurfaces::new(kit);
    let incoming = matches!(side, MessageSide::Incoming);
    let align = if incoming {
        row().justify_start()
    } else {
        row().justify_end()
    };
    let bubble = if incoming {
        col().w_frac(fraction).max_w(612.0)
    } else {
        col().max_w_frac(0.80)
    };
    let small_action = |glyph: &'static Icon, label: &str| {
        IconButton::from_el_with(move |ink| icon(glyph, 14.0).color(ink))
            .variant(IconButtonVariant::Ghost)
            .label(label)
            .help(label)
    };
    let actions = row()
        .gap(4.0)
        .h(HOVER_ACTION_SIZE)
        .child(
            small_action(
                if incoming { &SMILE } else { kit.glyph.copy },
                if incoming {
                    if reacted {
                        "Remove reaction"
                    } else {
                        "React to message"
                    }
                } else {
                    "Copy message"
                },
            )
            .on_press({
                let body = body.to_owned();
                move |state: &mut crate::app::State, tx: &mut rune::Tx| {
                    if incoming {
                        if let Some(index) = message_index {
                            state.toggle_message_reaction(index);
                        }
                    } else {
                        tx.copy(&body);
                    }
                }
            })
            .build(kit)
            .key(format!("{key}-reaction"))
            .size(HOVER_ACTION_SIZE, HOVER_ACTION_SIZE)
            .radius(HOVER_ACTION_SIZE / 2.0)
            .fill(if reacted { kit.c.layer_02 } else { kit.c.page }),
        )
        .child(
            small_action(&REPLY, "Reply to message")
                .on_press(move |s: &mut crate::app::State, tx: &mut rune::Tx| {
                    if let Some(index) = message_index {
                        s.reply_to_message(index);
                        tx.focus_when_shown("message-input", true);
                    }
                })
                .build(kit)
                .key(format!("{key}-reply"))
                .size(HOVER_ACTION_SIZE, HOVER_ACTION_SIZE),
        )
        .child(
            small_action(&MORE, "Message options")
                .on_press(move |s: &mut crate::app::State| {
                    if let Some(index) = message_index {
                        s.open_message_actions(index);
                    }
                })
                .build(kit)
                .key(format!("{key}-more"))
                .size(HOVER_ACTION_SIZE, HOVER_ACTION_SIZE),
        );
    align.key(&key).w_full().child(
        (if incoming {
            col().w_full().items_start()
        } else {
            col().w_full().items_end()
        })
        .gap(5.0)
        .max_w_frac(1.0)
        .child(
            bubble
                .key(format!("{key}-bubble"))
                .padding(15.0)
                .radius(22.0)
                .fill(if incoming {
                    surfaces.incoming
                } else {
                    palette.bubble(kit.dark)
                })
                .child(styled_body(body, kit)),
        )
        .child(actions),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn hover_action_touch_targets_at_least_44() {
        assert!(
            super::HOVER_ACTION_SIZE >= crate::theme::TOUCH_TARGET,
            "hover action size {} below 44",
            super::HOVER_ACTION_SIZE
        );
    }
}
