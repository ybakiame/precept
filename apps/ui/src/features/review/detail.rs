use super::actions::{available, open_delete, refresh, review, status_is, write_grant};
use super::formatting::{disguising, literal, origin_label, scope_label};
use super::records::status_word;
use super::*;
use precept_ui_core::operator::Enforcement;
use precept_ui_core::presentation::relative_ms;

fn sheet_label(model: Signal<Model>, title: impl Into<SharedString>) -> AnyElement {
    text(title.into())
        .role(AccessibilityRole::Header)
        .text_size(px(ui::scale::text::CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || palette(model).muted)
        .into_element()
}

fn check_row(model: Signal<Model>, ok: bool, line: String) -> AnyElement {
    view()
        .flex_row()
        .items_start()
        .gap_2()
        .child(
            view()
                .pt_0p5()
                .flex_shrink_0()
                .text_color(move || {
                    if ok {
                        palette(model).success
                    } else {
                        palette(model).warning
                    }
                })
                .child(ui::icon::glyph(
                    if ok { icons::CHECK } else { icons::ALERT },
                    ui::scale::icon::SM,
                )),
        )
        .child(
            text(line)
                .flex_1()
                .min_w_0()
                .text_size(px(ui::scale::text::CAPTION))
                .text_color(move || {
                    if ok {
                        palette(model).text
                    } else {
                        palette(model).warning
                    }
                })
                .selectable(true),
        )
        .into_element()
}

/// The Detail body inside the record sheet: one decision at a time — what
/// changes (or the new rule text), where it applies, checks, and provenance.
/// Decision actions live in the pinned sheet footer ([`detail_footer`]).
pub(super) fn detail_tab(model: Signal<Model>) -> AnyElement {
    let m = model.get();
    let mut body = view().gap_4().flex_shrink_0();
    let Some(record) = m.operator.record() else {
        return body
            .child(
                ui::empty(model, m.word(Msg::ReviewNoSelection))
                    .description(m.word(Msg::ReviewQueueEmptyHelp)),
            )
            .into_element();
    };
    let Some(inspect) = m
        .operator
        .inspect
        .as_ref()
        .filter(|i| i.record.id == record.id)
    else {
        return body
            .child(word_action(
                model,
                Msg::ReviewInspect,
                move || available(model) && model.get().operator.record().is_some(),
                move || refresh(model, "profile.review.inspect"),
            ))
            .into_element();
    };
    let r = &inspect.record;
    let digest = if m.operator.digest_expanded {
        r.proposal_digest.clone()
    } else {
        format!(
            "{}…",
            r.proposal_digest.chars().take(16).collect::<String>()
        )
    };
    let variant = match r.status.as_str() {
        "confirmed" => ui::BadgeVariant::Success,
        "suggested" => ui::BadgeVariant::Warning,
        _ => ui::BadgeVariant::Neutral,
    };
    let caption = |s: String| {
        text(s)
            .text_size(px(ui::scale::text::CAPTION))
            .text_color(move || palette(model).muted)
    };

    // Status + source strip
    body = body.child(
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(ui::badge(model, status_word(&m, &r.status)).variant(variant))
            .child(caption(format!(
                "{} · {} {}",
                scope_label(m.locale, &r.scope),
                m.word(Msg::ReviewSource),
                origin_label(m.locale, r.origin)
            ))),
    );

    // 1. What changes (diff against replaced rule) or Rule text
    let updating_old = if r.status == "suggested"
        && let Some(peer) = inspect.peer_demotions.first()
    {
        m.operator.update_of.as_ref().filter(|o| o.id == peer.id)
    } else {
        None
    };
    if let Some(old) = updating_old {
        body = body.child(update_section(model, &m, old, r));
    } else {
        let is_new_suggestion = r.status == "suggested";
        let value_box = view()
            .w_full()
            .p_3()
            .rounded(px(ui::scale::radius::CONTROL))
            .border_1()
            .border_color(move || palette(model).hairline)
            .bg(move || {
                if is_new_suggestion {
                    palette(model).success.opacity(0.08)
                } else {
                    palette(model).panel
                }
            })
            .child(if disguising(&r.value) || disguising(&r.key) {
                let mut lines = view().gap_0p5();
                for line in literal(&r.key).into_iter().chain(literal(&r.value)) {
                    lines = lines.child(text(line).font_family(crate::ui::fonts::UI_MONO));
                }
                lines.into_element()
            } else {
                scroll()
                    .max_h(px(280.0))
                    .w_full()
                    .child(ui::markdown_view(model, r.value.clone()))
                    .into_element()
            });
        body = body.child(
            view()
                .gap_1p5()
                .child(sheet_label(model, m.word(Msg::ReviewSheetRuleText)))
                .child(value_box),
        );
    }

    // 2. Where it applies (clean property rows, no nested box)
    let paths_value = if r.rule.applies_to.paths.is_empty() {
        m.word(Msg::ReviewEverywhere).to_owned()
    } else {
        r.rule
            .applies_to
            .paths
            .iter()
            .map(|p| sanitize(p, 256))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let enforcement_desc = m.word(match r.rule.enforcement {
        Enforcement::Advisory => Msg::ReviewEnforcementAdvisoryDesc,
        Enforcement::Verify => Msg::ReviewEnforcementVerifyDesc,
        Enforcement::Hard => Msg::ReviewEnforcementHardDesc,
    });
    let mut props = ui::properties(model)
        .row(m.word(Msg::ReviewAffectedFiles), paths_value)
        .row(m.word(Msg::RuleAuthorEnforcement), enforcement_desc);
    if r.rule.priority != 0 {
        props = props.row(m.word(Msg::RuleAuthorPriority), r.rule.priority.to_string());
    }
    if let Some(what) = precept_ui_core::presentation::applies_words(&m, &r.rule.applies_to) {
        props = props.row(m.word(Msg::ReviewSheetWhereApplies), what);
    }
    let mut applies = view()
        .gap_2()
        .child(sheet_label(model, m.word(Msg::ReviewSheetWhereApplies)))
        .child(props);
    if !r.tags.is_empty() {
        applies = applies.child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(
                    text(m.word(Msg::OperatorTags))
                        .w(px(ui::scale::layout::LABEL_LANE))
                        .flex_shrink_0()
                        .text_size(px(ui::scale::text::BODY))
                        .text_color(move || palette(model).muted),
                )
                .child(ui::tag_list(model, &r.tags)),
        );
    }
    body = body.child(applies);

    // 3. Checks (peer demotions, related records, retained gate evidence)
    let mut checks = view()
        .gap_1p5()
        .child(sheet_label(model, m.word(Msg::ReviewSheetChecks)));
    if inspect.peer_demotion_total > 0 {
        let mut ids = inspect
            .peer_demotions
            .iter()
            .map(|p| p.id.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        if (inspect.peer_demotion_total as usize) > inspect.peer_demotions.len() {
            ids.push_str(", …");
        }
        let disclosure = tr(m.locale, Msg::ReviewPeerDemotion)
            .replace("{count}", &inspect.peer_demotion_total.to_string())
            .replace("{ids}", &ids);
        checks = checks.child(check_row(model, false, disclosure));
    } else if r.status == "suggested" {
        checks = checks.child(check_row(
            model,
            true,
            m.word(Msg::ReviewSheetNoSameKey).to_owned(),
        ));
    }
    if inspect.related.is_empty() {
        checks = checks.child(check_row(
            model,
            true,
            m.word(Msg::ReviewSheetNoNearDuplicate).to_owned(),
        ));
    } else {
        for related in &inspect.related {
            let relation = match related.relation {
                precept_ui_core::operator::ReviewRelation::Duplicate => Msg::ReviewDuplicate,
                precept_ui_core::operator::ReviewRelation::SameKey => Msg::ReviewSameKey,
                precept_ui_core::operator::ReviewRelation::SameValue => Msg::ReviewSameValue,
            };
            checks = checks.child(check_row(
                model,
                false,
                format!(
                    "{} · #{} · {} · r{}",
                    m.word(relation),
                    related.id,
                    sanitize(&related.key, 120),
                    related.revision
                ),
            ));
        }
        if inspect.related_total > inspect.related.len() as i64 {
            checks = checks.child(caption(m.word(Msg::ReviewRelatedTruncated).into()));
        }
    }
    if let Some(evidence) = inspect.evidence {
        if evidence.gate_denials == 0 {
            checks = checks.child(caption(m.word(Msg::ReviewEvidenceNone).into()));
        } else {
            checks = checks.child(caption(
                m.word(Msg::ReviewEvidenceCount)
                    .replace("{count}", &evidence.gate_denials.to_string()),
            ));
            if let Some(last) = evidence.last_gate_denial_ms {
                let t = relative_ms(m.locale, last);
                let line = m
                    .word(Msg::ReviewLastGateDenial)
                    .replace("{time}", &t.relative);
                checks = checks.child(ui::time_text(model, line, t.absolute));
            }
        }
    } else {
        checks = checks.child(caption(m.word(Msg::ReviewEvidenceGlobal).into()));
    }
    if r.status == "confirmed" {
        checks = checks.child(caption(m.word(Msg::ReviewDeprecateImpact).into()));
    }
    body = body.child(checks);

    // 4. Provenance and digest (quiet one-line strip + info popover)
    body = body.child(
        view()
            .gap_1()
            .child(sheet_label(model, m.word(Msg::ReviewSheetProvenance)))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(caption(format!(
                        "#{} · {} {} · {} {}",
                        r.id,
                        m.word(Msg::ReviewRevision),
                        r.revision,
                        m.word(Msg::ReviewDigest),
                        digest
                    )))
                    .child(
                        ui::button(model, "")
                            .test_id("review.digest-toggle")
                            .label_fn(move || {
                                let m = model.get();
                                m.word(if m.operator.digest_expanded {
                                    Msg::ReviewDigestCollapse
                                } else {
                                    Msg::ReviewDigestExpand
                                })
                                .into()
                            })
                            .size(ui::ButtonSize::Small)
                            .variant(ui::ButtonVariant::Ghost)
                            .on_press(move || {
                                model.update(|m| {
                                    m.operator.digest_expanded = !m.operator.digest_expanded
                                })
                            }),
                    )
                    .child(ui::info(
                        model,
                        move || model.get().word(Msg::ReviewNotesTitle).into(),
                        move || {
                            let m = model.get();
                            format!(
                                "{}\n\n{}",
                                m.word(Msg::ReviewProvenanceNote),
                                m.word(Msg::ReviewContractNote)
                            )
                            .into()
                        },
                    )),
            ),
    );
    body.into_element()
}

/// Pinned decision footer for the record sheet: one decision at a time.
/// For a suggested record, Reject (Default) + Confirm (Primary) are the only
/// primary pair on the trailing edge, with Edit… / Delete… on the leading edge.
pub(super) fn detail_footer(model: Signal<Model>, delete_open: Signal<bool>) -> AnyElement {
    let state = computed(move || {
        let m = model.get();
        let status = m.operator.record().map(|r| r.status.clone());
        let inspected = m
            .operator
            .record()
            .zip(m.operator.inspect.as_ref())
            .is_some_and(|(r, i)| i.record.id == r.id);
        let editable = m
            .operator
            .record()
            .is_some_and(precept_ui_core::operator::editable);
        (status, inspected, editable, m.operator.mode, m.locale)
    });
    dynamic(move || {
        let (Some(status), inspected, editable, mode, _) = state.get() else {
            return view().into_element();
        };
        if !inspected {
            return view().into_element();
        }
        let mut left = view().flex_row().flex_wrap().items_center().gap_1p5();
        if editable {
            left = left.child(
                ui::button(model, "")
                    .test_id("review.edit")
                    .label_fn(move || model.get().word(Msg::EditSuggestion).into())
                    .variant(ui::ButtonVariant::Ghost)
                    .size(ui::ButtonSize::Small)
                    .disabled(move || {
                        !(available(model)
                            && write_grant(model)
                            && model
                                .get()
                                .operator
                                .record()
                                .is_some_and(precept_ui_core::operator::editable))
                    })
                    .on_press(move || {
                        model.update(|m| {
                            m.operator.start_revision();
                        })
                    }),
            );
        }
        if status == "confirmed" && mode == ReviewMode::Project {
            left = left.child(
                ui::button(model, "")
                    .test_id("review.export")
                    .label_fn(move || model.get().word(Msg::ExportRule).into())
                    .variant(ui::ButtonVariant::Ghost)
                    .size(ui::ButtonSize::Small)
                    .disabled(move || {
                        !(available(model)
                            && status_is(model, "confirmed")
                            && !model.get().operator.export_busy)
                    })
                    .on_press(move || open_export(model)),
            );
        }
        left = left.child(
            ui::button(model, "")
                .test_id("review.delete")
                .label_fn(move || model.get().word(Msg::ReviewDelete).into())
                .variant(if status == "suggested" {
                    ui::ButtonVariant::Ghost
                } else {
                    ui::ButtonVariant::Danger
                })
                .size(ui::ButtonSize::Small)
                .disabled(move || {
                    !(available(model)
                        && write_grant(model)
                        && model.get().operator.record().is_some())
                })
                .on_press(move || open_delete(model, delete_open)),
        );

        let mut right = view().flex_row().flex_wrap().items_center().gap_2();
        if status == "suggested" {
            right = right
                .child(
                    ui::button(model, "")
                        .test_id("review.reject")
                        .label_fn(move || model.get().word(Msg::OperatorReject).into())
                        .variant(ui::ButtonVariant::Default)
                        .disabled(move || {
                            !(available(model)
                                && write_grant(model)
                                && status_is(model, "suggested"))
                        })
                        .on_press(move || review(model, "reject")),
                )
                .child(
                    ui::button(model, "")
                        .test_id("review.confirm")
                        .label_fn(move || model.get().word(Msg::OperatorConfirm).into())
                        .variant(ui::ButtonVariant::Primary)
                        .disabled(move || {
                            !(available(model)
                                && write_grant(model)
                                && status_is(model, "suggested"))
                        })
                        .on_press(move || review(model, "confirm")),
                );
        } else if status == "confirmed" {
            right = right.child(
                ui::button(model, "")
                    .test_id("review.deprecate")
                    .label_fn(move || model.get().word(Msg::ReviewDeprecate).into())
                    .variant(ui::ButtonVariant::Default)
                    .disabled(move || {
                        !(available(model) && write_grant(model) && status_is(model, "confirmed"))
                    })
                    .on_press(move || review(model, "deprecate")),
            );
        }

        view()
            .w_full()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(left)
            .child(right)
            .into_element()
    })
    .into_element()
}

/// Reads the confirmed rule `id` an inspected suggestion would replace.
pub(super) fn fetch_update_of(
    model: Signal<Model>,
    scope: precept_ui_core::operator::Scope,
    id: i64,
) {
    crate::features::profile::call(
        model,
        "profile.preferences.get",
        serde_json::json!({"scope": scope, "id": id}),
        move |_, m, r| {
            if let Ok(v) = r
                && let Ok(record) = serde_json::from_value::<
                    precept_ui_core::operator::PreferenceRecord,
                >(v["record"].clone())
                && record.id == id
            {
                m.operator.update_of = Some(record);
            }
        },
    );
}

/// "Updates #N": the confirmed rule's text against the suggestion's, and
/// what else changes.
pub(super) fn update_section(
    model: Signal<Model>,
    m: &Model,
    old: &precept_ui_core::operator::PreferenceRecord,
    new: &precept_ui_core::operator::PreferenceRecord,
) -> AnyElement {
    let caption = |s: String| {
        text(s)
            .text_size(px(ui::scale::text::CAPTION))
            .text_color(move || palette(model).muted)
    };
    let mut section = view()
        .gap_1p5()
        .child(sheet_label(
            model,
            m.word(Msg::UpdatesRule)
                .replace("{id}", &old.id.to_string())
                .replace("{key}", &sanitize(&old.key, 120)),
        ))
        .child(caption(m.word(Msg::UpdatesRuleHelp).into()));
    section = section.child(ui::text_diff(model, old.value.clone(), new.value.clone()));

    if old.tags != new.tags {
        section = section.child(caption(
            m.word(Msg::UpdatesTags)
                .replace("{old}", &precept_ui_core::presentation::hashtags(&old.tags))
                .replace("{new}", &precept_ui_core::presentation::hashtags(&new.tags)),
        ));
    }
    if old.rule != new.rule {
        section = section.child(caption(m.word(Msg::UpdatesOptions).into()));
    }
    section.into_element()
}

/// Reads what writing the inspected confirmed convention as a rule file
/// would do, and opens the preview.
pub(super) fn open_export(model: Signal<Model>) {
    let m = model.get();
    let (Some(project), Some(id)) = (m.project().map(|p| p.name.clone()), m.operator.selected_id)
    else {
        return;
    };
    model.update(|m| m.operator.export_busy = true);
    crate::features::profile::call(
        model,
        "rules.export",
        serde_json::json!({"project": project, "id": id}),
        move |_, m, r| {
            m.operator.export_busy = false;
            match r.and_then(|v| {
                serde_json::from_value::<precept_ui_core::operator::RuleExport>(v)
                    .map_err(|_| "Unavailable")
            }) {
                Ok(preview) => {
                    m.operator.export = Some((
                        precept_ui_core::operator::ExportTarget::Convention(id),
                        preview,
                    ));
                }
                Err(code) => ui::notify(ui::Tone::Error, code),
            }
        },
    );
}

/// Writes the previewed rule file, guarded by the digest the preview saw.
pub(super) fn write_export(model: Signal<Model>) {
    let m = model.get();
    let (Some(project), Some((target, preview))) = (
        m.project().map(|p| p.name.clone()),
        m.operator.export.clone(),
    ) else {
        return;
    };
    let (method, params) = match target {
        precept_ui_core::operator::ExportTarget::Convention(id) => (
            "rules.export.apply",
            serde_json::json!({"project": project, "id": id, "enabled": true,
                "expected_sha256": preview.sha256}),
        ),
        precept_ui_core::operator::ExportTarget::Builtin(id) => (
            "rules.builtin.export.apply",
            serde_json::json!({"project": project, "id": id, "enabled": true,
                "expected_sha256": preview.sha256}),
        ),
    };
    model.update(|m| m.operator.export_busy = true);
    crate::features::profile::call(model, method, params, move |model, m, r| {
        m.operator.export_busy = false;
        match r {
            Ok(v) => {
                m.operator.export = None;
                ui::notify(
                    ui::Tone::Success,
                    m.word(if v["action"] == "updated" {
                        Msg::ToastExportUpdated
                    } else {
                        Msg::ToastExported
                    }),
                );
                // The new file shows as pending on Preferences & contracts.
                // Not inside this update: the loader updates the model itself.
                spawn(async move { crate::load(model) });
            }
            Err("Conflict") => ui::notify(ui::Tone::Error, m.word(Msg::ExportChanged)),
            Err(code) => ui::notify(ui::Tone::Error, code),
        }
    });
}

/// The rule file preview: path, what writing does, and the exact text.
/// Writing is offered only for an absent path and a valid file.
pub(crate) fn export_dialog(model: Signal<Model>) -> impl IntoElement {
    let preview = move || model.get().operator.export.clone().map(|(_, p)| p);
    ui::dialog(model, "")
        .size(ui::DialogSize::Large)
        .title_fn(move || model.get().word(Msg::ExportTitle).into())
        .description_fn(move || {
            preview()
                .map(|p| sanitize(&p.path, 160))
                .unwrap_or_default()
                .into()
        })
        .content_fn(move || {
            let m = model.get();
            let Some(p) = preview() else {
                return view().into_element();
            };
            let state = match (p.valid, p.state.as_str()) {
                (false, _) => Some((Msg::ExportInvalid, palette(model).danger)),
                (_, "same") => Some((Msg::ExportSame, palette(model).muted)),
                (_, "different") => Some((Msg::ExportDifferent, palette(model).muted)),
                (_, "invalid") => Some((Msg::ExportInvalidFile, palette(model).danger)),
                _ => None,
            };
            let mut body = view().gap_3().w_full().child(
                text(m.word(Msg::ExportHelp))
                    .text_size(px(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            );
            if let Some((msg, color)) = state {
                body = body.child(
                    text(m.word(msg))
                        .text_size(px(ui::scale::text::CAPTION))
                        .text_color(move || color),
                );
            }
            // An update shows the change; a new file, its text.
            if p.state == "different"
                && let Some(current) = p.current.clone()
            {
                return body
                    .child(ui::text_diff(model, current, p.text))
                    .into_element();
            }
            body.child(
                scroll()
                    .max_h(px(360.0))
                    .w_full()
                    .rounded(px(ui::scale::radius::CONTROL))
                    .bg(move || palette(model).inset)
                    .child(
                        text(p.text)
                            .p_3()
                            .selectable(true)
                            .font_family(crate::ui::fonts::UI_MONO)
                            .text_size(px(ui::scale::text::CAPTION)),
                    ),
            )
            .into_element()
        })
        .cancel_fn(move || model.get().word(Msg::CloseDialog).into())
        .confirm_fn(move || {
            let m = model.get();
            m.word(if preview().is_some_and(|p| p.state == "different") {
                Msg::ExportUpdate
            } else {
                Msg::ExportWrite
            })
            .into()
        })
        .confirm_disabled(move || {
            model.get().operator.export_busy
                || preview()
                    .is_none_or(|p| !p.valid || !matches!(p.state.as_str(), "absent" | "different"))
        })
        .open(move || preview().is_some())
        .on_cancel(move || model.update(|m| m.operator.export = None))
        .on_confirm(move || write_export(model))
}
