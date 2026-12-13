use super::actions::{available, disarm, refresh, review, revoke_agent_rule, writable};
use super::formatting::{origin_label, scope_label, switch_label};
use super::records::{open_record, status_word};
use super::*;
use precept_ui_core::operator::PreferenceRecord;
use precept_ui_core::presentation::relative_rfc3339;
use tokens::mix;

/// Client-side filter over loaded Review / scoped records (matches key, value,
/// scope or tags; a leading `#` matches tags only).
pub(super) fn matches_filter(r: &PreferenceRecord, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    if let Some(tag) = q.strip_prefix('#') {
        return r.tags.iter().any(|t| t.to_ascii_lowercase().contains(tag));
    }
    r.key.to_ascii_lowercase().contains(&q)
        || r.value.to_ascii_lowercase().contains(&q)
        || r.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q))
}

/// The Queue tab: suggested-only rows grouped by scope, ascending id, bounded
/// paging and an explicit watermark delta. An empty queue is a valid state.
pub(super) fn queue_tab(model: Signal<Model>, delete_open: Signal<bool>) -> AnyElement {
    let m = model.get();
    let mut body = view().gap_2().flex_shrink_0();
    let Some(queue) = &m.operator.queue else {
        return body
            .child(ui::empty(model, m.word(Msg::ReviewQueueUnobserved)))
            .into_element();
    };
    // Even an empty later page can disclose drift; paging is not a snapshot.
    if queue.commit_sequence > m.operator.queue_watermark {
        let delta = queue.commit_sequence - m.operator.queue_watermark;
        body = body.child(
            text(
                m.word(Msg::ReviewQueueChanged)
                    .replace("{n}", &delta.to_string()),
            )
            .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
            .text_color(move || palette(model).warning),
        );
    }
    if queue.records.is_empty() {
        body = body.child(
            ui::list_surface(model).child(
                ui::empty(model, m.word(Msg::ReviewQueueEmpty))
                    .icon(icons::REVIEW)
                    .description(m.word(Msg::ReviewQueueEmptyHelp)),
            ),
        );
        if let Some(section) = agent_confirmed_section(model, delete_open) {
            body = body.child(section);
        }
        return body.into_element();
    }
    let filtered: Vec<PreferenceRecord> = queue
        .records
        .iter()
        .filter(|r| matches_filter(r, &m.operator.filter))
        .cloned()
        .collect();
    if filtered.is_empty() {
        body = body.child(
            ui::list_surface(model)
                .child(ui::empty(model, m.word(Msg::NoMatching)).icon(icons::REVIEW)),
        );
        if let Some(section) = agent_confirmed_section(model, delete_open) {
            body = body.child(section);
        }
        return body.into_element();
    }
    let records = std::rc::Rc::new(filtered);
    let selected_id = m.operator.selected_id;
    let more = queue.next_after_id.is_some();
    let duplicates = std::rc::Rc::new(duplicate_counts(&records));
    if duplicates.iter().any(|&n| n > 0) {
        body = body.child(
            text(m.word(Msg::ReviewDuplicateHelp))
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        );
    }
    let group_label = {
        let scope = records
            .first()
            .map(|r| scope_label(m.locale, &r.scope))
            .unwrap_or_else(|| {
                if m.operator.global {
                    scope_label(m.locale, &Scope::Global)
                } else {
                    m.word(Msg::ScopeThisProject).to_owned()
                }
            });
        format!("{scope} · {}", records.len())
    };
    let list = loaded_list(
        model,
        Some(group_label),
        records.iter().map(|r| r.id).collect(),
        {
            let records = records.clone();
            move |index| {
                queue_row(
                    model,
                    delete_open,
                    &records[index],
                    duplicates[index],
                    selected_id,
                )
            }
        },
        more,
        move || {
            disarm(model, delete_open);
            let mut go = false;
            model.update(|m| {
                if let Some(id) = m.operator.queue.as_ref().and_then(|q| q.next_after_id) {
                    m.operator.queue_after_id = id;
                    go = true;
                }
            });
            if go {
                refresh(model, "profile.review.queue");
            }
        },
    );
    body = body.child(list).child(
        text(m.word(Msg::ReviewQueueFootnote))
            .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
            .text_color(move || palette(model).muted),
    );
    if let Some(section) = agent_confirmed_section(model, delete_open) {
        body = body.child(section);
    }
    body.into_element()
}

