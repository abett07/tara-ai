//! Native preview of the reusable chat widgets without the app's storage or provider.
use muse_inspired::{
    theme::Appearance,
    widgets::{MessageSide, horizontal_rule, message_bubble, status_badge},
};
use rune::{AppSpec, Cx, El, col, text};
use rune_kit::{Button, ButtonVariant};

fn view(dark: &bool, _: &mut Cx<bool>) -> El {
    let appearance = if *dark {
        Appearance::Dark
    } else {
        Appearance::Light
    };
    let kit = appearance.kit(false);
    col()
        .w_full()
        .h_full()
        .padding(24.0)
        .gap(16.0)
        .fill(kit.c.page)
        .child(
            text("Stillroom UI gallery")
                .font(kit.ty.body_medium)
                .color(kit.c.text_base),
        )
        .child(status_badge("Offline preview", kit))
        .child(horizontal_rule(kit))
        .child(message_bubble(
            "assistant",
            MessageSide::Incoming,
            "Assistant",
            "A reusable incoming message.",
            kit,
        ))
        .child(message_bubble(
            "user",
            MessageSide::Outgoing,
            "You",
            "A reusable outgoing message.",
            kit,
        ))
        .child(
            Button::new("Switch theme")
                .variant(ButtonVariant::Outline)
                .press_on_return(true)
                .on_press(|dark: &mut bool| *dark = !*dark)
                .build(kit),
        )
}

fn main() {
    rune::run(AppSpec {
        scenes: &[("dark", |dark: &mut bool| *dark = true)],
        ..AppSpec::new("Stillroom UI gallery", (520.0, 340.0), bool::default, view)
    });
}
