//! Assess: the current project's achieved levels by commit, the evidence
//! chain's integrity and what remains unknown (`assess.get`). Read-only; each
//! level keeps its own heading and look, so a reported PASS never reads as a
//! verified one.
use crate::*;
use precept_ui_core::{
    assess::{Assess, Revision, short},
    i18n::Msg,
    presentation::{CLAIM_ORDER, relative_ms},
};
use tokens::palette;
use ui::{
    BadgeVariant, ButtonSize, Status, badge, button, fact, fact_strip, list, list_row,
    list_surface, scale, section, time_text,
};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.with(|m| m.word(key)).into()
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
        model.with(|m| {
            (
                m.assess_page && m.live && m.data.is_some(),
                m.epoch,
                m.selected_project.clone(),
            )
        })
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
        .text_size(scale::text::sized(scale::text::CAPTION))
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
                .text_size(scale::text::sized(scale::text::BODY))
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
            .text_size(scale::text::sized(scale::text::BODY))
            .text_color(move || palette(model).text)
            .into_element(),
    )
}

fn revision(model: Signal<Model>, m: &Model, r: &Revision, index: usize) -> AnyElement {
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
    let releases = r
        .releases
        .iter()
        .map(|v| format!("v{v}"))
        .collect::<Vec<_>>()
        .join(" · ");
    let meta_row: AnyElement = if r.last_ms > 0 {
        let first = relative_ms(m.locale, r.first_ms);
        let last = relative_ms(m.locale, r.last_ms);
        let label = if releases.is_empty() {
            last.relative
        } else {
            format!("{releases} · {}", last.relative)
        };
        let tip = if r.first_ms > 0 && r.first_ms != r.last_ms {
            format!("{} – {}", first.absolute, last.absolute)
        } else {
            last.absolute
        };
        time_text(model, label, tip)
    } else {
        caption(model, releases)
    };
    let mut card = view()
        .px_4()
        .py_3()
        .gap_2()
        .style_when(move || index > 0, |s| s.border_t_1())
        .border_color(move || palette(model).hairline)
        .child(head)
        .child(meta_row);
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
    let state =
        computed(move || model.with(|m| (m.assess.data.clone(), m.assess.error.clone(), m.locale)));
    let body = dynamic(move || {
        let (data, error, _) = state.get();
        let m = model.get_untracked();
        if let Some(code) = error {
            return text(m.failure_words(&code))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).error)
                .into_element();
        }
        let Some(a) = data else {
            return caption(model, m.word(Msg::Checking).into());
        };
        let chain_text = if a.chain.ok {
            m.word(if a.chain.dropped > 0 {
                Msg::ChainOkDropped
            } else {
                Msg::ChainOk
            })
            .replace("{n}", &a.chain.entries.to_string())
        } else {
            m.word(Msg::ChainBroken)
                .replace("{n}", &a.chain.broken_at.unwrap_or(0).to_string())
        };
        let chain_status = if a.chain.ok { Status::Ok } else { Status::Down };

        let all_unknown = show_all_unknown.get();
        let not_run_total = a.unknown.not_run.len();
        let shown_not_run = if all_unknown {
            not_run_total
        } else {
            not_run_total.min(3)
        };

        let mut any = false;
        let mut unknown_rows = list(model);
        if a.unknown.done_without_claims > 0 {
            any = true;
            unknown_rows = unknown_rows.row(
                list_row(model).compact().child(caption(
                    model,
                    m.word(Msg::AssessDoneWithoutClaims)
                        .replace("{n}", &a.unknown.done_without_claims.to_string()),
                )),
            );
        }
        if a.unknown.historical_claims > 0 {
            any = true;
            unknown_rows = unknown_rows.row(
                list_row(model).compact().child(caption(
                    model,
                    m.word(Msg::AssessHistorical)
                        .replace("{n}", &a.unknown.historical_claims.to_string()),
                )),
            );
        }
        for n in a.unknown.not_run.iter().take(shown_not_run) {
            any = true;
            let mut detail = view()
                .gap_0p5()
                .flex_1()
                .min_w_0()
                .child(text(n.check.clone()).text_size(scale::text::sized(scale::text::BODY)));
            if let Some(reason) = &n.reason {
                detail = detail.child(caption(model, reason.clone()));
            }
            unknown_rows = unknown_rows.row(
                list_row(model)
                    .compact()
                    .align_start()
                    .child(super::sessions::claim_badge(model, &m, &n.status, None))
                    .child(detail),
            );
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

        // Facts carry a short value; the sentence goes to the detail line
        // (the full list of unknowns follows below the strip).
        let coverage = fact(
            m.word(Msg::AssessCoverageHeading),
            m.word(Msg::AssessConnections)
                .replace("{n}", &a.coverage.connections.to_string()),
        )
        .detail(
            m.word(Msg::AssessSessionsKept)
                .replace("{n}", &a.coverage.sessions.to_string()),
        );
        let unknown_count = a.unknown.done_without_claims
            + a.unknown.historical_claims
            + a.unknown.not_run.len() as u64;
        let unknown_fact = if any {
            fact(
                m.word(Msg::AssessUnknownTitle),
                m.word(Msg::AssessToCheck)
                    .replace("{n}", &unknown_count.to_string()),
            )
            .detail(unknown_summary)
            .status(Status::Warning)
        } else {
            fact(
                m.word(Msg::AssessUnknownTitle),
                m.word(Msg::AssessNoneToCheck),
            )
            .detail(unknown_summary)
        };
        let facts = fact_strip(model)
            .fact(fact(m.word(Msg::AssessChainHeading), chain_text).status(chain_status))
            .fact(coverage)
            .fact(unknown_fact);

        let mut out = view().gap_6().child(facts);
        if a.revisions.is_empty() {
            out = out.child(
                section(model, m.word(Msg::AssessRevisions))
                    .child(caption(model, m.word(Msg::AssessEmpty).into())),
            );
        } else {
            let mut rev_list = list_surface(model).test_id("assess.revisions");
            for (i, r) in a.revisions.iter().enumerate() {
                rev_list = rev_list.child(revision(model, &m, r, i));
            }
            out = out.child(section(model, m.word(Msg::AssessRevisions)).child(rev_list));
        }
        if any {
            let mut unknown_section = section(model, m.word(Msg::AssessUnknownTitle));
            if not_run_total > 3 {
                let remaining = not_run_total - 3;
                let toggle_label = if all_unknown {
                    m.word(Msg::AssessShowFewer).to_owned()
                } else {
                    m.word(Msg::AssessShowAll)
                        .replace("{total}", &not_run_total.to_string())
                        .replace("{remaining}", &remaining.to_string())
                };
                unknown_section = unknown_section.trailing(
                    button(model, "")
                        .test_id("assess.unknown-toggle")
                        .label_fn(move || toggle_label.clone().into())
                        .size(ButtonSize::Small)
                        .variant(ui::ButtonVariant::Ghost)
                        .on_press(move || show_all_unknown.set(!show_all_unknown.get_untracked())),
                );
            }
            out = out.child(unknown_section.child(unknown_rows));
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
    let hidden = move || model.with(shell::current) != shell::Destination::Assess;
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
                .loading(move || model.with(|m| m.assess.busy))
                .on_press(move || {
                    if let Some(p) = model.get().selected_project.clone() {
                        load(model, p);
                    }
                }),
        )
}
