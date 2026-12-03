//! The settings page: what the listener chose, as `ui_settings.go` shows it.
//! A source brings settings of its own, which is how a plugin asks for what
//! it needs, such as the server it reads from.

use crate::home::heading;
use crate::settings::{Appearance, Language};
use crate::AppView;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::{Info, Setting};

pub(crate) fn render(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let mut children: Vec<AnyElement> = vec![
        heading(Some(view.t("Settings").into()), None, theme, view.lang),
        section(
            view.t("Appearance"),
            view.t("Light, dark, or whatever the system is set to."),
            h_flex()
                .gap_2()
                .children(Appearance::ALL.map(|appearance| choice(view, appearance, cx)))
                .into_any_element(),
            theme,
        ),
        section(
            view.t("Language"),
            view.t("The language the app speaks."),
            h_flex()
                .gap_2()
                .children(Language::ALL.map(|language| language_choice(view, language, cx)))
                .into_any_element(),
            theme,
        ),
    ];
    if !view.settings_error.is_empty() {
        children.push(
            div()
                .text_sm()
                .text_color(theme.danger)
                .child(view.settings_error.clone())
                .into_any_element(),
        );
    }
    // What each source needs, in the source's own words, translated by it.
    for index in 0..view.sources.len() {
        let info = &view.infos[index];
        if info.settings.is_empty() {
            continue;
        }
        children.push(source_block(view, index, info, theme, cx));
    }
    v_flex().gap_8().children(children).into_any_element()
}

/// One appearance, to take or to see is already taken.
fn choice(view: &AppView, appearance: Appearance, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.settings.appearance == appearance;
    Button::new(SharedString::from(format!(
        "appearance-{}",
        appearance.name()
    )))
    .label(crate::i18n::tr(view.lang, appearance.name()))
    .when(selected, |button| button.primary())
    .when(!selected, |button| button.ghost())
    .on_click(cx.listener(move |view, _, window, cx| {
        view.set_appearance(appearance, window, cx)
    }))
    .into_any_element()
}

/// One language, to take or to see is already taken.
fn language_choice(view: &AppView, language: Language, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.settings.language == language;
    Button::new(SharedString::from(format!(
        "language-{}",
        language.name(Language::English)
    )))
    .label(language.name(view.lang))
    .when(selected, |button| button.primary())
    .when(!selected, |button| button.ghost())
    .on_click(
        cx.listener(move |view, _, window, cx| view.set_language(language, window, cx)),
    )
    .into_any_element()
}

/// A source's settings, under its name.
fn source_block(
    view: &AppView,
    index: usize,
    info: &Info,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let rows: Vec<AnyElement> = info
        .settings
        .iter()
        .map(|setting| setting_row(view, index, setting, theme, cx))
        .collect();
    v_flex()
        .gap_3()
        .child(
            div()
                .text_size(px(19.))
                .font_bold()
                .text_color(theme.foreground)
                .child(info.name.clone()),
        )
        .children(rows)
        .into_any_element()
}

/// What a setting is, what it means, and the control for it.
fn setting_row(
    view: &AppView,
    index: usize,
    setting: &Setting,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let control = match setting.kind.as_deref().unwrap_or("text") {
        "boolean" => boolean_control(view, index, setting, cx),
        "select" => select_control(view, index, setting, cx),
        _ => text_control(view, index, setting),
    };
    let mut detail = setting.help.clone().unwrap_or_default();
    if let Some(link) = &setting.link {
        if !detail.is_empty() {
            detail.push_str(" · ");
        }
        detail.push_str(link);
    }
    section(&setting.label, &detail, control, theme)
}

/// A text or password setting, in the field made for it.
fn text_control(view: &AppView, index: usize, setting: &Setting) -> AnyElement {
    match view.setting_input(index, &setting.key) {
        Some(input) => Input::new(input).w(px(240.)).into_any_element(),
        None => div().into_any_element(),
    }
}

/// A setting that is on or off.
fn boolean_control(
    view: &AppView,
    index: usize,
    setting: &Setting,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let key = setting.key.clone();
    let on = view.sources[index].setting(&key) == "true";
    Button::new(SharedString::from(format!("setting-{index}-{key}")))
        .label(if on { view.t("On") } else { view.t("Off") })
        .when(on, |button| button.primary())
        .when(!on, |button| button.ghost())
        .on_click(cx.listener(move |view, _, _, cx| {
            let value = if on { "false" } else { "true" };
            view.save_setting(index, &key, value, cx)
        }))
        .into_any_element()
}

/// A setting chosen from its options, each shown by its own label.
fn select_control(
    view: &AppView,
    index: usize,
    setting: &Setting,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let current = view.sources[index].setting(&setting.key);
    let key = setting.key.clone();
    let options: Vec<AnyElement> = setting
        .options
        .iter()
        .enumerate()
        .map(|(position, option)| {
            let selected = current == option.value;
            let value = option.value.clone();
            let key = key.clone();
            Button::new(SharedString::from(format!(
                "setting-{index}-{key}-{position}"
            )))
            .label(option.label.clone())
            .when(selected, |button| button.primary())
            .when(!selected, |button| button.ghost())
            .on_click(cx.listener(move |view, _, _, cx| {
                view.save_setting(index, &key, &value, cx)
            }))
            .into_any_element()
        })
        .collect();
    h_flex().gap_1().children(options).into_any_element()
}

/// A choice's name and what it means, with the control to take it.
fn section(title: &str, detail: &str, control: AnyElement, theme: &Theme) -> AnyElement {
    let hover = theme.muted;
    h_flex()
        .items_center()
        .gap_6()
        .px(px(14.))
        .py(px(12.))
        .rounded(px(10.))
        .hover(move |row| row.bg(hover))
        .child(
            v_flex()
                .flex_1()
                .gap_1()
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(detail.to_string()),
                ),
        )
        .child(control)
        .into_any_element()
}
