//! Settings: appearance and language (this session), and the keyboard reference.
//! Composed only from the `ui` layer; theme swatches show each theme's own
//! colors as data.
use crate::*;
mod custom_theme;
mod daemon;
mod material;
pub(crate) use daemon::{set_agent_maintain_project, watch};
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

/// One theme: a card previewing the theme's own floor, text, accent and
/// status colors (data, in the current light or dark mode), and its name.
fn theme_choice(model: Signal<Model>, theme: ThemeId) -> impl IntoElement {
    // Only what the preview shows: the mode and (for Custom) the seeds.
    let shown = computed(move || {
        let live_custom = if theme == ThemeId::Custom {
            tokens::custom_preview()
        } else {
            None
        };
        model.with(|m| {
            let custom = live_custom.unwrap_or(m.custom_theme);
            theme.colors(&custom, tokens::is_dark(m), false)
        })
    });
    let preview = dynamic(move || {
        let p = shown.get();
        let c = |v: u32| AdaptiveColor::rgb(v, v);
        let dot = move |v: u32| {
            view()
                .size(px(scale::disc::DOT))
                .rounded(px(scale::radius::PILL))
                .bg(c(v))
        };
        view()
            .w_full()
            .h(px(64.0))
            .p_2()
            .gap_2()
            .justify_between()
            .bg(c(p.background))
            .child(
                text("Aa")
                    .font_family(crate::ui::fonts::UI_MONO)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scale::text::sized(scale::text::BODY))
                    .text_color(c(p.text)),
            )
            .child(
                view()
                    .flex_row()
                    .gap_1p5()
                    .child(dot(p.accent))
                    .child(dot(p.success))
                    .child(dot(p.warning))
                    .child(dot(p.error))
                    .child(dot(p.muted)),
            )
            .into_element()
    });
    let name = model.with_untracked(|m| m.word(theme_name(theme)));
    ui::choice_card(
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
        model,
        name,
        preview,
        move || model.get().theme == theme,
        move || model.update(|m| m.theme = theme),
    )
}

fn style_choice(model: Signal<Model>) -> impl IntoElement {
    let tabs = VisualStyle::ALL
        .into_iter()
        .zip([
            ("settings.style.default", Msg::StyleDefault),
            ("settings.style.lanpath", Msg::StyleLanpath),
            ("settings.style.midnight", Msg::StyleMidnight),
            ("settings.style.minimal", Msg::StyleMinimal),
        ])
        .fold(
            tabs(model).spoken(word(model, Msg::VisualStyle)),
            |list, (style, (id, label))| {
                list.add_fn_id(
                    id,
                    word(model, label),
                    move || model.with(|m| m.visual_style == style),
                    move || model.update(|m| m.visual_style = style),
                )
            },
        );
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            text(word(model, Msg::VisualStyle))
                .text_color(move || palette(model).text)
                .text_size(scale::text::sized(scale::text::BODY)),
        )
        .child(tabs)
}

pub(crate) fn appearance(model: Signal<Model>) -> impl IntoElement {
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
        .add(
            "English",
            move || model.get().locale == Locale::En,
            move || model.update(|m| m.locale = Locale::En),
        )
        .add(
            "简体中文",
            move || model.get().locale == Locale::ZhCn,
            move || model.update(|m| m.locale = Locale::ZhCn),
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
                    view().flex_row().flex_wrap().gap_2().children(
                        ThemeId::ALL
                            .into_iter()
                            .map(move |t| theme_choice(model, t)),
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
                            ui::switch(
                                model,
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
        .child(
            surface(model).child(
                view()
                    .gap_0()
                    .child(
                        setting_row(
                            model,
                            word(model, Msg::Keyboard),
                            button(model, "")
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
        .child(daemon::agent_trust_surface(model))
        .child(daemon::session_caps_surface(model))
}
