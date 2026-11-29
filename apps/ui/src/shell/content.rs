use super::{
    chrome,
    header::{preference_input, task_input, top_bar},
    navigation::{Destination, copyable_destination, current},
    sidebar::{brand_bar, sidebar},
};
use crate::*;
use features::{
    agents, assess, doctor, memory, personal_sync, profile, projects, review, sessions, settings,
    setup,
};
use tokens::{compact, palette};

pub(crate) fn shell(
    model: Signal<Model>,
    task_ref: ElementRef,
    filter_ref: ElementRef,
) -> impl IntoElement {
    view()
        .flex_1()
        .child(
            view()
                .flex_1()
                .style_when(move || model.get().onboarding_open, |s| s.hidden())
                .accessibility_elements_hidden(move || model.get().onboarding_open)
                .child(workspace_shell(model, task_ref, filter_ref)),
        )
        .child(when(
            move || model.get().onboarding_open,
            move || features::onboarding::page(model),
        ))
}

fn workspace_shell(
    model: Signal<Model>,
    task_ref: ElementRef,
    filter_ref: ElementRef,
) -> impl IntoElement {
    profile::watch(model);
    profile::watch_count(model);
    agents::watch(model);
    sessions::watch(model);
    memory::watch(model);
    assess::watch(model);
    features::preferences::watch(model);
    personal_sync::watch(model);
    features::handoff::watch(model);
    // An inactive page stays mounted (inputs keep their state) but leaves
    // layout and the accessibility tree: `hidden` alone still lets Windows
    // UI Automation read and reach it.
    let page_slot = move |d: Destination, page: AnyElement| {
        let off = move || current(&model.get()) != d;
        view()
            .style_when(off, |s| s.hidden())
            .accessibility_elements_hidden(off)
            .child(page)
    };
    // A new destination starts at its top and its content settles in with a
    // short rise (`fast`); nothing remounts, so inputs keep state. Movement
    // only: an opacity cross-fade left content that changed mid-fade drawn
    // dimmed on Windows until the next fade.
    // The Rules page's Effective view (the record views draw their own tabs).
    let effective_off = move || {
        let m = model.get();
        current(&m) != Destination::Rules || m.operator.open
    };
    let page_rise = animated_value(0.0);
    let page_scroll = element_ref();
    let destination = computed(move || current(&model.get()));
    effect(move || {
        let _ = destination.get();
        page_scroll.scroll_to_offset(Points(0.0), false);
        if !reduce_motion() {
            page_rise.set(ui::motion::RISE);
            page_rise.timing(0.0, ui::motion::FAST, Easing::EaseOut);
        }
    });
    // The sidebar and the page column each draw their own floor (`canvas`),
    // so over a window material neither is layered on another.
    view()
        .flex_1()
        .child(
            view()
                .flex_1()
                .flex_row()
                .style_when(compact, |s| s.flex_col())
                .font_family("sans-serif")
                .text_color(move || palette(model).text)
                .text_size(px(ui::scale::text::BODY))
                // The sidebar runs from the window's top edge to its bottom:
                // its brand bar is level with the window's buttons.
                .child(
                    view()
                        .flex_shrink_0()
                        .bg(move || palette(model).canvas_sidebar)
                        .border_color(move || palette(model).hairline)
                        .style_when(move || !compact(), |s| s.border_r_1())
                        .style_when(compact, |s| s.border_b_1())
                        .style_when(
                            move || !compact() && model.get().sidebar_collapsed,
                            |s| s.hidden(),
                        )
                        .child(brand_bar(model))
                        .child(sidebar(model)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .bg(move || palette(model).canvas)
                        .child(view().child(top_bar(model)))
                        .child(
                            view()
                                .flex_1()
                                .min_w_0()
                                .px_6()
                                .pt_4()
                                .gap_4()
                                .style_when(compact, |s| s.px_2().pt_2().gap_2())
                                .child(task_input(model, task_ref))
                                .child(
                                    view()
                                        .style_when(effective_off, |s| s.hidden())
                                        .accessibility_elements_hidden(effective_off)
                                        .child(features::review::rules_tabs(model)),
                                )
                                .child(preference_input(model, filter_ref))
                                .child(review::panel(model))
                                .child(projects::remove_dialog(model))
                                .child(projects::edit_dialog(model))
                                .child(features::preferences::detail_dialog(model))
                                .child(features::rule_lint::templates_dialog(model))
                                .child(personal_sync::dialogs(model))
                                .child(features::review::export_dialog(model))
                                .child(agents::pointer_dialog(model))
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
                                                .child(page_slot(
                                                    Destination::Settings,
                                                    settings::appearance(model).into_element(),
                                                ))
                                                .child(page_slot(
                                                    Destination::RuntimeChecks,
                                                    setup::page(model).into_element(),
                                                ))
                                                .child(page_slot(
                                                    Destination::Workspaces,
                                                    projects::page(model).into_element(),
                                                ))
                                                .child(page_slot(
                                                    Destination::PersonalSync,
                                                    personal_sync::page(model).into_element(),
                                                ))
                                                .child(page_slot(
                                                    Destination::Agents,
                                                    agents::page(model).into_element(),
                                                ))
                                                .child(page_slot(
                                                    Destination::Sessions,
                                                    sessions::page(model).into_element(),
                                                ))
                                                .child(page_slot(
                                                    Destination::Memory,
                                                    memory::page(model).into_element(),
                                                ))
                                                .child(page_slot(
                                                    Destination::Assess,
                                                    assess::page(model).into_element(),
                                                ))
                                                .child(
                                                    view()
                                                        .style_when(
                                                            move || {
                                                                !copyable_destination(current(
                                                                    &model.get(),
                                                                ))
                                                            },
                                                            |s| s.hidden(),
                                                        )
                                                        .accessibility_elements_hidden(move || {
                                                            !copyable_destination(current(
                                                                &model.get(),
                                                            ))
                                                        })
                                                        .child(features::section_page(model)),
                                                )
                                                .child(page_slot(
                                                    Destination::Diagnostics,
                                                    doctor::panel(model).into_element(),
                                                )),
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