/// Active rules created confirmed by an agent while an opt-in maintain switch
/// was enabled: disclosed with full provenance and one-action Revoke.
fn agent_confirmed_section(model: Signal<Model>, delete_open: Signal<bool>) -> Option<AnyElement> {
    let m = model.get();
    let page = m.operator.agent_confirmed.as_ref()?;
    let filtered: Vec<PreferenceRecord> = page
        .records
        .iter()
        .filter(|r| matches_filter(r, &m.operator.filter))
        .cloned()
        .collect();
    if filtered.is_empty() {
        return None;
    }
    let heading = m
        .word(Msg::AgentConfirmedHeading)
        .replace("{n}", &filtered.len().to_string());
    let mut list = ui::list_surface(model);
    let selected_id = m.operator.selected_id;
    for (idx, r) in filtered.into_iter().enumerate() {
        if idx > 0 {
            list = list.child(view().h(px(1.0)).bg(move || palette(model).hairline));
        }
        list = list.child(agent_confirmed_row(model, delete_open, r, selected_id));
    }
    Some(
        view()
            .w_full()
            .pt_3()
            .gap_1p5()
            .flex_shrink_0()
            .child(text(heading).font_weight(FontWeight::MEDIUM))
            .child(
                text(m.word(Msg::AgentConfirmedHelp))
                    .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            )
            .child(list)
            .into_element(),
    )
}

