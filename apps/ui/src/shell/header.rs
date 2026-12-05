use super::{
    chrome, control,
    navigation::{Destination, current, title_key},
};
use crate::*;
use precept_ui_core::{SetupTab, i18n::Msg};

/// The page's longer explanation, shown behind the header's info button.
fn page_help(m: &Model) -> Option<String> {
    let words = |keys: &[Msg]| {
        keys.iter()
            .map(|k| m.word(*k).to_owned())
            .collect::<Vec<_>>()
            .join(" ")
    };
    Some(match current(m) {
        Destination::RuntimeChecks => match m.setup_tab {
            SetupTab::Connection => words(&[Msg::RuntimeChecksIntro, Msg::ConnectionHelp]),
            SetupTab::Profile => words(&[Msg::ProfileIntro]),
            SetupTab::Workspaces => words(&[Msg::RuntimeChecksIntro]),
        },
        Destination::Workspaces => words(&[Msg::WorkspacesIntro]),
        Destination::Agents => words(&[Msg::AgentsIntro]),
        Destination::Sessions => words(&[Msg::SessionsIntro, Msg::ActivityHelp]),
        Destination::Memory => words(&[Msg::MemoryIntro]),
        Destination::Assess => words(&[Msg::AssessIntro]),
        Destination::Review => words(&[
            Msg::OperatorHelp,
            Msg::ReviewProvenanceNote,
            Msg::OperatorCliGate,
        ]),
        Destination::Rules if m.operator.open => words(&[
            Msg::OperatorHelp,
            Msg::ReviewProvenanceNote,
            Msg::OperatorCliGate,
        ]),
        Destination::Rules => words(&[Msg::PreferencesSources]),
        _ => return None,
    })
}

/// The destination's title (15/600) and its optional help popover.
fn title_cluster(model: Signal<Model>) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child({
            // The title arrives with each destination (a short
            // rise), so a page change reads as one.
            let destination = computed(move || current(&model.get()));
            dynamic(move || {
                let _ = destination.get();
                let arrive = ui::motion::page();
                text(move || model.get().word(title_key(current(&model.get()))))
                    .role(AccessibilityRole::Header)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(ui::scale::text::sized(ui::scale::text::HEADER))
                    .bind_motion(&arrive)
                    .into_element()
            })
        })
        // A page's longer explanation, behind an info button.
        .child(
            view()
                .style_when(move || page_help(&model.get()).is_none(), |s| s.hidden())
                .child(ui::info(
                    model,
                    move || model.get().word(Msg::AboutThisPage).into(),
                    move || page_help(&model.get()).unwrap_or_default().into(),
                )),
        )
}

/// The top bar of the page column: show or hide the sidebar, the page's
/// title (15/600), optional info button, Reconnect, then the window's
/// buttons. Its empty space moves the window. With the sidebar hidden, the
/// brand mark leads it.
pub(super) fn top_bar(model: Signal<Model>) -> impl IntoElement {
    let collapsed = move || model.get().sidebar_collapsed;
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(ui::scale::layout::TITLE_BAR))
        .pl_3()
        // Leading the window (sidebar hidden): after macOS's traffic lights.
        .pl(move || {
            let leads = model.get().sidebar_collapsed || tokens::compact();
            px(12.0
                + if leads {
                    super::chrome::controls_inset()
                } else {
                    0.0
                })
        })
        .flex_shrink_0()
        .bg(move || tokens::canvas_chrome(model))
        .child(
            view()
                .style_when(move || !collapsed(), |s| s.hidden())
                .child(ui::icon::brand(model, ui::scale::icon::MD)),
        )
        .child(
            ui::icon_button(model, icons::SIDEBAR, move || {
                let m = model.get();
                m.word(if m.sidebar_collapsed {
                    Msg::SidebarShow
                } else {
                    Msg::SidebarHide
                })
                .into()
            })
            .test_id("sidebar.toggle")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Small)
            .on_press(move || model.update(|m| m.sidebar_collapsed = !m.sidebar_collapsed)),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex_row()
                .items_center()
                .window_drag(true)
                .child(title_cluster(model)),
        )
        .child(page_actions(model))
        .child(chrome::window_buttons(model))
}

/// The page-wide actions on the right of the top bar: Reconnect beside the
/// window controls. Target details stay in the sidebar status tooltip.
fn page_actions(model: Signal<Model>) -> impl IntoElement {
    view().flex_row().items_center().gap_2().pr_1().child(
        ui::button(model, "")
            .test_id("page.reconnect")
            .label_fn(move || model.get().word(Msg::Reconnect).into())
            .icon(icons::REFRESH)
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Small)
            .on_press(move || reconnect(model)),
    )
}

pub(super) fn task_input(model: Signal<Model>, task_ref: ElementRef) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .style_when(
            move || current(&model.get()) != Destination::Handoff,
            |s| s.hidden(),
        )
        .accessibility_elements_hidden(move || current(&model.get()) != Destination::Handoff)
        .child(
            view().w(px(220.0)).min_w(px(160.0)).child(
                ui::input(model, "")
                    .label_fn(move || model.get().word(Msg::TaskId).into())
                    .element_ref(&task_ref)
                    .value(move || model.get().task_id)
                    .placeholder("Task ID")
                    .on_change(move |v| model.update(|m| m.task_id = v.chars().take(121).collect()))
                    .on_submit(move |_| reconnect(model)),
            ),
        )
        .child(control(model, Msg::Lookup, move || reconnect(model)))
}

pub(super) fn preference_input(model: Signal<Model>, filter_ref: ElementRef) -> impl IntoElement {
    let hidden = move || {
        let m = model.get();
        current(&m) != Destination::Rules || m.operator.open || m.rules_builtin_open
    };
    view()
        .w(px(240.0))
        .min_w(px(180.0))
        .style_when(hidden, |s| s.hidden())
        .accessibility_elements_hidden(hidden)
        .child(
            ui::input(model, "")
                .label_fn(move || model.get().word(Msg::Filter).into())
                .placeholder_fn(move || model.get().word(Msg::FilterPlaceholder).into())
                .element_ref(&filter_ref)
                .value(move || model.get().filter)
                .on_change(move |v| model.update(|m| m.set_filter(v))),
        )
}
