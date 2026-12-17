//! Settings: appearance and language (this session), and the keyboard reference.
//! Composed only from the `ui` layer; theme swatches show each theme's own
//! colors as data.
use crate::*;
mod custom_theme;
pub(super) mod daemon;
mod material;
pub(crate) use daemon::{personal_trust, set_agent_maintain_project, watch};
use precept_ui_core::{
    appearance::{ColorMode, ThemeId, VisualStyle},
    i18n::{Locale, Msg},
};
use tokens::palette;
use ui::{button, scale, setting_row, surface, tabs};

fn note(model: Signal<Model>, key: Msg) -> impl IntoElement {
    text(move || model.with(|m| m.word(key)))
        .text_size(scale::text::sized(scale::text::CAPTION))
        .text_color(move || palette(model).muted)
}
fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.with(|m| m.word(key)).into()
}

fn theme_name(theme: ThemeId) -> Msg {
    match theme {
        ThemeId::Graphite => Msg::ThemeGraphite,
        ThemeId::Harbor => Msg::ThemeHarbor,
        ThemeId::Ledger => Msg::ThemeLedger,
        ThemeId::Instrument => Msg::ThemeInstrument,
        ThemeId::Lanpath => Msg::ThemeLanpath,
        ThemeId::Ocean => Msg::ThemeOcean,
        ThemeId::Teal => Msg::ThemeTeal,
        ThemeId::Custom => Msg::CustomTheme,
    }
}
fn set_mode(model: Signal<Model>, mode: ColorMode) {
    model.update(|m| {
        m.color_mode = mode;
        m.dark = mode != ColorMode::Light;
    });
    set_color_scheme(match mode {
        ColorMode::System => Appearance::System,
        ColorMode::Light => Appearance::Light,
        ColorMode::Dark => Appearance::Dark,
    });
}

/// The preview is presentation-only. Leaving, losing focus or closing the page restores the saved choice.
fn theme_choice(model: Signal<Model>, choice: Option<ThemeId>) -> impl IntoElement {
    let (id, label) = match choice {
        None => ("settings.theme.auto", Msg::FollowStyle),
        Some(theme) => (
            match theme {
                ThemeId::Graphite => "settings.theme.graphite",
                ThemeId::Harbor => "settings.theme.harbor",
                ThemeId::Ledger => "settings.theme.ledger",
                ThemeId::Instrument => "settings.theme.instrument",
                ThemeId::Lanpath => "settings.theme.lanpath",
                ThemeId::Ocean => "settings.theme.ocean",
                ThemeId::Teal => "settings.theme.teal",
                ThemeId::Custom => "settings.theme.custom",
            },
            theme_name(theme),
        ),
    };
    let key = computed(move || {
        model.with(|m| {
            (
                tokens::is_dark(m),
                choice.is_none().then_some(m.visual_style),
                (choice == Some(ThemeId::Custom))
                    .then(|| tokens::custom_preview().unwrap_or(m.custom_theme)),
            )
        })
    });
    let shown = computed(move || {
        let (dark, style, seeds) = key.get();
        match choice {
            Some(theme) => theme.colors(&seeds.unwrap_or_default(), dark, false),
            None => precept_ui_core::appearance::recommended(style.unwrap_or_default(), dark),
        }
    });
    let preview = dynamic(move || {
        let p = shown.get();
        let c = |v| AdaptiveColor::rgb(v, v);
        shared_ui::appearance::palette_card(
            c(p.background),
            c(p.text),
            [p.accent, p.success, p.warning, p.error, p.muted].map(c),
        )
    });
    let card = ui::choice_card(
        id,
        model,
        word(model, label),
        preview,
        move || model.with(|m| (!m.follow_style).then_some(m.theme) == choice),
        move || {
            tokens::end_palette_preview();
            model.update(|m| match choice {
                Some(theme) => m.select_theme(theme),
                None => m.follow_style_palette(),
            })
        },
    );
    view()
        .on_mouse_enter(move |_: &MouseEvent| tokens::preview_palette(choice))
        .on_mouse_leave(move |_: &MouseEvent| tokens::leave_palette(choice))
        .child(card)
}

fn style_choice(model: Signal<Model>) -> impl IntoElement {
    let styles = VisualStyle::ALL
        .into_iter()
        .zip([
            ("settings.style.default", Msg::StyleDefault),
            ("settings.style.lanpath", Msg::StyleLanpath),
            ("settings.style.midnight", Msg::StyleMidnight),
            ("settings.style.minimal", Msg::StyleMinimal),
        ])
        .map(move |(style, (id, label))| {
            let preview = dynamic(move || {
                let p = palette(model);
                shared_ui::appearance::miniature(style, [p.background, p.inset, p.primary, p.muted])
            });
            ui::choice_card(
                id,
                model,
                word(model, label),
                preview,
                move || model.with(|m| m.visual_style == style),
                move || model.update(|m| m.visual_style = style),
            )
        });
    view()
        .gap_2()
        .child(text(word(model, Msg::VisualStyle)).text_color(move || palette(model).text))
        .child(view().flex_row().flex_wrap().gap_2().children(styles))
}

