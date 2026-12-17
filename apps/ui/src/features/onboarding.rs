//! The independent first-launch guide. It reuses the normal setup workflows
//! and adds only navigation, observed progress and completion presentation.
use crate::*;
use precept_ui_core::{OnboardingStep, SetupTab, i18n::Msg};
use tokens::{compact, palette};
use ui::{ButtonSize, ButtonVariant, scale};

fn required_done(model: Signal<Model>, step: OnboardingStep) -> bool {
    let m = model.get();
    if !m.live {
        return false;
    }
    match step {
        OnboardingStep::Connection => super::setup::step_done(&m, SetupTab::Connection),
        OnboardingStep::Profile => super::setup::step_done(&m, SetupTab::Profile),
        OnboardingStep::Workspace => super::setup::step_done(&m, SetupTab::Workspaces),
        OnboardingStep::Agents => super::agents::active_entry(&m).is_some_and(|entry| entry.agents),
        OnboardingStep::Complete => true,
    }
}

fn required_complete(model: Signal<Model>) -> u8 {
    [
        OnboardingStep::Connection,
        OnboardingStep::Profile,
        OnboardingStep::Workspace,
    ]
    .into_iter()
    .filter(|step| required_done(model, *step))
    .count() as u8
}

fn unlocked(model: Signal<Model>, step: OnboardingStep) -> bool {
    match step {
        OnboardingStep::Connection => true,
        OnboardingStep::Profile => required_done(model, OnboardingStep::Connection),
        OnboardingStep::Workspace => required_done(model, OnboardingStep::Profile),
        OnboardingStep::Agents | OnboardingStep::Complete => [
            OnboardingStep::Connection,
            OnboardingStep::Profile,
            OnboardingStep::Workspace,
        ]
        .into_iter()
        .all(|step| required_done(model, step)),
    }
}

fn position(step: OnboardingStep) -> u8 {
    match step {
        OnboardingStep::Connection => 1,
        OnboardingStep::Profile => 2,
        OnboardingStep::Workspace => 3,
        OnboardingStep::Agents => 4,
        OnboardingStep::Complete => 4,
    }
}

fn title(step: OnboardingStep) -> Msg {
    match step {
        OnboardingStep::Connection => Msg::LaunchGuideConnectionTitle,
        OnboardingStep::Profile => Msg::LaunchGuideProfileTitle,
        OnboardingStep::Workspace => Msg::LaunchGuideWorkspaceTitle,
        OnboardingStep::Agents => Msg::LaunchGuideAgentsTitle,
        OnboardingStep::Complete => Msg::LaunchGuideCompleteTitle,
    }
}

fn body(step: OnboardingStep) -> Msg {
    match step {
        OnboardingStep::Connection => Msg::LaunchGuideConnectionBody,
        OnboardingStep::Profile => Msg::LaunchGuideProfileBody,
        OnboardingStep::Workspace => Msg::LaunchGuideWorkspaceBody,
        OnboardingStep::Agents => Msg::LaunchGuideAgentsBody,
        OnboardingStep::Complete => Msg::LaunchGuideCompleteBody,
    }
}

fn icon(step: OnboardingStep) -> &'static str {
    match step {
        OnboardingStep::Connection => icons::CONNECTION,
        OnboardingStep::Profile => icons::PROFILE,
        OnboardingStep::Workspace => icons::section_path(precept_ui_core::Section::Projects),
        OnboardingStep::Agents => icons::AGENTS,
        OnboardingStep::Complete => icons::CHECK,
    }
}

/// A step's state in a word, so the rail says where things stand without
/// repeating the page's explanation.
fn state_word(model: Signal<Model>, step: OnboardingStep) -> Msg {
    let current = model.get().onboarding_step;
    if current == OnboardingStep::Complete
        || (step != OnboardingStep::Agents && required_done(model, step))
    {
        Msg::GuideStateDone
    } else if step == current {
        Msg::GuideStateCurrent
    } else if !unlocked(model, step) {
        Msg::GuideStateLocked
    } else if step == OnboardingStep::Agents {
        Msg::GuideStateOptional
    } else {
        Msg::GuideStateNext
    }
}

