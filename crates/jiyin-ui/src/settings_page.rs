//! The settings page: what the listener chose, as `ui_settings.go` shows it.

use crate::home::heading;
use crate::settings::Appearance;
use crate::AppView;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

pub(crate) fn render(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    v_flex()
        .gap_6()
        .child(heading(Some("Settings".into()), None, theme))
        .child(section(
            "Appearance",
            "Light, dark, or whatever the system is set to.",
            h_flex()
                .gap_2()
                .children(
                    Appearance::ALL.map(|appearance| choice(view, appearance, cx)),
                )
                .into_any_element(),
            theme,
        ))
        .into_any_element()
}

/// One appearance, to take or to see is already taken.
fn choice(view: &AppView, appearance: Appearance, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.settings.appearance == appearance;
    Button::new(SharedString::from(format!(
        "appearance-{}",
        appearance.name()
    )))
    .label(appearance.name())
    .when(selected, |button| button.primary())
    .when(!selected, |button| button.ghost())
    .on_click(
        cx.listener(move |view, _, window, cx| view.set_appearance(appearance, window, cx)),
    )
    .into_any_element()
}

/// A choice's name and what it means, with the control to take it.
fn section(
    title: &str,
    detail: &str,
    control: AnyElement,
    theme: &Theme,
) -> AnyElement {
    h_flex()
        .items_center()
        .gap_6()
        .child(
            v_flex()
                .flex_1()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(detail.to_string()),
                ),
        )
        .child(control)
        .into_any_element()
}