pub(crate) fn appearance(model: Signal<Model>) -> impl IntoElement {
    use precept_ui_core::SettingsTab::*;
    let selected = computed(move || model.get().settings_tab);
    let mut bar = tabs(model);
    for (tab, key, id) in [
        (Appearance, Msg::Appearance, "settings.tab.appearance"),
        (Application, Msg::ApplicationTab, "settings.tab.application"),
        (Daemon, Msg::DaemonTab, "settings.tab.daemon"),
    ] {
        bar = bar.add_fn_id(
            id,
            word(model, key),
            move || selected.get() == tab,
            move || model.update(|m| m.settings_tab = tab),
        );
    }
    view().gap_4().child(bar).child(dynamic(move || {
        let tab = selected.get();
        untracked(|| match tab {
            Appearance => visuals(model).into_element(),
            Application => application(model).into_element(),
            Daemon => view()
                .gap_4()
                .child(daemon::session_caps_surface(model))
                .child(daemon::agent_trust_surface(model))
                .into_element(),
        })
    }))
}
fn visuals(model: Signal<Model>) -> impl IntoElement {
    cleanup(tokens::end_palette_preview);
    nsh_core::element::desktop::current_window().on_focus_change(|focused| {
        if !focused {
            tokens::end_palette_preview()
        }
    });
    let modes = tabs(model)
        .add_fn(
            word(model, Msg::System),
            move || model.get().color_mode == ColorMode::System,
            move || set_mode(model, ColorMode::System),
        )
        .add_fn(
            word(model, Msg::Light),
            move || model.get().color_mode == ColorMode::Light,
            move || set_mode(model, ColorMode::Light),
        )
        .add_fn(
            word(model, Msg::Dark),
            move || model.get().color_mode == ColorMode::Dark,
            move || set_mode(model, ColorMode::Dark),
        );
    // Body sizes in points; every type step follows in proportion.
    let text_sizes = precept_ui_core::appearance::text_size::STEPS
        .into_iter()
        .fold(
            tabs(model).spoken(word(model, Msg::TextSize)),
            |list, points| {
                list.add_fn_id(
                    format!("settings.text-size.{points}"),
                    move || points.to_string().into(),
                    move || model.get().text_size == points,
                    move || {
                        if model.get_untracked().text_size != points {
                            model.update(|m| m.text_size = points);
                        }
                    },
                )
            },
        );
    // Each language names itself, as language pickers do.
    let languages = tabs(model)
        .add_fn_id(
            "settings.language.system",
            word(model, Msg::System),
            move || model.with(|m| m.system_language),
            move || {
                model.update(|m| {
                    m.system_language = true;
                    m.locale = crate::system_language();
                })
            },
        )
        .add_fn_id(
            "settings.language.en",
            || "English".into(),
            move || model.with(|m| !m.system_language && m.locale == Locale::En),
            move || {
                model.update(|m| {
                    m.system_language = false;
                    m.locale = Locale::En;
                })
            },
        )
        .add_fn_id(
            "settings.language.zh-cn",
            || "简体中文".into(),
            move || model.with(|m| !m.system_language && m.locale == Locale::ZhCn),
            move || {
                model.update(|m| {
                    m.system_language = false;
                    m.locale = Locale::ZhCn;
                })
            },
        );
    view()
        .gap_4()
        .max_w(px(scale::layout::CONTENT))
        .child(
            surface(model)
                .title_fn(word(model, Msg::ThemeCollection))
                .child(style_choice(model))
                .child(note(model, Msg::ThemeHelp))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .child(theme_choice(model, None))
                        .children(
                            ThemeId::ALL
                                .into_iter()
                                .map(move |t| theme_choice(model, Some(t))),
                        ),
                )
                .child(custom_theme::custom_theme(model)),
        )
        .child(
            surface(model).title_fn(word(model, Msg::Appearance)).child(
                view()
                    .gap_0()
                    .child(setting_row(model, word(model, Msg::ColorMode), modes).divided(false))
                    .child(
                        setting_row(
                            model,
                            word(model, Msg::HighContrast),
                            // Two states: a switch.
                            ui::switch_id(
                                model,
                                "settings.high-contrast",
                                word(model, Msg::HighContrast),
                                move || model.get().high_contrast,
                                || false,
                                move |on| {
                                    if on != model.get_untracked().high_contrast {
                                        toggle_contrast(model)
                                    }
                                },
                            ),
                        )
                        .divided(true),
                    )
                    .child(
                        setting_row(model, word(model, Msg::TextSize), text_sizes)
                            .help(word(model, Msg::TextSizeHelp))
                            .divided(true),
                    )
                    .child(
                        setting_row(model, word(model, Msg::Language), languages)
                            .help(word(model, Msg::PlainData))
                            .divided(true),
                    )
                    .child(material::window_material(model)),
            ),
        )
}
fn application(model: Signal<Model>) -> impl IntoElement {
    view().child(
        surface(model).child(
            view()
                .gap_0()
                .child(
                    setting_row(
                        model,
                        word(model, Msg::Keyboard),
                        button(model, "")
                            .test_id("settings.shortcuts")
                            .label_fn(word(model, Msg::KeysOpenPanel))
                            .icon(ui::icons::KEYBOARD)
                            .on_press(move || crate::shortcuts::open(model)),
                    )
                    .help(word(model, Msg::KeysSettingsHelp))
                    .divided(false),
                )
                .child(super::updates::row(model, true)),
        ),
    )
}
