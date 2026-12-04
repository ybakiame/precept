//! Assess: the current project's achieved levels by commit, the evidence
//! chain's integrity and what remains unknown (`assess.get`). Read-only; each
//! level keeps its own heading and look, so a reported PASS never reads as a
//! verified one.
use crate::*;
use precept_ui_core::{
    assess::{Assess, Revision, short},
    i18n::Msg,
    presentation::CLAIM_ORDER,
};
use tokens::palette;
use ui::{BadgeVariant, ButtonSize, badge, button, scale, surface};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.get().word(key).into()
}

/// Reads the project's Assess aggregate.
pub(crate) fn load(model: Signal<Model>, project: String) {
    model.update(|m| {
        let a = &mut m.assess;
        if a.project.as_deref() != Some(project.as_str()) {
            a.data = None;
        }
        a.project = Some(project.clone());
        a.busy = true;
        a.error = None;
        a.loaded_key = None;
    });
    let epoch = model.get().epoch;
    let project_name = project.clone();
    super::profile::call(
        model,
        "assess.get",
        serde_json::json!({ "project": project }),
        move |_, m, r| {
            if m.epoch != epoch || m.assess.project.as_deref() != Some(project_name.as_str()) {
                return;
            }
            m.assess.busy = false;
            match r.and_then(Assess::parse) {
                Ok(data) => {
                    m.assess.data = Some(data);
                    m.assess.loaded_key = Some((epoch, project_name));
                }
                Err(code) => {
                    m.assess.loaded_key = None;
                    m.assess.error = Some(code.into());
                }
            }
        },
    );
}

/// Keeps the page aligned with the sidebar's current project while shown.
pub(crate) fn watch(model: Signal<Model>) {
    let ready = computed(move || {
        let m = model.get();
        (
            m.assess_page && m.live && m.data.is_some(),
            m.epoch,
            m.selected_project.clone(),
        )
    });
    effect(move || {
        let (shown, epoch, project) = ready.get();
        if !shown {
            untracked(|| model.update(|m| m.assess.loaded_key = None));
            return;
        }
        if let Some(project) = project {
            untracked(|| {
                if model.get_untracked().assess.loaded_key.as_ref()
                    != Some(&(epoch, project.clone()))
                {
                    load(model, project);
                }
            });
        }
    });
}

fn caption(model: Signal<Model>, line: String) -> AnyElement {
    text(line)
        .text_size(px(scale::text::CAPTION))
        .text_color(move || palette(model).muted)
        .into_element()
}

fn counts(map: &std::collections::BTreeMap<String, u64>, sep: &str) -> String {
    map.iter()
        .map(|(k, n)| format!("{} {n}", k.replace('_', " ")))
        .collect::<Vec<_>>()
        .join(sep)
}

/// One level as a labelled row: its heading word and what it holds.
fn level_row(_model: Signal<Model>, m: &Model, key: Msg, value: AnyElement) -> AnyElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x_3()
        .gap_y_0p5()
        .child(
            text(m.word(key))
                .w(px(220.0))
                .flex_shrink_0()
                .text_size(px(scale::text::BODY))
                .font_weight(FontWeight::MEDIUM),
        )
        .child(view().flex_1().min_w(px(160.0)).child(value))
        .into_element()
}

/// One level whose value is a line of text.
fn level(model: Signal<Model>, m: &Model, key: Msg, line: String) -> AnyElement {
    level_row(
        model,
        m,
        key,
        text(line)
            .text_size(px(scale::text::BODY))
            .text_color(move || palette(model).text)
            .into_element(),
    )
}

