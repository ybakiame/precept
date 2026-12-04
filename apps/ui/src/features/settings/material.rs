//! Settings: the window's material and how opaque the floor is over it.
//! Unavailable (and dimmed, with the reason) where the platform draws no
//! materials and in high contrast; the choice is kept for later.
use crate::*;
use precept_ui_core::{
    appearance::{Material, opacity},
    i18n::Msg,
};
use tokens::palette;
use ui::{scale, setting_row, surface, tabs};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.with(|m| m.word(key)).into()
}
fn label(material: Material) -> Msg {
    match material {
        Material::Solid => Msg::MaterialSolid,
        Material::Mica => Msg::MaterialMica,
        Material::MicaAlt => Msg::MaterialMicaAlt,
        Material::Acrylic => Msg::MaterialAcrylic,
    }
}
fn id(material: Material) -> &'static str {
    match material {
        Material::Solid => "material-solid",
        Material::Mica => "material-mica",
        Material::MicaAlt => "material-mica-alt",
        Material::Acrylic => "material-acrylic",
    }
}
/// Why the window stays solid whatever is chosen, if it does.
fn held_solid(m: &Model) -> Option<Msg> {
    if !crate::material::supported() {
        Some(Msg::MaterialUnavailable)
    } else if m.high_contrast {
        Some(Msg::MaterialHighContrast)
    } else {
        None
    }
}

pub(super) fn window_material(model: Signal<Model>) -> impl IntoElement {
    let held = move || model.with(|m| held_solid(m).is_some());
    let choices = Material::ALL
        .into_iter()
        .fold(tabs(model).disabled(held), |list, material| {
            list.add_fn_id(
                id(material),
                word(model, label(material)),
                move || model.with(|m| m.material == material),
                move || {
                    if model.get_untracked().material != material {
                        model.update(|m| m.material = material);
                    }
                },
            )
        });
    let percent = move || crate::material::effective_opacity(model);
    let opacity_off = move || held() || model.with(|m| m.material == Material::Solid);
    let opacity_control = view()
        .flex_row()
        .items_center()
        .gap_3()
        .max_w(px(scale::layout::CONTENT / 2.0))
        .child(
            view().flex_1().child(
                ui::slider(
                    model,
                    word(model, Msg::BackgroundOpacity),
                    move || f64::from(percent()),
                    (f64::from(opacity::MIN), f64::from(opacity::MAX), 1.0),
                )
                .id("material-opacity")
                .disabled(opacity_off)
                .on_preview(move |v| crate::material::set_preview_opacity(Some(v.round() as u8)))
                .on_commit(move |v| {
                    let next = opacity::clamp(v.round() as u8);
                    let current = model.get_untracked();
                    if current.opacity != next || current.opacity_preview.is_some() {
                        model.update(|m| {
                            m.opacity = next;
                            m.opacity_preview = None;
                        });
                    }
                    crate::material::set_preview_opacity(None);
                }),
            ),
        )
        .child(
            text(move || format!("{}%", percent()))
                .font_family(crate::ui::fonts::UI_MONO)
                .w(px(40.0))
                .text_color(move || {
                    if opacity_off() {
                        palette(model).muted
                    } else {
                        palette(model).text
                    }
                }),
        );
    surface(model)
        .title_fn(word(model, Msg::WindowMaterial))
        .child(
            view()
                .gap_0()
                .child(
                    setting_row(model, word(model, Msg::WindowMaterial), choices)
                        .help(move || {
                            model
                                .with(|m| {
                                    let help = held_solid(m).unwrap_or(
                                        if crate::material::needs_restart(m) {
                                            Msg::MaterialRestart
                                        } else {
                                            Msg::MaterialHelp
                                        },
                                    );
                                    m.word(help)
                                })
                                .into()
                        })
                        .divided(false),
                )
                .child(
                    setting_row(model, word(model, Msg::BackgroundOpacity), opacity_control)
                        .divided(true),
                ),
        )
}
