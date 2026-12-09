use super::{
    chrome,
    header::{preference_input, top_bar},
    navigation::{Destination, current, go},
    sidebar::{brand_bar, sidebar},
};
use crate::*;
use features::{
    agents, assess, doctor, memory, personal_sync, profile, projects, review, sessions, settings,
    setup,
};
use precept_ui_core::i18n::Msg;
use tokens::{compact, palette};

fn activity_tabs(model: Signal<Model>) -> impl IntoElement {
    ui::tabs(model)
        .add_fn_id(
            "activity.sessions",
            move || model.get().word(Msg::ActivityTabSessions).into(),
            move || current(&model.get()) == Destination::Sessions,
            move || go(model, Destination::Sessions),
        )
        .add_fn_id(
            "activity.assess",
            move || model.get().word(Msg::ActivityTabAssess).into(),
            move || current(&model.get()) == Destination::Assess,
            move || go(model, Destination::Assess),
        )
}

pub(crate) fn shell(model: Signal<Model>, filter_ref: ElementRef) -> impl IntoElement {
    let blocked = move || {
        let m = model.get();
        features::upgrade::blocking_loading(&m) || features::upgrade::blocking_failure(&m)
    };
    view()
        .flex_1()
        .child(
            view()
                .flex_1()
                .style_when(
                    move || blocked() || model.get().onboarding_open,
                    |s| s.hidden(),
                )
                .accessibility_elements_hidden(move || blocked() || model.get().onboarding_open)
                .child(workspace_shell(model, filter_ref)),
        )
        .child(when(
            move || !blocked() && model.get().onboarding_open,
            move || features::onboarding::page(model),
        ))
        .child(when(
            move || features::upgrade::blocking_loading(&model.get()),
            move || features::upgrade::loading_page(model),
        ))
        .child(when(
            move || {
                let m = model.get();
                !features::upgrade::blocking_loading(&m) && features::upgrade::blocking_failure(&m)
            },
            move || features::upgrade::failure_page(model),
        ))
}