fn rail_step(
    model: Signal<Model>,
    slide: &ui::Slide<OnboardingStep>,
    step: OnboardingStep,
    number: u8,
    label: Msg,
) -> AnyElement {
    let test_id = match step {
        OnboardingStep::Connection => "guide.step.connection",
        OnboardingStep::Profile => "guide.step.profile",
        OnboardingStep::Workspace => "guide.step.workspace",
        OnboardingStep::Agents => "guide.step.agents",
        OnboardingStep::Complete => "guide.step.complete",
    };
    slide.row(
        step,
        ui::guide_step(
            model,
            number,
            move || model.with(|m| m.word(label)).into(),
            move || model.get().word(state_word(model, step)).into(),
        )
        .selected(move || model.get().onboarding_step == step)
        .test_id(test_id)
        .done(move || {
            model.get().onboarding_step == OnboardingStep::Complete || required_done(model, step)
        })
        .disabled(move || !unlocked(model, step))
        .quiet_selection(|| true)
        .on_press(move || shell::go_onboarding(model, step)),
    )
}

fn rail(model: Signal<Model>) -> impl IntoElement {
    let slide = ui::Slide::<OnboardingStep>::default();
    let container = element_ref();
    let indicator = slide.indicator(
        container,
        move || model.get().onboarding_step,
        tokens::compact,
        move || tokens::surface_palette(model),
        ui::scale::radius::control,
    );
    view()
        .element_ref(&container)
        .w(px(scale::layout::GUIDE_RAIL))
        .flex_1()
        .h_full()
        .flex_shrink_0()
        .p_3()
        // On macOS the traffic lights sit over the rail's top: its content
        // starts below a title-bar-high band that moves the window.
        .style_when(
            || crate::shell::chrome::SYSTEM_CONTROLS,
            |s| s.pt(px(scale::layout::TITLE_BAR)),
        )
        .gap_6()
        .bg(move || tokens::canvas_sidebar(model))
        .border_r_1()
        .border_color(move || palette(model).hairline)
        .child(
            view()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(scale::layout::TITLE_BAR))
                .window_drag(true)
                .style_when(|| !crate::shell::chrome::SYSTEM_CONTROLS, |s| s.hidden()),
        )
        .child(indicator)
        .child(
            view()
                .gap_1()
                .child(
                    text(move || model.with(|m| m.word(Msg::LaunchGuide)))
                        .role(AccessibilityRole::Header)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(scale::text::sized(scale::text::SUBTITLE)),
                )
                .child(
                    text(move || {
                        model
                            .get()
                            .word(Msg::LaunchGuideProgress)
                            .replace("{done}", &required_complete(model).to_string())
                    })
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
                ),
        )
        .child(
            view()
                .gap_1()
                .child(rail_step(
                    model,
                    &slide,
                    OnboardingStep::Connection,
                    1,
                    Msg::Connection,
                ))
                .child(rail_step(
                    model,
                    &slide,
                    OnboardingStep::Profile,
                    2,
                    Msg::ProfileSection,
                ))
                .child(rail_step(
                    model,
                    &slide,
                    OnboardingStep::Workspace,
                    3,
                    Msg::Projects,
                ))
                .child(rail_step(
                    model,
                    &slide,
                    OnboardingStep::Agents,
                    4,
                    Msg::AgentsDestination,
                )),
        )
}

