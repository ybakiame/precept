//! Settings: the custom theme's seed tiles, their anchored OKLCH
//! pickers, the colors they become in the current mode, and the lowest
//! contrast the derived theme reaches. Dragging previews the whole window;
//! a finished change saves once and chooses the custom theme.
use crate::*;
use precept_ui_core::{
    appearance::{Colors, CustomTheme, ThemeId, oklch},
    i18n::Msg,
};
use tokens::palette;
use ui::{ButtonSize, ButtonVariant, button, color::ColorEdit, scale};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Seed {
    Accent,
    Support,
    Background,
    Text,
}
impl Seed {
    const ALL: [Self; 4] = [Self::Accent, Self::Support, Self::Background, Self::Text];
    fn word(self) -> Msg {
        match self {
            Self::Accent => Msg::SeedAccent,
            Self::Support => Msg::SeedSupport,
            Self::Background => Msg::SeedBackground,
            Self::Text => Msg::SeedText,
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Accent => "custom-seed-accent",
            Self::Support => "custom-seed-support",
            Self::Background => "custom-seed-background",
            Self::Text => "custom-seed-text",
        }
    }
    fn get(self, t: &CustomTheme) -> u32 {
        match self {
            Self::Accent => t.accent,
            Self::Support => t.support.unwrap_or(t.accent),
            Self::Background => t.background,
            Self::Text => t.text,
        }
    }
    fn set(self, t: &mut CustomTheme, rgb: u32) {
        match self {
            Self::Accent => t.accent = rgb,
            Self::Support => t.support = Some(rgb),
            Self::Background => t.background = rgb,
            Self::Text => t.text = rgb,
        }
    }
    /// The role the seed becomes.
    fn shown(self, c: &Colors) -> u32 {
        match self {
            Self::Accent => c.accent,
            Self::Support => c.inset,
            Self::Background => c.background,
            Self::Text => c.text,
        }
    }
}

/// The seeds shown now: the live uncommitted preview, else the saved ones.
fn seeds(m: &Model) -> CustomTheme {
    tokens::custom_preview().unwrap_or(m.custom_theme)
}
/// The custom theme's colors in the mode the window shows.
fn derived(m: &Model) -> Colors {
    ThemeId::Custom.colors(&seeds(m), tokens::is_dark(m), false)
}
fn rgb(v: u32) -> AdaptiveColor {
    AdaptiveColor::rgb(v, v)
}
fn oklch_text(v: u32) -> String {
    let c = oklch::oklch(v);
    format!("oklch({:.0}% {:.3} {:.0})", c.l * 100.0, c.c, c.h)
}

fn seed_picker(model: Signal<Model>, colors: Memo<Colors>, seed: Seed) -> impl IntoElement {
    let title = move || model.with(|m| m.word(seed.word())).into();
    // A drag reports more moves than the display shows frames; the window
    // re-themes at most once per frame, with the latest color.
    let preview = shared_ui::picker::frame_preview(|next| tokens::set_custom_preview(Some(next)));
    view().flex_1().min_w_0().child(ui::color_picker(
        model,
        move |open, anchor| {
            ui::color::seed_tile(
                model,
                seed.id(),
                open,
                title,
                move || model.with(|m| oklch_text(seed.get(&seeds(m)))),
                move || {
                    model.with(|m| {
                        m.word(Msg::SeedShownAs)
                            .replace("{color}", &oklch::hex(seed.shown(&colors.get())))
                    })
                },
                move || rgb(seed.shown(&colors.get())),
            )
            .element_ref(&anchor)
        },
        title,
        move || model.with(|m| oklch::hex(seed.get(&m.custom_theme))),
        move || {
            model.with(|m| {
                ThemeId::PRESETS
                    .into_iter()
                    .map(|preset| {
                        let color = seed.get(&preset_seeds(m, preset));
                        (rgb(color).light, m.word(super::theme_name(preset)).into())
                    })
                    .collect()
            })
        },
        move |edit| match edit {
            ColorEdit::Preview(color) => {
                let mut next = model.with_untracked(|m| m.custom_theme);
                seed.set(&mut next, ui::color::seed_rgb(color));
                preview(Some(next));
            }
            ColorEdit::Commit(color, _) => {
                preview(None);
                model.update(|m| {
                    seed.set(&mut m.custom_theme, ui::color::seed_rgb(color));
                    m.select_theme(ThemeId::Custom);
                });
                tokens::set_custom_preview(None);
            }
            ColorEdit::Dismiss => {
                preview(None);
                tokens::set_custom_preview(None);
            }
        },
    ))
}