fn revision(model: Signal<Model>, m: &Model, r: &Revision, index: usize) -> AnyElement {
    use precept_ui_core::activity::date_time;
    let title = if r.head == "unknown" {
        m.word(Msg::AssessUnknownHead).to_owned()
    } else {
        short(&r.head)
    };
    let mut title = text(title).font_weight(FontWeight::SEMIBOLD);
    if r.head != "unknown" {
        title = title.font_family(crate::ui::fonts::UI_MONO);
    }
    let mut head = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(title);
    if r.current {
        head = head.child(badge(model, m.word(Msg::AssessCurrentHead)).variant(BadgeVariant::Info));
    }
    let mut meta = r
        .releases
        .iter()
        .map(|v| format!("v{v}"))
        .collect::<Vec<_>>();
    if r.last_ms > 0 {
        meta.push(format!(
            "{} – {}",
            date_time(r.first_ms),
            date_time(r.last_ms)
        ));
    }
    let mut card = view()
        .px_4()
        .py_3()
        .gap_2()
        .style_when(move || index > 0, |s| s.border_t_1())
        .border_color(move || palette(model).hairline)
        .child(head)
        .child(caption(model, meta.join(" · ")));
    if !r.reported.is_empty() {
        let mut statuses: Vec<(&String, &u64)> = r.reported.iter().collect();
        statuses.sort_by_key(|(s, _)| {
            CLAIM_ORDER
                .iter()
                .position(|o| o == s)
                .unwrap_or(CLAIM_ORDER.len())
        });
        let badges = view().flex_row().flex_wrap().gap_2().children(
            statuses
                .into_iter()
                .map(|(s, n)| super::sessions::claim_badge(model, m, s, Some(*n)))
                .collect::<Vec<_>>(),
        );
        card = card.child(level_row(
            model,
            m,
            Msg::LevelReported,
            badges.into_element(),
        ));
    }
    if r.verified.as_ref().is_some_and(|v| v.rules == 0) {
        card = card.child(level_row(
            model,
            m,
            Msg::LevelVerified,
            caption(model, m.word(Msg::LevelVerifiedNone).into()),
        ));
    }
    if let Some(v) = r.verified.as_ref().filter(|v| v.rules > 0) {
        let mut line = m
            .word(Msg::LevelVerifiedLine)
            .replace("{passing}", &v.passing.to_string())
            .replace("{rules}", &v.rules.to_string())
            .replace(" · {stamp}", "");
        let failing: Vec<String> = v
            .checks
            .iter()
            .filter(|c| c.status != "verified")
            .map(|c| format!("{} ({})", c.rule, c.status))
            .collect();
        if !failing.is_empty() {
            line.push_str(&format!(" · {}", failing.join(", ")));
        }
        card = card.child(level(model, m, Msg::LevelVerified, line));
    }
    if !r.enforced.is_empty() {
        let line = r
            .enforced
            .iter()
            .map(|(rule, n)| format!("{rule} ×{n}"))
            .collect::<Vec<_>>()
            .join(" · ");
        card = card.child(level(model, m, Msg::LevelEnforced, line));
    }
    if !r.observed.is_empty() || r.gate_allowed > 0 {
        let mut line = counts(&r.observed, " · ");
        if r.gate_allowed > 0 {
            if !line.is_empty() {
                line.push_str(" · ");
            }
            line.push_str(
                &m.word(Msg::AssessGateAllowed)
                    .replace("{n}", &r.gate_allowed.to_string()),
            );
        }
        card = card.child(level(model, m, Msg::LevelObserved, line));
    }
    for s in &r.sessions {
        let status = m.word(match s.status.as_str() {
            "open" => Msg::SessionOpen,
            "handover" => Msg::SessionHandover,
            _ => Msg::SessionClosed,
        });
        let actor = s
            .agent
            .as_deref()
            .map(|a| precept_ui_core::presentation::who(a).display(m.locale))
            .unwrap_or_else(|| m.word(Msg::SessionUnnamed).to_owned());
        card = card.child(caption(model, format!("{} · {status} · {actor}", s.goal)));
    }
    card.into_element()
}