fn top_bar(model: Signal<Model>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(scale::layout::TITLE_BAR))
        .px_3()
        // Leading the window only in the compact layout (no rail): then
        // after macOS's traffic lights.
        .pl(move || {
            px(12.0
                + if compact() {
                    crate::shell::chrome::controls_inset()
                } else {
                    0.0
                })
        })
        .flex_shrink_0()
        .bg(move || tokens::canvas_chrome(model))
        .border_b_1()
        .border_color(move || palette(model).hairline)
        .child(ui::icon::brand(model, scale::icon::MD))
        .child(
            text(move || {
                let m = model.get();
                m.word(Msg::LaunchGuideStepOf)
                    .replace("{current}", &position(m.onboarding_step).to_string())
            })
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        )
        .child(view().flex_1().min_w_0().h_full().window_drag(true))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .style_when(
                    move || model.get().onboarding_step == OnboardingStep::Complete,
                    |s| s.hidden(),
                )
                .accessibility_elements_hidden(move || {
                    model.get().onboarding_step == OnboardingStep::Complete
                })
                .child(
                    ui::button(model, "")
                        .test_id("guide.dont-show-again")
                        .label_fn(move || {
                            model.with(|m| m.word(Msg::LaunchGuideDontShowAgain)).into()
                        })
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Small)
                        .on_press(move || shell::dismiss_onboarding(model)),
                )
                .child(
                    ui::button(model, "")
                        .test_id("guide.skip")
                        .label_fn(move || model.with(|m| m.word(Msg::LaunchGuideSkip)).into())
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Small)
                        .on_press(move || shell::close_onboarding(model)),
                ),
        )
        .child(crate::shell::chrome::window_buttons(model))
}

fn heading(model: Signal<Model>, step: OnboardingStep) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap_4()
        .child(
            view()
                .size(px(scale::disc::LG))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(scale::radius::PILL))
                .bg(move || {
                    if step == OnboardingStep::Complete {
                        palette(model).success.opacity(ui::tokens::tint::REST)
                    } else {
                        palette(model).primary.opacity(ui::tokens::tint::REST)
                    }
                })
                .text_color(move || {
                    if step == OnboardingStep::Complete {
                        palette(model).success
                    } else {
                        palette(model).primary
                    }
                })
                .child(ui::icon::glyph(icon(step), scale::icon::XL)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(240.0))
                .gap_1()
                .child(
                    text(model.get_untracked().word(title(step)))
                        .role(AccessibilityRole::Header)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(scale::text::sized(scale::text::TITLE)),
                )
                .child(
                    text(model.get_untracked().word(body(step)))
                        .text_size(scale::text::sized(scale::text::BODY))
                        .text_color(move || palette(model).muted),
                ),
        )
}

fn completion(model: Signal<Model>) -> impl IntoElement {
    dynamic(move || {
        let m = model.get();
        let project = m
            .selected_project
            .clone()
            .or_else(|| m.project().map(|p| p.name.clone()))
            .unwrap_or_else(|| m.word(Msg::Unknown).into());
        let mut facts = ui::properties(model)
            .row(m.word(Msg::Project), project)
            .row(m.word(Msg::TargetLabel), crate::shell::target_words(&m))
            .row(m.word(Msg::ProfileSection), m.word(Msg::SetupStepComplete));
        if let Some(entry) = super::agents::active_entry(&m) {
            facts = facts.row(
                m.word(Msg::AgentsProjectStatus),
                m.word(if entry.agents {
                    Msg::AgentsShared
                } else {
                    Msg::AgentsNotShared
                }),
            );
        }
        ui::surface(model).child(facts).into_element()
    })
}

fn step_content(model: Signal<Model>, step: OnboardingStep) -> AnyElement {
    match step {
        OnboardingStep::Connection => view()
            .gap_6()
            .child(heading(model, step))
            .child(super::connection::connection(model, false))
            .into_element(),
        OnboardingStep::Profile => view()
            .gap_6()
            .child(heading(model, step))
            .child(super::profile::section(model, false))
            .into_element(),
        OnboardingStep::Workspace => view()
            .gap_6()
            .child(heading(model, step))
            .child(super::projects::onboarding(model))
            .into_element(),
        OnboardingStep::Agents => view()
            .gap_6()
            .child(heading(model, step))
            .child(super::agents::onboarding(model))
            .into_element(),
        OnboardingStep::Complete => view()
            .gap_6()
            .child(heading(model, step))
            .child(completion(model))
            .into_element(),
    }
}