/// The lowest contrast of text, secondary text and accent over the surfaces.
fn readability(model: Signal<Model>, colors: Memo<Colors>) -> impl IntoElement {
    text(move || {
        let m = model.get();
        let c = colors.get();
        let surfaces = [c.background, c.sidebar, c.panel, c.raised, c.inset];
        let least = |fg| format!("{:.1}", oklch::least(fg, &surfaces));
        m.word(Msg::CustomReadability)
            .replace("{text}", &least(c.text))
            .replace("{muted}", &least(c.muted))
            .replace("{accent}", &least(c.accent))
    })
    .test_id("custom-readability")
    .text_size(scale::text::sized(scale::text::CAPTION))
    .text_color(move || palette(model).muted)
}

/// The preset's accent, floor and text in the current light or dark mode.
fn preset_seeds(m: &Model, preset: ThemeId) -> CustomTheme {
    let c = preset.colors(&m.custom_theme, tokens::is_dark(m), false);
    CustomTheme {
        accent: c.accent,
        support: None,
        background: c.background,
        text: c.text,
    }
}

pub(super) fn custom_theme(model: Signal<Model>) -> impl IntoElement {
    cleanup(|| tokens::set_custom_preview(None));
    let presets = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            text(move || model.with(|m| m.word(Msg::CustomStartFrom)))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .children(ThemeId::PRESETS.map(|preset| {
            button(model, "")
                .label_fn(move || model.with(|m| m.word(super::theme_name(preset))).into())
                .spoken(move || {
                    model.with(|m| {
                        m.word(Msg::CustomStartFromTheme)
                            .replace("{theme}", m.word(super::theme_name(preset)))
                            .into()
                    })
                })
                .size(ButtonSize::Small)
                .on_press(move || {
                    tokens::set_custom_preview(None);
                    model.update(|m| {
                        m.custom_theme = preset_seeds(m, preset);
                        m.select_theme(ThemeId::Custom);
                    });
                })
        }));
    let theme = computed(move || model.with(|m| m.theme));
    let expanded = signal(theme.get_untracked() == ThemeId::Custom);
    effect(move || {
        if theme.get() == ThemeId::Custom {
            expanded.set(true);
        }
    });
    let colors = computed(move || model.with(derived));
    let body = view()
        .gap_3()
        .child(
            text(move || model.with(|m| m.word(Msg::CustomThemeHelp)))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(
            view()
                .grid()
                .grid_cols(|| if window().width.0 < 800. { 2u16 } else { 4 })
                .gap_2()
                .children(Seed::ALL.map(|seed| seed_picker(model, colors, seed))),
        )
        .child(
            ui::setting_row(
                model,
                super::word(model, Msg::AutoSupport),
                ui::switch_id(
                    model,
                    "custom-support-auto",
                    super::word(model, Msg::AutoSupport),
                    move || model.with(|m| m.custom_theme.support.is_none()),
                    || false,
                    move |linked| {
                        model.update(|m| {
                            m.custom_theme.support = (!linked).then_some(m.custom_theme.accent);
                            m.select_theme(ThemeId::Custom);
                        })
                    },
                ),
            )
            .divided(false),
        )
        .child(readability(model, colors))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(presets)
                .child(
                    button(model, "")
                        .label_fn(move || model.with(|m| m.word(Msg::CustomReset)).into())
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Ghost)
                        .icon(ui::icons::RESET)
                        .disabled(move || {
                            let m = model.get();
                            tokens::custom_preview().is_none()
                                && m.custom_theme == CustomTheme::default()
                        })
                        .on_press(move || {
                            tokens::set_custom_preview(None);
                            model.update(|m| m.custom_theme = CustomTheme::default())
                        }),
                ),
        );
    view()
        .pt_2()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .child(ui::disclosure(
            model,
            Some("custom-theme-toggle"),
            move || model.with(|m| m.word(Msg::CustomTheme)).into(),
            move || model.with(|m| m.word(Msg::CustomStartFrom)).into(),
            expanded,
            |_| {},
            body,
        ))
}