fn workspace_shell(model: Signal<Model>, filter_ref: ElementRef) -> impl IntoElement {
    profile::watch(model);
    profile::watch_count(model);
    features::upgrade::watch(model);
    features::updates::watch_pending_export(model);
    agents::watch(model);
    settings::watch(model);
    sessions::watch(model);
    memory::watch(model);
    assess::watch(model);
    features::preferences::watch(model);
    personal_sync::watch(model);
    // A new destination starts at its top and settles in with a snappy 4 pt rise.
    // Only the active page is mounted inside the scroll viewport so hidden tabs
    // never consume layout, reactive signals, or accessibility work.
    // The Rules page's Effective view (the record views draw their own tabs).
    let effective_off = move || {
        let m = model.get();
        current(&m) != Destination::Rules || m.operator.open
    };
    let activity_off = move || {
        let m = model.get();
        !matches!(current(&m), Destination::Sessions | Destination::Assess)
    };
    let page_rise = animated_value(0.0);
    let page_scroll = element_ref();
    let destination = computed(move || current(&model.get()));
    effect(move || {
        let _ = destination.get();
        page_scroll.scroll_to_offset(Points(0.0), false);
        if !reduce_motion() {
            page_rise.set(4.0);
            page_rise.timing(0.0, ui::motion::INSTANT, Easing::EaseOut);
        }
    });
    // The title bar, sidebar and page floor paint separate regions.
    view()
        .flex_1()
        .child(
            view()
                .flex_1()
                .flex_row()
                .style_when(compact, |s| s.flex_col())
                .font_family(crate::ui::fonts::UI_SANS)
                .text_color(move || palette(model).text)
                .text_size(ui::scale::text::sized(ui::scale::text::BODY))
                // The sidebar runs from the window's top edge to its bottom:
                // its brand bar is level with the window's buttons.
                .child(
                    view()
                        .flex_shrink_0()
                        .border_color(move || palette(model).hairline)
                        .style_when(move || !compact(), |s| s.border_r_1())
                        .style_when(compact, |s| s.border_b_1())
                        .style_when(
                            move || !compact() && model.get().sidebar_collapsed,
                            |s| s.hidden(),
                        )
                        .child(brand_bar(model))
                        .child(
                            view()
                                .flex_1()
                                .bg(move || tokens::canvas_sidebar(model))
                                .child(sidebar(model)),
                        ),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .child(view().child(top_bar(model)))
                        .child(
                            view()
                                .flex_1()
                                .min_w_0()
                                .bg(move || tokens::canvas(model))
                                .px_6()
                                .pt_4()
                                .gap_4()
                                .style_when(compact, |s| s.px_2().pt_2().gap_2())
                                .child(
                                    view()
                                        .w_full()
                                        .max_w(px(ui::scale::layout::CONTENT_WIDE))
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .style_when(activity_off, |s| s.hidden())
                                        .accessibility_elements_hidden(activity_off)
                                        .child(activity_tabs(model))
                                        .child(
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .gap_2()
                                                .child(sessions::controls(model))
                                                .child(features::assess::refresh_button(model)),
                                        ),
                                )
                                .child(
                                    view()
                                        .w_full()
                                        .max_w(px(ui::scale::layout::CONTENT_WIDE))
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .style_when(effective_off, |s| s.hidden())
                                        .accessibility_elements_hidden(effective_off)
                                        .child(features::review::rules_tabs(model))
                                        .child(preference_input(model, filter_ref)),
                                )
                                .child(review::panel(model))
                                .child(projects::add_dialog(model))
                                .child(projects::remove_dialog(model))
                                .child(projects::edit_dialog(model))
                                .child(features::preferences::detail_dialog(model))
                                .child(features::rule_lint::templates_dialog(model))
                                .child(personal_sync::dialogs(model))
                                .child(features::review::export_dialog(model))
                                .child(features::builtins::recommend_dialog(model))
                                .child(features::rule_documents::dialog(model))
                                .child(features::palette::dialog(model))
                                .child(agents::pointer_dialog(model))
                                .child(agents::exclude_dialog(model))
                                .child(features::upgrade::summary_dialog(model))
                                .child(features::updates::import_preview_dialog(model))
                                .child(
                                    scroll()
                                        .flex_1()
                                        .element_ref(&page_scroll)
                                        .style_when(
                                            move || model.get().operator.open,
                                            |s| s.hidden(),
                                        )
                                        .accessibility_elements_hidden(move || {
                                            model.get().operator.open
                                        })
                                        .child(
                                            view()
                                                .bind_translate_y(&page_rise)
                                                .gap_4()
                                                .pb_6()
                                                .flex_shrink_0()
                                                .child(dynamic(move || {
                                                    let dest = destination.get();
                                                    untracked(|| match dest {
                                                        Destination::Settings => {
                                                            settings::appearance(model)
                                                                .into_element()
                                                        }
                                                        Destination::RuntimeChecks => {
                                                            setup::page(model).into_element()
                                                        }
                                                        Destination::Workspaces => {
                                                            projects::page(model).into_element()
                                                        }
                                                        Destination::PersonalSync => {
                                                            personal_sync::page(model)
                                                                .into_element()
                                                        }
                                                        Destination::Agents => {
                                                            agents::page(model).into_element()
                                                        }
                                                        Destination::Sessions => {
                                                            sessions::page(model).into_element()
                                                        }
                                                        Destination::Memory => {
                                                            memory::page(model).into_element()
                                                        }
                                                        Destination::Assess => {
                                                            assess::page(model).into_element()
                                                        }
                                                        Destination::Dashboard
                                                        | Destination::Rules => {
                                                            features::section_page(model)
                                                                .into_element()
                                                        }
                                                        Destination::Diagnostics => {
                                                            doctor::page(model).into_element()
                                                        }
                                                        Destination::Onboarding
                                                        | Destination::Review => {
                                                            crate::ui::nothing()
                                                        }
                                                    })
                                                })),
                                        ),
                                ),
                        ),
                ),
        )
        // The resize grip sits in the window's corner over the page, so the
        // sidebar runs to the bottom edge.
        .child(
            view()
                .absolute()
                .bottom_0()
                .right_0()
                .child(chrome::grip(model)),
        )
        .child(crate::shortcuts::panel(model))
        .child(crate::features::tags::panel(model))
        // Last, so toasts float above the page; they never take its space.
        .child(ui::toaster(model))
}