fn previous(step: OnboardingStep) -> Option<OnboardingStep> {
    match step {
        OnboardingStep::Connection | OnboardingStep::Complete => None,
        OnboardingStep::Profile => Some(OnboardingStep::Connection),
        OnboardingStep::Workspace => Some(OnboardingStep::Profile),
        OnboardingStep::Agents => Some(OnboardingStep::Workspace),
    }
}

fn footer(model: Signal<Model>) -> impl IntoElement {
    let back = computed(move || previous(model.get().onboarding_step));
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .px_6()
        .py_3()
        .flex_shrink_0()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .child(
            view()
                .style_when(move || back.get().is_none(), |s| s.hidden())
                .accessibility_elements_hidden(move || back.get().is_none())
                .child(
                    ui::button(model, "")
                        .test_id("guide.back")
                        .label_fn(move || model.with(|m| m.word(Msg::LaunchGuideBack)).into())
                        .variant(ButtonVariant::Ghost)
                        .on_press(move || {
                            if let Some(step) = back.get() {
                                shell::go_onboarding(model, step);
                            }
                        }),
                ),
        )
        .child(view().flex_1())
        .child(
            ui::button(model, "")
                .test_id("guide.primary")
                .label_fn(move || {
                    let m = model.get();
                    let key = match m.onboarding_step {
                        OnboardingStep::Agents => Msg::LaunchGuideFinish,
                        OnboardingStep::Complete => Msg::LaunchGuideOpenDashboard,
                        _ => Msg::LaunchGuideContinue,
                    };
                    m.word(key).into()
                })
                .variant(ButtonVariant::Primary)
                .disabled(move || {
                    let m = model.get();
                    let step = m.onboarding_step;
                    (matches!(
                        step,
                        OnboardingStep::Connection
                            | OnboardingStep::Profile
                            | OnboardingStep::Workspace
                    ) && !required_done(model, step))
                        || (step == OnboardingStep::Agents && m.agents.busy)
                })
                .on_press(move || {
                    let step = model.get_untracked().onboarding_step;
                    match step {
                        OnboardingStep::Connection => {
                            shell::go_onboarding(model, OnboardingStep::Profile)
                        }
                        OnboardingStep::Profile => {
                            shell::go_onboarding(model, OnboardingStep::Workspace)
                        }
                        OnboardingStep::Workspace => {
                            shell::go_onboarding(model, OnboardingStep::Agents)
                        }
                        OnboardingStep::Agents => {
                            model.update(|m| m.launch_guide_dismissed = true);
                            shell::go_onboarding(model, OnboardingStep::Complete);
                        }
                        OnboardingStep::Complete => shell::dismiss_onboarding(model),
                    }
                }),
        )
}

