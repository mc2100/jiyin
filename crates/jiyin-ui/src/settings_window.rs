//! The settings in a window of their own, as `ui_settings.go` opens them: the
//! pages down the left, the chosen page beside it, and the page's rows in a
//! card. The window is the app's: what is chosen here is what the app keeps,
//! and the app's own settings are read to draw it.

use crate::i18n;
use crate::settings::{Appearance, Language};
use crate::AppView;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::Setting;

/// The width of the list of pages down the left, as MyGo draws it.
const SIDEBAR_WIDTH: f32 = 200.;

/// One of a source's settings, as the page shows it now.
struct RowData {
    setting: Setting,
    value: String,
    input: Option<Entity<InputState>>,
}

/// A page of the settings window.
struct Page {
    /// The source this page sets up, and `None` for the app's own settings.
    source: Option<usize>,
    title: String,
    rows: Vec<RowData>,
}

pub struct SettingsWindow {
    /// The app whose settings these are: the one source of what is chosen.
    app: Entity<AppView>,
    /// Which page shows, in the order of `pages`.
    page: usize,
    /// The app notifies this window as what it chose changes.
    _app: Subscription,
}

impl SettingsWindow {
    pub fn new(app: Entity<AppView>, cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&app, |_, _, cx| cx.notify());
        Self {
            app,
            page: 0,
            _app: observed,
        }
    }

    /// The pages the window offers: the app's own settings, then each source
    /// that asks for any.
    fn pages(&self, cx: &Context<Self>) -> Vec<Page> {
        let app = self.app.read(cx);
        let lang = app.lang;
        let mut pages = vec![Page {
            source: None,
            title: i18n::tr(lang, "General").to_string(),
            rows: Vec::new(),
        }];
        for (index, info) in app.infos.iter().enumerate() {
            if info.settings.is_empty() {
                continue;
            }
            pages.push(Page {
                source: Some(index),
                title: info.name.clone(),
                rows: info
                    .settings
                    .iter()
                    .map(|setting| RowData {
                        setting: setting.clone(),
                        value: app.sources[index].setting(&setting.key),
                        input: app.setting_input(index, &setting.key).cloned(),
                    })
                    .collect(),
            });
        }
        pages
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let lang = self.app.read(cx).lang;
        let pages = self.pages(cx);
        self.page = self.page.min(pages.len().saturating_sub(1));
        let page = self.page;
        let title = pages[page].title.clone();

        let nav: Vec<AnyElement> = pages
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let selected = index == page;
                let icon = if item.source.is_some() {
                    IconName::Music
                } else {
                    IconName::Settings
                };
                let theme = theme.clone();
                div()
                    .id(("settings-page", index))
                    .h_flex()
                    .w_full()
                    .h(px(32.))
                    .px(px(9.))
                    .gap(px(9.))
                    .items_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.muted))
                    .when(!selected, |row| row.hover(|row| row.bg(theme.muted)))
                    .child(
                        Icon::new(icon)
                            .size(px(15.))
                            .text_color(if selected {
                                theme.primary
                            } else {
                                theme.muted_foreground
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .font_medium()
                            .text_color(theme.foreground)
                            .child(item.title.clone()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.page = index;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();

        let card = if page == 0 {
            self.general(&theme, lang, cx)
        } else {
            self.source_page(&pages[page], &theme, lang, cx)
        };
        let settings_error = self.app.read(cx).settings_error.clone();

        h_flex()
            .size_full()
            .bg(theme.background)
            .child(
                v_flex()
                    .w(px(SIDEBAR_WIDTH))
                    .h_full()
                    .flex_shrink_0()
                    .bg(theme.sidebar)
                    .border_r_1()
                    .border_color(theme.border)
                    .child(
                        // Under the window's buttons, as the main window's
                        // sidebar reaches up: where the pointer takes nothing,
                        // it moves the window.
                        div()
                            .h(px(50.))
                            .w_full()
                            .flex_shrink_0()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        v_flex()
                            .px(px(12.))
                            .pb(px(14.))
                            .gap(px(2.))
                            .children(nav),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        // The page's title in the strip the window buttons
                        // leave, which moves the window where nothing else
                        // does.
                        h_flex()
                            .h(px(crate::TOP_BAR_HEIGHT))
                            .w_full()
                            .flex_shrink_0()
                            .items_center()
                            .pl(px(28.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_bold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h_full()
                                    .window_control_area(WindowControlArea::Drag),
                            )
                            .child(close_button(&theme, cx)),
                    )
                    .child(
                        v_flex()
                            .id("settings-page")
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .px(px(28.))
                            .pt(px(24.))
                            .pb(px(32.))
                            .gap(px(8.))
                            .overflow_y_scrollbar()
                            .child(card)
                            .children((!settings_error.is_empty()).then(|| {
                                div()
                                    .text_size(px(13.))
                                    .text_color(theme.danger)
                                    .child(settings_error.clone())
                            })),
                    ),
            )
    }
}

impl SettingsWindow {
    /// The app's own settings: how it looks, and what it speaks.
    fn general(&self, theme: &Theme, lang: Language, cx: &mut Context<Self>) -> AnyElement {
        let (appearance, language) = {
            let app = self.app.read(cx);
            (app.settings.appearance, app.settings.language)
        };
        card(
            vec![
                row(
                    i18n::tr(lang, "Appearance"),
                    i18n::tr(lang, "Light, dark, or whatever the system is set to."),
                    h_flex()
                        .gap(px(8.))
                        .children(
                            Appearance::ALL
                                .map(|choice| self.appearance_button(choice, lang, appearance, cx)),
                        )
                        .into_any_element(),
                    theme,
                ),
                row(
                    i18n::tr(lang, "Language"),
                    i18n::tr(lang, "The language the app speaks."),
                    h_flex()
                        .gap(px(8.))
                        .children(
                            Language::ALL
                                .map(|choice| self.language_button(choice, lang, language, cx)),
                        )
                        .into_any_element(),
                    theme,
                ),
            ],
            theme,
        )
    }

    /// One appearance, to take or to see is already taken.
    fn appearance_button(
        &self,
        appearance: Appearance,
        lang: Language,
        current: Appearance,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = self.app.clone();
        Button::new(SharedString::from(format!(
            "settings-appearance-{}",
            appearance.name()
        )))
        .label(i18n::tr(lang, appearance.name()))
        .when(current == appearance, |button| button.primary())
        .when(current != appearance, |button| button.ghost())
        .on_click(cx.listener(move |_, _, window, cx| {
            app.update(cx, |view, cx| {
                view.set_appearance(appearance, window, cx)
            });
        }))
        .into_any_element()
    }

    /// One language, to take or to see is already taken.
    fn language_button(
        &self,
        language: Language,
        lang: Language,
        current: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = self.app.clone();
        Button::new(SharedString::from(format!(
            "settings-language-{}",
            language.name(Language::English)
        )))
        .label(language.name(lang))
        .when(current == language, |button| button.primary())
        .when(current != language, |button| button.ghost())
        .on_click(cx.listener(move |_, _, window, cx| {
            app.update(cx, |view, cx| view.set_language(language, window, cx));
        }))
        .into_any_element()
    }

    /// A source's settings, under the source's name in the list.
    fn source_page(
        &self,
        item: &Page,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(index) = item.source else {
            return div().into_any_element();
        };
        let rows: Vec<AnyElement> = item
            .rows
            .iter()
            .map(|data| {
                let setting = &data.setting;
                let control = match setting.kind.as_deref().unwrap_or("text") {
                    "boolean" => self.boolean_control(index, setting, &data.value, lang, cx),
                    "select" => self.select_control(index, setting, &data.value, cx),
                    _ => match &data.input {
                        Some(input) => Input::new(input).w(px(240.)).into_any_element(),
                        None => div().into_any_element(),
                    },
                };
                let mut detail = setting.help.clone().unwrap_or_default();
                if let Some(link) = &setting.link {
                    if !detail.is_empty() {
                        detail.push_str(" · ");
                    }
                    detail.push_str(link);
                }
                row(&setting.label, &detail, control, theme)
            })
            .collect();
        card(rows, theme)
    }

    /// A setting that is on or off.
    fn boolean_control(
        &self,
        index: usize,
        setting: &Setting,
        value: &str,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = setting.key.clone();
        let on = value == "true";
        let app = self.app.clone();
        Button::new(SharedString::from(format!("setting-{index}-{key}")))
            .label(i18n::tr(lang, if on { "On" } else { "Off" }))
            .when(on, |button| button.primary())
            .when(!on, |button| button.ghost())
            .on_click(cx.listener(move |_, _, _, cx| {
                let value = if on { "false" } else { "true" };
                app.update(cx, |view, cx| view.save_setting(index, &key, value, cx));
            }))
            .into_any_element()
    }

    /// A setting chosen from its options, each shown by its own label.
    fn select_control(
        &self,
        index: usize,
        setting: &Setting,
        current: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = setting.key.clone();
        let options: Vec<AnyElement> = setting
            .options
            .iter()
            .enumerate()
            .map(|(position, option)| {
                let selected = current == option.value;
                let value = option.value.clone();
                let key = key.clone();
                let app = self.app.clone();
                Button::new(SharedString::from(format!(
                    "setting-{index}-{key}-{position}"
                )))
                .label(option.label.clone())
                .when(selected, |button| button.primary())
                .when(!selected, |button| button.ghost())
                .on_click(cx.listener(move |_, _, _, cx| {
                    app.update(cx, |view, cx| view.save_setting(index, &key, &value, cx));
                }))
                .into_any_element()
            })
            .collect();
        h_flex().gap(px(4.)).children(options).into_any_element()
    }
}

/// The window's close button: the only one MyGo leaves its settings window.
fn close_button(theme: &Theme, cx: &mut Context<SettingsWindow>) -> AnyElement {
    let hover = theme.muted;
    let foreground = theme.muted_foreground;
    div()
        .id("settings-close")
        .h_full()
        .w(px(46.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |this| this.bg(hover))
        .window_control_area(WindowControlArea::Close)
        .when(!cfg!(windows), |this| {
            this.on_click(cx.listener(|_, _, window, _| window.remove_window()))
        })
        .child(
            Icon::new(IconName::WindowClose)
                .size(px(12.))
                .text_color(foreground),
        )
        .into_any_element()
}

/// A page's rows, in a card.
fn card(rows: Vec<AnyElement>, theme: &Theme) -> AnyElement {
    v_flex()
        .w_full()
        .rounded(px(12.))
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
        .children(rows)
        .into_any_element()
}

/// One setting: what it is, what it means, and the control for it.
fn row(label: &str, detail: &str, control: AnyElement, theme: &Theme) -> AnyElement {
    h_flex()
        .w_full()
        .min_h(px(48.))
        .px(px(16.))
        .py(px(12.))
        .gap(px(16.))
        .items_center()
        .border_b_1()
        .border_color(theme.border)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_medium()
                        .text_color(theme.foreground)
                        .child(label.to_string()),
                )
                .children((!detail.is_empty()).then(|| {
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(detail.to_string())
                })),
        )
        .child(control)
        .into_any_element()
}
