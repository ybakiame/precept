use super::actions::{send, submit};
use super::formatting::{literal, review_literal, scope_label};
use super::*;

/// The prepared operation, committed only by Apply: what it does, to which
/// exact record, the disclosures, and the request itself behind "Show request".
/// `destructive` builds the delete tier's (danger) variant.
pub(super) fn apply_dialog(model: Signal<Model>, destructive: bool) -> impl IntoElement {
    let raw = signal(false);
    let is_delete = move |m: &Model| {
        matches!(
            m.operator
                .review
                .as_ref()
                .and_then(|r| r.mutation.as_ref())
                .map(|m| &m.command),
            Some(Command::DeletePreference { .. })
        )
    };
    let dialog = if destructive {
        ui::alert_dialog(model, "").icon(icons::ALERT, ui::DialogTone::Danger)
    } else {
        ui::dialog(model, "").icon(icons::CHECK, ui::DialogTone::Accent)
    };
    dialog
        .size(ui::DialogSize::Medium)
        .title_fn(move || model.with(|m| m.word(Msg::OperatorReview)).into())
        .description_fn(move || model.with(|m| m.word(Msg::OperatorPending)).into())
        .content_fn(move || {
            view()
                .gap_2()
                .child(dynamic(move || {
                    let m = model.get();
                    let Some(review) = &m.operator.review else {
                        return crate::ui::nothing();
                    };
                    let mut lines = vec![review.method.clone()];
                    if let Some(r) = &review.record {
                        lines.push(format!(
                            "#{} · {} · {} · r{} · {}…",
                            r.id,
                            sanitize(&r.key, 80),
                            scope_label(m.locale, &r.scope),
                            r.revision,
                            r.proposal_digest.chars().take(16).collect::<String>()
                        ));
                    }
                    if let Some(mutation) = &review.mutation {
                        match &mutation.command {
                            Command::ConfirmPreference { .. } => {
                                lines.push(m.word(Msg::OperatorPeerWarning).into())
                            }
                            Command::DeprecatePreference { .. } => {
                                lines.push(m.word(Msg::ReviewDeprecateImpact).into())
                            }
                            Command::DeletePreference { .. } => {
                                lines.push(m.word(Msg::ReviewDeleteBody).into())
                            }
                            Command::SuggestPreference {
                                scope, key, value, ..
                            }
                            | Command::AuthorPreference {
                                scope, key, value, ..
                            } => {
                                lines.push(scope_label(m.locale, scope));
                                lines.push(sanitize(key, 120));
                                lines.extend(literal(value).into_iter().take(6));
                            }
                            Command::ImportBatch { items, .. } => {
                                lines.push(
                                    m.word(Msg::ImportLine)
                                        .replace("{n}", &items.len().to_string()),
                                );
                                for i in items {
                                    lines.push(format!(
                                        "{} · {}",
                                        sanitize(&i.key, 120),
                                        scope_label(m.locale, &i.scope)
                                    ));
                                }
                                lines.push(m.word(Msg::OperatorPeerWarning).into());
                            }
                            Command::DecideBatch {
                                decision, items, ..
                            } => {
                                let confirm =
                                    *decision == precept_ui_core::operator::BatchDecision::Confirm;
                                lines.push(
                                    m.word(if confirm {
                                        Msg::BatchConfirmLine
                                    } else {
                                        Msg::BatchRejectLine
                                    })
                                    .replace("{n}", &items.len().to_string()),
                                );
                                let (listed, _) = m.operator.batch_records();
                                for i in items {
                                    let key = listed
                                        .iter()
                                        .find(|r| r.id == i.id)
                                        .map(|r| sanitize(&r.key, 80))
                                        .unwrap_or_default();
                                    lines.push(format!(
                                        "#{} · {} · {}…",
                                        i.id,
                                        key,
                                        i.proposal_digest.chars().take(12).collect::<String>()
                                    ));
                                }
                                if confirm {
                                    lines.push(m.word(Msg::OperatorPeerWarning).into());
                                }
                            }
                            Command::RevisePreference {
                                id,
                                key,
                                value,
                                tags,
                                ..
                            } => {
                                lines.push(
                                    m.word(
                                        if review
                                            .record
                                            .as_ref()
                                            .is_some_and(|record| record.status == "confirmed")
                                        {
                                            Msg::EditRuleHelp
                                        } else {
                                            Msg::EditSuggestionHelp
                                        },
                                    )
                                    .replace("{id}", &id.to_string()),
                                );
                                lines.push(format!(
                                    "{} · {}",
                                    sanitize(key, 120),
                                    precept_ui_core::presentation::hashtags(tags)
                                ));
                                lines.extend(literal(value).into_iter().take(6));
                            }
                            _ => {}
                        }
                        if let Some(note) = mutation.command.note() {
                            lines.push(format!(
                                "{}: {}",
                                m.word(Msg::DecisionNote),
                                sanitize(note, 500)
                            ));
                        }
                    }
                    if raw.get() {
                        if let Some(record) = &review.record {
                            lines.extend(review_literal(
                                review,
                                m.operator.digest_expanded,
                                &serde_json::to_string(record).unwrap_or_default(),
                            ));
                        }
                        if let Some(mutation) = &review.mutation {
                            lines.extend(review_literal(
                                review,
                                m.operator.digest_expanded,
                                &serde_json::to_string(mutation).unwrap_or_default(),
                            ));
                        } else {
                            lines.extend(literal(&review.params.to_string()));
                        }
                    }
                    card(model, m.word(Msg::OperatorReview), lines).into_element()
                }))
                .child(
                    ui::button(model, "")
                        .label_fn(move || {
                            model
                                .get()
                                .word(if raw.get() {
                                    Msg::HideRequest
                                } else {
                                    Msg::ShowRequest
                                })
                                .into()
                        })
                        .size(ui::ButtonSize::Small)
                        .variant(ui::ButtonVariant::Ghost)
                        .on_press(move || raw.update(|r| *r = !*r)),
                )
                .into_element()
        })
        .cancel_fn(move || model.with(|m| m.word(Msg::OperatorCancel)).into())
        .confirm_fn(move || model.with(|m| m.word(Msg::OperatorCommit)).into())
        .confirm_disabled(move || !available(model) || model.get().operator.busy)
        .open(move || {
            let m = model.get();
            m.operator.open && m.operator.review.is_some() && is_delete(&m) == destructive
        })
        .on_cancel(move || {
            raw.set(false);
            model.update(|m| {
                m.operator.review = None;
                m.operator.delete_arm = None;
            })
        })
        .on_confirm(move || {
            raw.set(false);
            submit(model)
        })
}