/// The launch guide replaces the workspace shell until it is completed or
/// skipped. Its actions are the same daemon operations used by Runtime checks.
pub(crate) fn page(model: Signal<Model>) -> impl IntoElement {
    let step = computed(move || model.get().onboarding_step);
    let page_scroll = element_ref();
    let page_rise = animated_value(0.0);
    effect(move || {
        let _ = step.get();
        page_scroll.scroll_to_offset(Points(0.0), false);
        if !reduce_motion() {
            page_rise.set(ui::motion::RISE);
            page_rise.timing(0.0, ui::motion::FAST, Easing::EaseOut);
        }
    });
    // The rail and the column each draw their own floor, so over a window
    // material neither is layered on another.
    view()
        .flex_1()
        .text_color(move || palette(model).text)
        .text_size(scale::text::sized(scale::text::BODY))
        .font_family(crate::ui::fonts::UI_SANS)
        .child(
            view()
                .flex_1()
                .flex_row()
                .style_when(compact, |s| s.flex_col())
                .child(
                    view()
                        .h_full()
                        .style_when(compact, |s| s.hidden())
                        .child(rail(model)),
                )
                .child(
                    view().flex_1().min_w_0().child(top_bar(model)).child(
                        view()
                            .flex_1()
                            .bg(move || tokens::canvas(model))
                            .child(
                                view()
                                    .px_6()
                                    .py_2()
                                    .flex_shrink_0()
                                    .style_when(compact, |s| s.px_2())
                                    // The rail says it; only the compact layout,
                                    // which hides the rail, repeats it here.
                                    .style_when(move || !compact(), |s| s.hidden())
                                    .accessibility_elements_hidden(move || !compact())
                                    .child(
                                        text(move || {
                                            model
                                                .with(|m| m.word(Msg::LaunchGuideProgress))
                                                .replace(
                                                    "{done}",
                                                    &required_complete(model).to_string(),
                                                )
                                        })
                                        .text_size(scale::text::sized(scale::text::CAPTION))
                                        .text_color(move || palette(model).muted),
                                    ),
                            )
                            .child(
                                scroll().flex_1().element_ref(&page_scroll).child(
                                    view()
                                        .bind_translate_y(&page_rise)
                                        .w_full()
                                        .max_w(px(scale::layout::CONTENT))
                                        .px_6()
                                        .pt_4()
                                        .pb_8()
                                        .gap_6()
                                        .flex_shrink_0()
                                        .style_when(compact, |s| s.px_2().pt_2().pb_4())
                                        .child(dynamic(move || {
                                            let current = step.get();
                                            untracked(|| step_content(model, current))
                                        })),
                                ),
                            )
                            .child(footer(model)),
                    ),
                ),
        )
        .child(
            view()
                .absolute()
                .bottom_0()
                .right_0()
                .child(crate::shell::chrome::grip(model)),
        )
        .child(super::projects::add_dialog(model))
        .child(super::projects::remove_dialog(model))
        .child(super::projects::edit_dialog(model))
        .child(crate::shortcuts::panel(model))
        .child(ui::toaster(model))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};

    fn ready_model() -> Model {
        let mut model = Model::fixture();
        model.select(0);
        model.live = true;
        model.onboarding_open = true;
        model.onboarding_step = OnboardingStep::Connection;
        *model.profile_info = Some(precept_ui_core::operator::ProfileInfo {
            selected: true,
            ..Default::default()
        });
        std::sync::Arc::make_mut(model.data.as_mut().unwrap()).directory =
            vec![precept_ui_core::ProjectEntry {
                name: "alpha".into(),
                label: None,
                root: String::new(),
                state: "ready".into(),
                agents: true,
                propose: false,
                agent_maintain: false,
                gate: false,
                builtins: Vec::new(),
                overrides: Default::default(),
                defaults: Vec::new(),
            }];
        model
    }

    #[component]
    fn ReadyGuide() -> impl IntoElement {
        console(signal(ready_model()))
    }

    #[component]
    fn ChineseGuide() -> impl IntoElement {
        let mut model = ready_model();
        model.locale = precept_ui_core::i18n::Locale::ZhCn;
        console(signal(model))
    }

    #[component]
    fn LockedGuide() -> impl IntoElement {
        let mut model = Model::loading();
        model.onboarding_open = true;
        console(signal(model))
    }

    #[component]
    fn CompletingGuide() -> impl IntoElement {
        let mut model = Model::loading();
        model.onboarding_open = true;
        let model = signal(model);
        set_timeout(std::time::Duration::from_millis(50), move || {
            model.set(ready_model());
        });
        console(model)
    }

    #[component]
    fn AgentStatusGuide() -> impl IntoElement {
        let mut model = ready_model();
        model.onboarding_step = OnboardingStep::Complete;
        std::sync::Arc::make_mut(model.data.as_mut().unwrap()).directory[0].agents = false;
        let model = signal(model);
        set_timeout(std::time::Duration::from_millis(50), move || {
            model.update(|m| {
                std::sync::Arc::make_mut(m.data.as_mut().unwrap()).directory[0].agents = true;
            });
        });
        console(model)
    }

    #[component]
    fn BusyAgentsGuide() -> impl IntoElement {
        let mut model = ready_model();
        model.onboarding_step = OnboardingStep::Agents;
        model.agents.busy = true;
        std::sync::Arc::make_mut(model.data.as_mut().unwrap()).directory[0].agents = false;
        let model = signal(model);
        set_timeout(std::time::Duration::from_millis(50), move || {
            model.update(|m| {
                m.agents.busy = false;
                std::sync::Arc::make_mut(m.data.as_mut().unwrap()).directory[0].agents = true;
            });
        });
        console(model)
    }

    #[test]
    fn the_guide_advances_through_required_steps_and_optional_agents() {
        let mut cfg = EngineConfig::new(Root::of::<ReadyGuide>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Connect to your daemon").unwrap();
        app.press("Continue").unwrap();
        app.wait_for("Your private Profile").unwrap();
        app.press("Back").unwrap();
        app.wait_for("Connect to your daemon").unwrap();
        app.press("Continue").unwrap();
        app.wait_for("Your private Profile").unwrap();
        app.press("Continue").unwrap();
        app.wait_for("Add your first project").unwrap();
        app.press("Continue").unwrap();
        app.wait_for("Connect an agent when you are ready").unwrap();
        app.press("Finish setup").unwrap();
        app.wait_for("Your project is ready").unwrap();
        app.press("Open Overview").unwrap();
        app.wait_for("What agents receive in alpha").unwrap();
    }

    #[test]
    fn a_locked_step_cannot_be_skipped_with_continue() {
        let mut cfg = EngineConfig::new(Root::of::<LockedGuide>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Connect to your daemon").unwrap();
        // The rail names each step's state, not its explanation again.
        app.wait_for("0 of 3 required steps done").unwrap();
        assert!(app.screen().shows("In progress"));
        assert!(app.screen().shows("After the step above"));
        let body = "Pick where the daemon runs, then connect. Checks only read.";
        assert_eq!(
            app.screen().texts().iter().filter(|t| **t == body).count(),
            1
        );
        // Back does not exist on the first step, for a screen reader either.
        assert_eq!(app.screen().count("id:guide.back").unwrap(), 0);
        let _ = app.press("Continue");
        app.wait_for("Connect to your daemon").unwrap();
        assert!(!app.screen().shows("Your private Profile"));
    }

    #[test]
    fn rail_steps_unlock_when_required_results_arrive() {
        let mut cfg = EngineConfig::new(Root::of::<CompletingGuide>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Connect to your daemon").unwrap();
        let _ = app.press("Profile");
        assert!(!app.screen().shows("Your private Profile"));
        app.wait_for("3 of 3 required steps done").unwrap();
        app.press("Profile").unwrap();
        app.wait_for("Your private Profile").unwrap();
    }

    #[test]
    fn compact_layout_keeps_reactive_back_navigation() {
        let mut cfg = EngineConfig::new(Root::of::<ReadyGuide>());
        cfg.viewport = Size::new(px(800.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Connect to your daemon").unwrap();
        app.press("Continue").unwrap();
        app.wait_for("Your private Profile").unwrap();
        app.press("Back").unwrap();
        app.wait_for("Connect to your daemon").unwrap();
    }

    #[test]
    fn completion_tracks_delayed_agent_sharing_results() {
        let mut cfg = EngineConfig::new(Root::of::<AgentStatusGuide>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Not shared").unwrap();
        app.wait_for("Shared with agents").unwrap();
    }

    #[test]
    fn finish_waits_for_the_agent_sharing_mutation() {
        let mut cfg = EngineConfig::new(Root::of::<BusyAgentsGuide>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Connect an agent when you are ready").unwrap();
        let _ = app.press("Finish setup");
        assert!(!app.screen().shows("Your project is ready"));
        app.wait_until(
            "agent sharing enabled",
            std::time::Duration::from_secs(5),
            |s| {
                s.accessibility_state("id:agents.access.share")
                    .ok()
                    .is_some_and(|a| a.checked == Some(nsh_core::Checked::True))
            },
        )
        .unwrap();
        app.press("Finish setup").unwrap();
        app.wait_for("Your project is ready").unwrap();
    }

    #[test]
    fn runtime_checks_can_reopen_the_guide_at_the_optional_agent_step() {
        let mut cfg = EngineConfig::new(Root::of::<ReadyGuide>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Connect to your daemon").unwrap();
        app.press("Skip setup").unwrap();
        app.wait_for("What agents receive in alpha").unwrap();
        app.press("id:nav.runtime-checks").unwrap();
        app.wait_for("Reopen launch guide…").unwrap();
        app.press("Reopen launch guide…").unwrap();
        app.wait_for("Connect an agent when you are ready").unwrap();
    }

    #[test]
    fn skip_returns_to_the_dashboard_and_escape_also_leaves_the_guide() {
        let mut cfg = EngineConfig::new(Root::of::<ReadyGuide>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg.clone()).unwrap();
        app.wait_for("Connect to your daemon").unwrap();
        app.press("Skip setup").unwrap();
        app.wait_for("What agents receive in alpha").unwrap();

        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Connect to your daemon").unwrap();
        app.press_key("Escape").unwrap();
        app.wait_for("What agents receive in alpha").unwrap();
    }

    fn empty_live_snapshot() -> precept_ui_core::Snapshot {
        let mut s = Model::fixture().data.unwrap().as_ref().clone();
        s.projects.clear();
        s.directory.clear();
        s
    }

    #[component]
    fn AutoOpenEmptyApp() -> impl IntoElement {
        let mut initial = Model::loading();
        initial.live = true;
        initial.launch_guide_eligible = true;
        *initial.profile_info = Some(precept_ui_core::operator::ProfileInfo {
            selected: true,
            ..Default::default()
        });
        let model = signal(initial);
        set_timeout(std::time::Duration::from_millis(40), move || {
            model.update(|m| {
                let req = m.begin_read().unwrap();
                m.complete_read(&req, Ok(empty_live_snapshot()), 10);
            });
        });
        view().flex_1().child(console(model)).child(
            text(move || {
                if model.get().launch_guide_dismissed {
                    "launch_guide_dismissed=true"
                } else {
                    "launch_guide_dismissed=false"
                }
            })
            .opacity(0.0),
        )
    }

    #[component]
    fn AutoOpenWithProjectsApp() -> impl IntoElement {
        let mut initial = Model::loading();
        initial.live = true;
        initial.launch_guide_eligible = true;
        let model = signal(initial);
        set_timeout(std::time::Duration::from_millis(40), move || {
            model.update(|m| {
                let snap = Model::fixture().data.unwrap().as_ref().clone();
                let req = m.begin_read().unwrap();
                m.complete_read(&req, Ok(snap), 10);
            });
        });
        console(model)
    }

    #[component]
    fn AutoOpenDismissedApp() -> impl IntoElement {
        let mut initial = Model::loading();
        initial.live = true;
        initial.launch_guide_eligible = true;
        initial.launch_guide_dismissed = true;
        *initial.profile_info = Some(precept_ui_core::operator::ProfileInfo {
            selected: true,
            ..Default::default()
        });
        let model = signal(initial);
        set_timeout(std::time::Duration::from_millis(40), move || {
            model.update(|m| {
                let req = m.begin_read().unwrap();
                m.complete_read(&req, Ok(empty_live_snapshot()), 10);
            });
        });
        console(model)
    }

    #[component]
    fn FinishGuideDismissalApp() -> impl IntoElement {
        let mut model = ready_model();
        model.onboarding_step = OnboardingStep::Agents;
        let model = signal(model);
        view().flex_1().child(console(model)).child(
            text(move || {
                if model.get().launch_guide_dismissed {
                    "launch_guide_dismissed=true"
                } else {
                    "launch_guide_dismissed=false"
                }
            })
            .opacity(0.0),
        )
    }

    #[test]
    fn auto_open_respects_project_list_finish_dont_show_again_and_plain_close() {
        // 1. Auto-opens after empty project list loads (never before), and Skip setup is a plain close.
        let mut cfg = EngineConfig::new(Root::of::<AutoOpenEmptyApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        assert!(!app.screen().shows("Connect to your daemon"));
        app.wait_for("Connect to your daemon").unwrap();
        assert!(app.screen().shows("launch_guide_dismissed=false"));

        app.press("id:guide.skip").unwrap();
        app.wait_for("id:dashboard.first-project-card").unwrap();
        assert!(app.screen().shows("launch_guide_dismissed=false"));

        // Escape is also a plain close (`launch_guide_dismissed` stays false).
        app.press("id:dashboard.open-launch-guide").unwrap();
        app.wait_for("Set up Precept").unwrap();
        app.press_key("Escape").unwrap();
        app.wait_for("id:dashboard.first-project-card").unwrap();
        assert!(app.screen().shows("launch_guide_dismissed=false"));

        // Reopening via Dashboard card and pressing "Don't show again" persists dismissal.
        app.press("id:dashboard.open-launch-guide").unwrap();
        app.wait_for("id:guide.dont-show-again").unwrap();
        app.press("id:guide.dont-show-again").unwrap();
        app.wait_for("launch_guide_dismissed=true").unwrap();

        // 2. Does not auto-open when projects already exist.
        let mut cfg = EngineConfig::new(Root::of::<AutoOpenWithProjectsApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("What agents receive in alpha").unwrap();
        assert!(!app.screen().shows("Connect to your daemon"));

        // 3. Does not auto-open when launch_guide_dismissed is true.
        let mut cfg = EngineConfig::new(Root::of::<AutoOpenDismissedApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("id:dashboard.first-project-card").unwrap();
        assert!(!app.screen().shows("Connect to your daemon"));

        // 4. Finishing on the Agents step sets launch_guide_dismissed = true.
        let mut cfg = EngineConfig::new(Root::of::<FinishGuideDismissalApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Finish setup").unwrap();
        app.press("id:guide.primary").unwrap();
        app.wait_for("Your project is ready").unwrap();
        assert!(app.screen().shows("launch_guide_dismissed=true"));
    }

    #[test]
    fn guide_steps_have_stable_ids_and_chinese_text_fits_desktop() {
        let mut cfg = EngineConfig::new(Root::of::<ReadyGuide>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Connect to your daemon").unwrap();
        for id in [
            "id:guide.skip",
            "id:guide.primary",
            "id:guide.step.connection",
            "id:guide.step.profile",
            "id:guide.step.workspace",
            "id:guide.step.agents",
        ] {
            app.wait_for(id).unwrap();
        }
        app.press("id:guide.step.profile").unwrap();
        app.wait_for("Your private Profile").unwrap();
        app.wait_for("id:guide.back").unwrap();

        let mut cfg = EngineConfig::new(Root::of::<ChineseGuide>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("设置 Precept").unwrap();
        assert!(app.screen().shows("不再自动显示"));
        app.press("id:guide.step.profile").unwrap();
        app.wait_for("你的私有 Profile").unwrap();
        for id in ["id:guide.step.profile", "id:guide.back", "id:guide.primary"] {
            let bounds = app.screen().layout(id).unwrap().unwrap().bounds;
            assert!(bounds.origin.x.0 >= 0.0, "{id}: {bounds:?}");
            assert!(
                bounds.origin.x.0 + bounds.size.width.0 <= 1180.0,
                "{id} exceeds Desktop width: {bounds:?}"
            );
        }
    }
}