fn agent_confirmed_row(
    model: Signal<Model>,
    delete_open: Signal<bool>,
    r: PreferenceRecord,
    selected_id: Option<i64>,
) -> AnyElement {
    let m = model.get_untracked();
    let id = r.id;
    let selected = selected_id == Some(id);
    let label = format!("#{} · {} · r{}", id, sanitize(&r.key, 120), r.revision);
    let badge = ui::badge(model, m.word(Msg::AgentConfirmedBadge))
        .variant(ui::BadgeVariant::Warning)
        .into_element();
    let provenance = if let Some(ac) = &r.agent_confirmation {
        let time = relative_rfc3339(m.locale, &ac.confirmed_at).relative;
        let switch = switch_label(m.locale, ac.switch);
        match &ac.session {
            Some(session) => m
                .word(Msg::AgentConfirmedProvenanceSession)
                .replace("{agent}", &sanitize(&ac.agent, 48))
                .replace("{session}", &sanitize(session, 32))
                .replace("{time}", &time)
                .replace("{switch}", switch),
            None => m
                .word(Msg::AgentConfirmedProvenance)
                .replace("{agent}", &sanitize(&ac.agent, 48))
                .replace("{time}", &time)
                .replace("{switch}", switch),
        }
    } else {
        String::new()
    };
    let revoke_record = r.clone();
    let trailing = view()
        .items_end()
        .gap_1()
        .child(
            text(provenance)
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(
            ui::button(model, "")
                .label_fn(move || model.with(|m| m.word(Msg::AgentConfirmedRevoke)).into())
                .size(ui::ButtonSize::Small)
                .variant(ui::ButtonVariant::Danger)
                .disabled(move || !(available(model) && writable(model)))
                .on_press(move || revoke_agent_rule(model, revoke_record.clone())),
        );
    view()
        .px_4()
        .py_2p5()
        .bg(move || {
            if selected {
                palette(model).inset
            } else {
                ui::tokens::canvas_panel(model)
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if selected {
                    palette(model).inset
                } else {
                    palette(model).text.opacity(ui::tokens::wash::HOVER)
                }
            })
        })
        .child(record_line(
            model,
            &r,
            label,
            &format!("#{id} · r{}", r.revision),
            Some(badge),
            move || open_record(model, delete_open, id),
            trailing.into_element(),
        ))
        .into_element()
}
/// One pending suggestion: pressing its title inspects the exact record.
pub(super) fn queue_row(
    model: Signal<Model>,
    delete_open: Signal<bool>,
    r: &PreferenceRecord,
    duplicates: usize,
    selected_id: Option<i64>,
) -> AnyElement {
    let m = model.get_untracked();
    let id = r.id;
    let selected = selected_id == Some(id);
    let label = format!("#{} · {} · r{}", id, sanitize(&r.key, 120), r.revision);
    let origin = origin_label(m.locale, r.origin);
    let updated = relative_rfc3339(m.locale, &r.updated_at);
    let mut badges = view().flex_row().flex_wrap().items_center().gap_1p5();
    badges = badges
        .child(ui::badge(model, status_word(&m, &r.status)).variant(ui::BadgeVariant::Warning));
    if duplicates > 0 {
        badges = badges.child(
            ui::badge(
                model,
                m.word(Msg::ReviewDuplicatesLoaded)
                    .replace("{n}", &(duplicates + 1).to_string()),
            )
            .variant(ui::BadgeVariant::Info),
        );
    }
    let trailing = view()
        .items_end()
        .gap_0p5()
        .child(
            text(origin)
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(ui::time_label(model, updated));
    view()
        .px_4()
        .py_2p5()
        .transition_colors()
        .duration(ui::motion::ms(ui::motion::FAST))
        .ease_out()
        .bg(move || {
            if selected {
                palette(model).inset
            } else {
                ui::tokens::canvas_panel(model)
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if selected {
                    palette(model).inset
                } else {
                    palette(model).text.opacity(ui::tokens::wash::HOVER)
                }
            })
        })
        .child(record_line(
            model,
            r,
            label,
            &format!("#{id} · r{}", r.revision),
            Some(badges.into_element()),
            move || {
                disarm(model, delete_open);
                model.update(|m| {
                    m.operator.selected_id = Some(id);
                    m.operator.inspect = None;
                    m.operator.inspect_revision = 0;
                    m.operator.digest_expanded = false;
                    m.operator.review_tab = ReviewTab::Detail;
                    m.operator.review = None;
                    m.operator.serial += 1;
                });
                refresh(model, "profile.review.inspect");
            },
            trailing.into_element(),
        ))
        .into_element()
}
/// For each loaded record, how many others have the same content (key,
/// value, tags and rule options). One pass with a hash of the content, then
/// an exact comparison within each (small) group.
pub(super) fn duplicate_counts(records: &[PreferenceRecord]) -> Vec<usize> {
    let mut groups: std::collections::HashMap<(&str, &str, &[String]), Vec<usize>> =
        std::collections::HashMap::new();
    for (index, r) in records.iter().enumerate() {
        groups
            .entry((r.key.as_str(), r.value.as_str(), r.tags.as_slice()))
            .or_default()
            .push(index);
    }
    let mut counts = vec![0; records.len()];
    for members in groups.values().filter(|m| m.len() > 1) {
        for &a in members {
            counts[a] = members
                .iter()
                .filter(|&&b| b != a && records[b].rule == records[a].rule)
                .count();
        }
    }
    counts
}