/// A write whose reply was lost: the outcome is unknown until the identical
/// request is retried (or abandoned). Inline, not a toast: it needs a decision.
pub(super) fn unknown_banner(model: Signal<Model>) -> impl IntoElement {
    view()
        .gap_2()
        .style_when(
            move || !model.get().operator.outcome_unknown,
            |s| s.hidden(),
        )
        .child(
            text(move || model.with(|m| m.word(Msg::OperatorUnknown)))
                .text_color(move || palette(model).warning),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(word_action(
                    model,
                    Msg::OperatorRetry,
                    move || {
                        let m = model.get();
                        !m.operator.busy
                            && m.operator
                                .pending
                                .as_ref()
                                .is_some_and(|p| m.operator_current(p))
                    },
                    move || {
                        let mut request = None;
                        model.update(|m| request = m.operator_retry());
                        if let Some(r) = request {
                            send(model, r);
                        }
                    },
                ))
                .child(word_action(
                    model,
                    Msg::OperatorAbandon,
                    move || !model.get().operator.busy,
                    move || {
                        model.update(|m| {
                            m.operator.outcome_unknown = false;
                            m.operator.review = None;
                            m.operator.invalidate();
                            m.operator.error = Some("OutcomeUnknown".into());
                        })
                    },
                )),
        )
}
