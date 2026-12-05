//! Runtime checks: one status-led setup surface combining Connection and
//! Profile as detailed step tabs. Workspaces has its own page.
use crate::*;
use precept_ui_core::{SetupTab, i18n::Msg};
use tokens::palette;
use ui::scale;

pub(crate) use precept_ui_core::recommendation::step_done;

/// How many of the two runtime-check steps are currently complete (0..=2).
pub(crate) fn completed_count(m: &Model) -> u8 {
    [SetupTab::Connection, SetupTab::Profile]
        .into_iter()
        .filter(|tab| step_done(m, *tab))
        .count() as u8
}

pub(crate) fn target_name(m: &Model) -> String {
    match m.connection.target {
        precept_ui_core::connection::Target::Wsl if !m.connection.distribution.is_empty() => {
            m.connection.distribution.clone()
        }
        _ => m.target_label().into(),
    }
}

fn writes_word(m: &Model) -> Msg {
    if m.profile_info.as_ref().is_some_and(|i| i.write_enabled) {
        Msg::RuntimeWritesOn
    } else {
        Msg::RuntimeWritesOff
    }
}

fn tab_label(tab: SetupTab) -> Msg {
    match tab {
        SetupTab::Connection => Msg::Connection,
        SetupTab::Profile => Msg::ProfileSection,
        SetupTab::Workspaces => Msg::Projects,
    }
}

fn step_tab(model: Signal<Model>, tab: SetupTab, number: u8) -> impl IntoElement {
    ui::step_item(
        model,
        ui::NavIdentity::step(
            match tab {
                SetupTab::Connection => "setup.connection",
                SetupTab::Profile => "setup.profile",
                SetupTab::Workspaces => "setup.workspaces",
            },
            match tab {
                SetupTab::Connection => icons::CONNECTION,
                SetupTab::Profile => icons::PROFILE,
                SetupTab::Workspaces => icons::section_path(precept_ui_core::Section::Projects),
            },
            number,
        ),
        move || model.get().word(tab_label(tab)).into(),
        move || {
            let m = model.get();
            match tab {
                SetupTab::Connection => shell::target_words(&m).into(),
                SetupTab::Profile if m.profile_info.as_ref().is_some_and(|i| i.selected) => m
                    .word(Msg::RuntimeProfileDetail)
                    .replace("{writes}", m.word(writes_word(&m)))
                    .into(),
                _ => m.word(Msg::RuntimeProfilePending).into(),
            }
        },
        move || model.get().setup_tab == tab,
        move || step_done(&model.get(), tab),
        move || shell::go_setup(model, tab),
    )
}

fn heading(model: Signal<Model>) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap_4()
        .child(
            view()
                .flex_1()
                .min_w(px(280.0))
                .gap_1()
                .child(
                    text(move || {
                        let m = model.get();
                        m.word(if m.live && completed_count(&m) == 2 {
                            Msg::RuntimeReadyTitle
                        } else {
                            Msg::RuntimeSetupTitle
                        })
                    })
                    .role(AccessibilityRole::Header)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scale::text::sized(scale::text::TITLE)),
                )
                .child(
                    text(move || {
                        let m = model.get();
                        if !m.live {
                            return SharedString::from(m.word(Msg::RuntimeStatusOffline));
                        }
                        let profile = if m.profile_info.as_ref().is_some_and(|i| i.selected) {
                            Msg::RuntimeProfileSelected
                        } else {
                            Msg::RuntimeProfilePending
                        };
                        m.word(Msg::RuntimeStatusConnected)
                            .replace("{target}", &target_name(&m))
                            .replace("{profile}", m.word(profile))
                            .replace("{writes}", m.word(writes_word(&m)))
                            .into()
                    })
                    .test_id("setup.status")
                    .text_color(move || palette(model).muted),
                ),
        )
        .child(
            ui::button(model, "")
                .test_id("setup.guide.reopen")
                .label_fn(move || model.get().word(Msg::LaunchGuideReopen).into())
                .icon(icons::BRAND)
                .variant(ui::ButtonVariant::Ghost)
                .size(ui::ButtonSize::Small)
                .on_press(move || shell::reopen_onboarding(model)),
        )
}

/// The Runtime checks page (Connection and Profile).
pub(crate) fn page(model: Signal<Model>) -> impl IntoElement {
    view()
        .gap_6()
        .max_w(px(scale::layout::SETUP))
        .child(heading(model))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(view().flex_1().min_w(px(280.0)).child(step_tab(
                    model,
                    SetupTab::Connection,
                    1,
                )))
                .child(view().flex_1().min_w(px(280.0)).child(step_tab(
                    model,
                    SetupTab::Profile,
                    2,
                ))),
        )
        .child(
            view()
                .style_when(
                    move || model.get().setup_tab != SetupTab::Connection,
                    |s| s.hidden().invisible(),
                )
                .child(super::connection::connection(model, true)),
        )
        .child(
            view()
                .style_when(
                    move || model.get().setup_tab != SetupTab::Profile,
                    |s| s.hidden().invisible(),
                )
                .child(super::profile::section(model, true)),
        )
}