/// A record's row: its checkbox, its origin as an icon in a column of its
/// own, then the title (monospace key, number and revision, inline badges),
/// a one-line preview and compact tags beneath, with `trailing` at the right.
pub(super) fn record_line(
    model: Signal<Model>,
    r: &PreferenceRecord,
    label: String,
    detail: &str,
    inline_badge: Option<AnyElement>,
    on_open: impl Fn() + 'static,
    trailing: AnyElement,
) -> AnyElement {
    let m = model.get_untracked();
    let origin = origin_label(m.locale, r.origin);
    let glyph = match r.origin {
        Origin::Operator => icons::PERSON,
        Origin::Agent => icons::AGENT,
    };
    let preview = precept_ui_core::presentation::preview_line(&r.value, 140);
    let has_meta = !r.tags.is_empty()
        || (r.status == "confirmed" && !r.enabled)
        || r.rule.enforcement != precept_ui_core::operator::Enforcement::Advisory
        || r.rule.priority != 0
        || precept_ui_core::presentation::applies_words(&m, &r.rule.applies_to).is_some();
    let mut header_row = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x_2()
        .gap_y_0p5()
        .child(
            text(sanitize(&r.key, 120))
                .font_family(crate::ui::fonts::UI_MONO)
                .font_weight(FontWeight::MEDIUM)
                .min_w_0(),
        )
        .child(
            text(detail.to_owned())
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        );
    if let Some(badge) = inline_badge {
        header_row = header_row.child(badge);
    }
    let title = view()
        .role(AccessibilityRole::Button)
        .label(label)
        .on_press(move || {
            if available(model) {
                on_open()
            }
        })
        .rounded(px(ui::scale::radius::SMALL))
        .focus_visible(move |s| {
            s.ring(px(2.0))
                .ring_color(palette(model).primary.opacity(0.55))
        })
        .child(header_row);
    let mut middle = view().flex_1().min_w_0().gap_0p5().child(title).child(
        text(sanitize(&preview, 140))
            .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
            .text_color(move || palette(model).muted)
            .truncate(),
    );
    if has_meta {
        middle = middle.child(record_meta(model, r));
    }
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .child(pick(model, r))
        .child(
            view()
                .w(px(ui::scale::icon::MD))
                .flex_shrink_0()
                .items_center()
                .label(origin)
                .text_color(move || palette(model).muted)
                .child(ui::icon::glyph(glyph, ui::scale::icon::MD)),
        )
        .child(middle)
        .child(view().flex_shrink_0().child(trailing))
        .into_element()
}
/// The batch checkbox of a suggested row (nothing for other statuses).
pub(super) fn pick(model: Signal<Model>, r: &PreferenceRecord) -> AnyElement {
    if r.status != "suggested" {
        // A checkbox's room, so every row's label starts at one edge.
        return view()
            .w(px(ui::CHECKBOX_SIZE))
            .flex_shrink_0()
            .into_element();
    }
    let id = r.id;
    ui::checkbox(
        model,
        move || {
            model
                .get()
                .word(Msg::BatchPick)
                .replace("{id}", &id.to_string())
                .into()
        },
        move || model.get().operator.batch.binary_search(&id).is_ok(),
        move || !writable(model) || model.get().operator.busy,
        move |_| model.update(|m| m.operator.toggle_batch(id)),
    )
    .into_element()
}
/// What to do with the picked suggestions: a note, then confirm or reject
/// them all in one write. Shown only while something is picked.
pub(super) fn batch_bar(model: Signal<Model>) -> impl IntoElement {
    let count = move || model.get().operator.batch.len();
    let words = move |key: Msg| {
        move || -> SharedString {
            model
                .get()
                .word(key)
                .replace("{n}", &count().to_string())
                .into()
        }
    };
    let ready = move || available(model) && writable(model) && !model.get().operator.busy;
    view()
        .style_when(move || count() == 0, |s| s.hidden())
        .gap_2()
        .p_3()
        .rounded(px(ui::scale::radius::CONTAINER))
        .border_1()
        .border_color(move || palette(model).primary)
        .bg(move || {
            mix(
                ui::tokens::canvas_panel(model),
                palette(model).primary,
                0.06,
            )
        })
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    text(words(Msg::BatchPicked))
                        .font_weight(FontWeight::MEDIUM)
                        .flex_1(),
                )
                .child(
                    ui::button(model, "")
                        .label_fn(words(Msg::BatchConfirm))
                        .size(ui::ButtonSize::Small)
                        .variant(ui::ButtonVariant::Primary)
                        .disabled(move || !ready())
                        .on_press(move || review(model, "batch_confirm")),
                )
                .child(
                    ui::button(model, "")
                        .label_fn(words(Msg::BatchReject))
                        .size(ui::ButtonSize::Small)
                        .disabled(move || !ready())
                        .on_press(move || review(model, "batch_reject")),
                )
                .child(
                    ui::button(model, "")
                        .label_fn(move || model.with(|m| m.word(Msg::BatchClear)).into())
                        .size(ui::ButtonSize::Small)
                        .variant(ui::ButtonVariant::Ghost)
                        .on_press(move || model.update(|m| m.operator.batch.clear())),
                ),
        )
        .child(
            ui::input(model, "")
                .label_fn(move || model.with(|m| m.word(Msg::DecisionNote)).into())
                .value(move || model.get().operator.note.clone())
                .disabled(move || model.get().operator.busy || model.get().operator.outcome_unknown)
                .on_change(move |v: &str| {
                    model.update(|m| {
                        m.operator.review = None;
                        m.operator.note = v.chars().take(600).collect();
                    })
                }),
        )
        .child(
            text(move || model.with(|m| m.word(Msg::BatchHelp)))
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
}
/// A record's tags and origin on one wrapping line.
pub(super) fn record_meta(model: Signal<Model>, r: &PreferenceRecord) -> AnyElement {
    let m = model.get();
    let mut row = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(ui::tag_list(model, &r.tags));
    if r.status == "confirmed" && !r.enabled {
        row = row.child(ui::badge(model, m.word(Msg::RuleOff)).variant(ui::BadgeVariant::Warning));
    }
    if r.rule.enforcement != precept_ui_core::operator::Enforcement::Advisory {
        row = row.child(
            ui::badge(model, enforcement_word(&m, r.rule.enforcement))
                .variant(ui::BadgeVariant::Info),
        );
    }
    if r.rule.priority != 0 {
        row = row.child(
            text(
                m.word(Msg::PriorityShort)
                    .replace("{n}", &r.rule.priority.to_string()),
            )
            .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        );
    }
    if let Some(what) = precept_ui_core::presentation::applies_words(&m, &r.rule.applies_to) {
        row = row.child(
            text(what)
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        );
    }
    row.into_element()
}
pub(super) fn enforcement_word(m: &Model, e: precept_ui_core::operator::Enforcement) -> String {
    m.word(match e {
        precept_ui_core::operator::Enforcement::Advisory => Msg::EnforcementAdvisory,
        precept_ui_core::operator::Enforcement::Verify => Msg::EnforcementVerify,
        precept_ui_core::operator::Enforcement::Hard => Msg::EnforcementHard,
    })
    .into()
}
/// Rows loaded in batches: a virtualized list in the page's scroll that asks
/// for the next batch as it nears the end, and a footer that says whether more
/// exist (with the same load as a button, for keyboard and terminal).
pub(super) fn loaded_list(
    model: Signal<Model>,
    group_header: Option<String>,
    ids: Vec<i64>,
    row: impl Fn(usize) -> AnyElement + 'static,
    more: bool,
    load: impl Fn() + 'static,
) -> AnyElement {
    let load = std::rc::Rc::new(load);
    let count = ids.len();
    let footer = if more {
        let load = load.clone();
        ui::button(model, "")
            .label_fn(move || model.with(|m| m.word(Msg::LoadMore)).into())
            .size(ui::ButtonSize::Small)
            .variant(ui::ButtonVariant::Ghost)
            .icon(icons::REFRESH)
            .disabled(move || !available(model) || model.get().operator.busy)
            .loading(move || model.get().operator.busy)
            .on_press(move || load())
            .into_element()
    } else {
        text(model.with(|m| m.word(Msg::AllLoaded)))
            .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
            .text_color(move || palette(model).muted)
            .into_element()
    };
    let body = view().w_full().gap_2().flex_shrink_0();
    let row = std::rc::Rc::new(row);
    let mut list = nsh_core::element::list(count, move |at: Position| {
        let row = row.clone();
        dynamic(move || {
            let index = at.index();
            if index < count {
                row(index)
            } else {
                crate::ui::nothing()
            }
        })
    })
    .keys(move || ids.clone())
    .viewport(ListViewport::Parent)
    .estimated_item_size(px(60.0))
    .separator(move || view().h(px(1.0)).bg(move || palette(model).hairline));
    if more {
        list = list.on_load_more(move || load());
    }
    let mut container = ui::list_surface(model);
    if let Some(header) = group_header {
        container = container
            .child(ui::list_group_header(model, header, None))
            .child(view().h(px(1.0)).bg(move || palette(model).hairline));
    }
    body.child(container.child(list))
        .child(view().w_full().items_start().py_1().child(footer))
        .into_element()
}
