//! Settings: the custom theme's three seed colors, each with an inline OKLCH
//! picker, the color each becomes in the current mode, and the lowest
//! contrast the derived theme reaches. Dragging previews the whole window;
//! a finished change saves once and chooses the custom theme.
use crate::*;
use precept_ui_core::{
    appearance::{Colors, CustomTheme, ThemeId, oklch},
    i18n::Msg,
};
use tokens::palette;
use ui::{ButtonSize, ButtonVariant, button, scale};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Seed {
    Accent,
    Background,
    Text,
}
impl Seed {
    const ALL: [Self; 3] = [Self::Accent, Self::Background, Self::Text];
    fn word(self) -> Msg {
        match self {
            Self::Accent => Msg::SeedAccent,
            Self::Background => Msg::SeedBackground,
            Self::Text => Msg::SeedText,
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Accent => "custom-seed-accent",
            Self::Background => "custom-seed-background",
            Self::Text => "custom-seed-text",
        }
    }
    fn get(self, t: &CustomTheme) -> u32 {
        match self {
            Self::Accent => t.accent,
            Self::Background => t.background,
            Self::Text => t.text,
        }
    }
    fn set(self, t: &mut CustomTheme, rgb: u32) {
        match self {
            Self::Accent => t.accent = rgb,
            Self::Background => t.background = rgb,
            Self::Text => t.text = rgb,
        }
    }
    /// The role the seed becomes.
    fn shown(self, c: &Colors) -> u32 {
        match self {
            Self::Accent => c.accent,
            Self::Background => c.background,
            Self::Text => c.text,
        }
    }
}