/// The Assess page (mounted by the shell, outside the per-change rebuild).
pub(crate) fn page(model: Signal<Model>) -> impl IntoElement {
    let show_all_unknown = signal(false);
    let state = computed(move || {
        let m = model.get();
        (m.assess.data.clone(), m.assess.error.clone(), m.locale)
    });
    let body = dynamic(move || {
        let (data, error, _) = state.get();
        let m = model.get_untracked();
        if let Some(code) = error {
            return text(m.failure_words(&code))
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).error)
                .into_element();
        }
        let Some(a) = data else {
            return caption(model, m.word(Msg::Checking).into());
        };
        let chain = if a.chain.ok {
            badge(
                model,
                m.word(if a.chain.dropped > 0 {
                    Msg::ChainOkDropped
                } else {
                    Msg::ChainOk
                })
                .replace("{n}", &a.chain.entries.to_string()),
            )
            .variant(BadgeVariant::Success)
        } else {
            badge(
                model,
                m.word(Msg::ChainBroken)
                    .replace("{n}", &a.chain.broken_at.unwrap_or(0).to_string()),
            )
            .variant(BadgeVariant::Danger)
        };
        let all_unknown = show_all_unknown.get();
        let zh = m.locale == precept_ui_core::i18n::Locale::ZhCn;
        let not_run_total = a.unknown.not_run.len();
        let shown_not_run = if all_unknown {
            not_run_total
        } else {
            not_run_total.min(3)
        };
        let mut unknown = surface(model);
        let mut unknown_header = view()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                text(m.word(Msg::AssessUnknownTitle))
                    .role(AccessibilityRole::Header)
                    .font_weight(FontWeight::SEMIBOLD),
            );
        if not_run_total > 3 {
            let remaining = not_run_total - 3;
            let toggle_label = if all_unknown {
                if zh {
                    "收起".to_owned()
                } else {
                    "Show fewer".to_owned()
                }
            } else if zh {
                format!("展开全部 {not_run_total} 项（+{remaining}）")
            } else {
                format!("Show all {not_run_total} (+{remaining})")
            };
            unknown_header = unknown_header.child(
                button(model, "")
                    .label_fn(move || toggle_label.clone().into())
                    .size(ButtonSize::Small)
                    .variant(ui::ButtonVariant::Ghost)
                    .on_press(move || show_all_unknown.set(!show_all_unknown.get_untracked())),
            );
        }
        unknown = unknown.child(unknown_header);
        let mut any = false;
        if a.unknown.done_without_claims > 0 {
            any = true;
            unknown = unknown.child(caption(
                model,
                m.word(Msg::AssessDoneWithoutClaims)
                    .replace("{n}", &a.unknown.done_without_claims.to_string()),
            ));
        }
        if a.unknown.historical_claims > 0 {
            any = true;
            unknown = unknown.child(caption(
                model,
                m.word(Msg::AssessHistorical)
                    .replace("{n}", &a.unknown.historical_claims.to_string()),
            ));
        }
        for n in a.unknown.not_run.iter().take(shown_not_run) {
            any = true;
            let mut detail = view()
                .gap_0p5()
                .flex_1()
                .min_w_0()
                .child(text(n.check.clone()).text_size(px(scale::text::BODY)));
            if let Some(reason) = &n.reason {
                detail = detail.child(caption(model, reason.clone()));
            }
            unknown = unknown.child(
                view()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .child(super::sessions::claim_badge(model, &m, &n.status, None))
                    .child(detail),
            );
        }
        if !any {
            unknown = unknown.child(caption(model, m.word(Msg::AssessNothingUnknown).into()));
        }
        let unknown_summary = if !any {
            m.word(Msg::AssessNothingUnknown).to_owned()
        } else {
            let mut parts = Vec::new();
            if a.unknown.done_without_claims > 0 {
                parts.push(
                    m.word(Msg::AssessDoneWithoutClaims)
                        .replace("{n}", &a.unknown.done_without_claims.to_string()),
                );
            }
            if a.unknown.historical_claims > 0 {
                parts.push(
                    m.word(Msg::AssessHistorical)
                        .replace("{n}", &a.unknown.historical_claims.to_string()),
                );
            }
            if !a.unknown.not_run.is_empty() {
                parts.push(format!(
                    "{} {}",
                    a.unknown.not_run.len(),
                    m.word(Msg::ClaimNotRun)
                ));
            }
            parts.join(" · ")
        };
        let chain_heading = if zh { "证据链" } else { "Evidence chain" };
        let coverage_heading = if zh { "覆盖范围" } else { "Coverage" };
        let kpi_bar = ui::list_surface(model).child(
            view()
                .flex_row()
                .flex_wrap()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(200.0))
                        .p_3()
                        .gap_1p5()
                        .child(caption(model, chain_heading.into()))
                        .child(view().items_start().child(chain)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(220.0))
                        .p_3()
                        .gap_1()
                        .border_l_1()
                        .border_color(move || palette(model).hairline)
                        .child(caption(model, coverage_heading.into()))
                        .child(
                            text(
                                m.word(Msg::AssessCoverage)
                                    .replace("{connections}", &a.coverage.connections.to_string())
                                    .replace("{sessions}", &a.coverage.sessions.to_string()),
                            )
                            .text_size(px(scale::text::CAPTION))
                            .text_color(move || palette(model).text),
                        ),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(220.0))
                        .p_3()
                        .gap_1()
                        .border_l_1()
                        .border_color(move || palette(model).hairline)
                        .child(caption(model, m.word(Msg::AssessUnknownTitle).into()))
                        .child(
                            text(unknown_summary)
                                .text_size(px(scale::text::CAPTION))
                                .text_color(move || palette(model).text),
                        ),
                ),
        );
        let mut out = view().gap_4().child(kpi_bar);
        if a.revisions.is_empty() {
            out = out.child(caption(model, m.word(Msg::AssessEmpty).into()));
        } else {
            let mut list = ui::list_surface(model);
            for (i, r) in a.revisions.iter().enumerate() {
                list = list.child(revision(model, &m, r, i));
            }
            out = out
                .child(text(m.word(Msg::AssessRevisions)).font_weight(FontWeight::SEMIBOLD))
                .child(list);
        }
        if any {
            out = out.child(unknown);
        }
        out.into_element()
    });
    view()
        .w_full()
        .gap_4()
        .max_w(px(scale::layout::CONTENT_WIDE))
        .child(body)
}

/// Top-bar Assess refresh button, mounted alongside the Activity segmented bar.
pub(crate) fn refresh_button(model: Signal<Model>) -> impl IntoElement {
    let hidden = move || shell::current(&model.get()) != shell::Destination::Assess;
    view()
        .style_when(hidden, |s| s.hidden())
        .accessibility_elements_hidden(hidden)
        .child(
            button(model, "")
                .test_id("assess.refresh")
                .variant(ui::ButtonVariant::Ghost)
                .label_fn(word(model, Msg::AssessRefresh))
                .icon(ui::icons::REFRESH)
                .size(ButtonSize::Small)
                .loading(move || model.get().assess.busy)
                .on_press(move || {
                    if let Some(p) = model.get().selected_project.clone() {
                        load(model, p);
                    }
                }),
        )
}