/// The seeds shown now: the live uncommitted preview, else the saved ones.
fn seeds(m: &Model) -> CustomTheme {
    tokens::custom_preview()
        .or(m.custom_preview)
        .unwrap_or(m.custom_theme)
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

fn seed_row(model: Signal<Model>, open: Signal<Option<Seed>>, seed: Seed) -> impl IntoElement {
    // The exact text the picker reported while dragging or uncommitted (hex would round it).
    let dragged = signal(None::<String>);
    let is_open = move || open.get() == Some(seed);
    let cancel_draft = move || {
        dragged.set(None);
        tokens::set_custom_preview(None);
        if model.get_untracked().custom_preview.is_some() {
            model.update(|m| m.custom_preview = None);
        }
        open.set(None);
    };
    let apply_draft = move || {
        let preview = tokens::custom_preview();
        dragged.set(None);
        tokens::set_custom_preview(None);
        if let Some(next) = preview {
            model.update(|m| {
                m.custom_theme = next;
                m.custom_preview = None;
                m.theme = ThemeId::Custom;
            });
        }
        open.set(None);
    };
    let row = view()
        .flex_row()
        .items_center()
        .gap_3()
        // Ringed in `border`: a background seed is close to the floor.
        .child(
            view()
                .p_0p5()
                .rounded(px(scale::radius::PILL))
                .border_1()
                .border_color(move || palette(model).border)
                .child(ui::color_dot(
                    move || rgb(seed.get(&seeds(&model.get()))),
                    22.0,
                )),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    text(move || model.get().word(seed.word()))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || palette(model).text),
                )
                .child(
                    text(move || oklch_text(seed.get(&seeds(&model.get()))))
                        .font_family(crate::ui::fonts::UI_MONO)
                        .text_size(px(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1p5()
                .child(ui::color_dot(
                    move || rgb(seed.shown(&derived(&model.get()))),
                    scale::disc::DOT,
                ))
                .child(
                    text(move || {
                        let m = model.get();
                        m.word(Msg::SeedShownAs)
                            .replace("{color}", &oklch::hex(seed.shown(&derived(&m))))
                    })
                    .text_size(px(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
                ),
        )
        .child(
            button(model, "")
                .test_id(seed.id())
                .label_fn(move || {
                    model
                        .get()
                        .word(if is_open() {
                            Msg::TagColorDone
                        } else {
                            Msg::TagColorChange
                        })
                        .into()
                })
                .spoken(move || {
                    let m = model.get();
                    m.word(Msg::SeedChangeOf)
                        .replace("{role}", m.word(seed.word()))
                        .into()
                })
                .size(ButtonSize::Small)
                .selected(is_open)
                .on_press(move || {
                    if open.get_untracked() == Some(seed) {
                        apply_draft();
                    } else {
                        cancel_draft();
                        open.set(Some(seed));
                    }
                }),
        );
    let picker = move || {
        let grow = ui::motion::arrive(0.0);
        let stage = move |css: String| {
            let Some(value) = ui::css_rgb(&css) else {
                return;
            };
            dragged.set(Some(css));
            let mut next = model.with_untracked(seeds);
            seed.set(&mut next, value);
            tokens::set_custom_preview(Some(next));
        };
        view()
            .p_3()
            .gap_3()
            .rounded(px(scale::radius::CONTAINER))
            .bg(move || palette(model).inset)
            .bind_motion(&grow)
            .child(ui::color_picker(
                model,
                move || model.get().word(seed.word()).into(),
                move || {
                    dragged
                        .get()
                        .unwrap_or_else(|| oklch::hex(seed.get(&seeds(&model.get()))))
                },
                stage,
                stage,
            ))
            .child(
                view()
                    .flex_row()
                    .justify_end()
                    .gap_2()
                    .child(
                        button(model, "")
                            .test_id("custom-seed-cancel")
                            .label_fn(move || model.get().word(Msg::Cancel).into())
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Ghost)
                            .on_press(cancel_draft),
                    )
                    .child(
                        button(model, "")
                            .test_id("custom-seed-apply")
                            .label_fn(move || model.get().word(Msg::OperatorCommit).into())
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Primary)
                            .on_press(apply_draft),
                    ),
            )
    };
    view().gap_2().child(row).child(when(is_open, picker))
}

/// The lowest contrast of text, secondary text and accent over the surfaces.
fn readability(model: Signal<Model>) -> impl IntoElement {
    text(move || {
        let m = model.get();
        let c = derived(&m);
        let surfaces = [c.background, c.sidebar, c.panel, c.raised, c.inset];
        let least = |fg| format!("{:.1}", oklch::least(fg, &surfaces));
        m.word(Msg::CustomReadability)
            .replace("{text}", &least(c.text))
            .replace("{muted}", &least(c.muted))
            .replace("{accent}", &least(c.accent))
    })
    .test_id("custom-readability")
    .text_size(px(scale::text::CAPTION))
    .text_color(move || palette(model).muted)
}

/// Seeds from a preset as the window shows it now: its accent, floor and text.
fn start_from(model: Signal<Model>, preset: ThemeId) {
    tokens::set_custom_preview(None);
    model.update(|m| {
        let c = preset.colors(&m.custom_theme, tokens::is_dark(m), false);
        m.custom_theme = CustomTheme {
            accent: c.accent,
            background: c.background,
            text: c.text,
        };
        m.custom_preview = None;
        m.theme = ThemeId::Custom;
    });
}

pub(super) fn custom_theme(model: Signal<Model>) -> impl IntoElement {
    let open = signal(None::<Seed>);
    cleanup(|| tokens::set_custom_preview(None));
    let presets = ThemeId::PRESETS.into_iter().fold(
        view().flex_row().flex_wrap().items_center().gap_2().child(
            text(move || model.get().word(Msg::CustomStartFrom))
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        ),
        |row, preset| {
            row.child(
                button(model, preset.name())
                    .spoken(move || {
                        format!(
                            "{} {}",
                            model.get().word(Msg::CustomStartFrom),
                            preset.name()
                        )
                        .into()
                    })
                    .size(ButtonSize::Small)
                    .on_press(move || {
                        open.set(None);
                        start_from(model, preset);
                    }),
            )
        },
    );
    let expanded = signal(model.get_untracked().theme == ThemeId::Custom);
    effect(move || {
        if model.get().theme == ThemeId::Custom {
            expanded.set(true);
        }
    });
    let header = view()
        .test_id("custom-theme-toggle")
        .role(AccessibilityRole::Button)
        .label(move || {
            let m = model.get();
            format!(
                "{} — {}",
                m.word(Msg::CustomTheme),
                m.word(Msg::CustomStartFrom)
            )
        })
        .accessibility_state(move || AccessibilityState {
            expanded: Some(expanded.get()),
            ..Default::default()
        })
        .on_press(move || expanded.set(!expanded.get_untracked()))
        .flex_row()
        .items_center()
        .gap_2()
        .px_2()
        .py_1p5()
        .rounded(px(scale::radius::CONTROL))
        .transition_colors()
        .duration(ui::motion::ms(ui::motion::FAST))
        .hover(move |s| s.bg(palette(model).hairline))
        .focus(move |s| {
            s.ring(px(2.0))
                .ring_color(palette(model).primary.opacity(0.55))
        })
        .child(
            view()
                .text_color(move || palette(model).muted)
                .rotate(move || {
                    Radians(if expanded.get() {
                        std::f32::consts::FRAC_PI_2
                    } else {
                        0.0
                    })
                })
                .transition_transform()
                .duration(ui::motion::ms(ui::motion::FAST))
                .child(ui::icon::glyph("M9 6L15 12L9 18", scale::icon::SM)),
        )
        .child(
            text(move || model.get().word(Msg::CustomTheme))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(scale::text::SUBTITLE)),
        )
        .child(
            text(move || {
                if expanded.get() {
                    SharedString::default()
                } else {
                    model.get().word(Msg::CustomStartFrom).into()
                }
            })
            .flex_1()
            .text_size(px(scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        );
    let header = ui::motion::feedback(header);
    let body = view()
        .pt_3()
        .gap_3()
        .child(
            text(move || model.get().word(Msg::CustomThemeHelp))
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(
            view()
                .gap_3()
                .children(Seed::ALL.map(|seed| seed_row(model, open, seed))),
        )
        .child(readability(model))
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
                        .label_fn(move || model.get().word(Msg::CustomReset).into())
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Ghost)
                        .icon(ui::icons::RESET)
                        .disabled(move || {
                            let m = model.get();
                            tokens::custom_preview().is_none()
                                && m.custom_theme == CustomTheme::default()
                        })
                        .on_press(move || {
                            open.set(None);
                            tokens::set_custom_preview(None);
                            model.update(|m| {
                                m.custom_theme = CustomTheme::default();
                                m.custom_preview = None;
                            })
                        }),
                ),
        );
    view()
        .pt_2()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .child(
            nsh_base::collapsible()
                .open(expanded)
                .reveal(true)
                .content(body)
                .child(header),
        )
}
