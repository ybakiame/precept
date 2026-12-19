use super::report::build_report;
use crate::transfer::export::page;
use crate::transfer::format::{Export, Exported, file_indexes, validate_export};
use precept_ipc::{Error, Location, Result, operator::*};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(in crate::transfer) type PreferenceIdentity = (Scope, String, String, Vec<String>);

#[derive(Clone, PartialEq, Eq)]
pub(in crate::transfer) struct ExistingNote {
    pub(in crate::transfer) kind: String,
    pub(in crate::transfer) title: String,
    pub(in crate::transfer) body: String,
    pub(in crate::transfer) pinned: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::transfer) enum ProjectAction {
    Ready,
    Register,
    Add { root: String },
    Skip,
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::transfer) struct ProjectPlan {
    pub(in crate::transfer) name: String,
    pub(in crate::transfer) action: ProjectAction,
    pub(in crate::transfer) skip_reason: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::transfer) struct Observation {
    pub(in crate::transfer) binding: Binding,
    pub(in crate::transfer) projects: Vec<String>,
    pub(in crate::transfer) unregistered_projects: Vec<String>,
    pub(in crate::transfer) unavailable_projects: Vec<String>,
    pub(in crate::transfer) existing: Vec<PreferenceIdentity>,
    pub(in crate::transfer) commit_sequence: i64,
    pub(in crate::transfer) schema: &'static str,
    pub(in crate::transfer) notes: std::collections::BTreeMap<String, Vec<ExistingNote>>,
}

pub(super) async fn observe(location: &Location) -> Result<Observation> {
    let info = control(location, "profile.info", json!({})).await?;
    if info["selected"] != json!(true) {
        return Err(Error::Unavailable);
    }
    let binding: Binding =
        serde_json::from_value(info["binding"].clone()).map_err(|_| Error::Unavailable)?;
    let listed = control(location, "project.list", json!({})).await?;
    let mut projects = Vec::new();
    let mut unregistered_projects = Vec::new();
    let mut unavailable_projects = Vec::new();
    for entry in listed.as_array().ok_or(Error::Unavailable)? {
        let Some(name) = entry.get("name").and_then(Value::as_str) else {
            continue;
        };
        match entry.get("state").and_then(Value::as_str) {
            Some("ready") => projects.push(name.to_owned()),
            Some("unregistered") => unregistered_projects.push(name.to_owned()),
            Some(_) => unavailable_projects.push(name.to_owned()),
            None => {}
        }
    }
    let mut existing = Vec::new();
    let mut scopes = vec![Scope::Global];
    scopes.extend(
        projects
            .iter()
            .map(|name| Scope::Project { name: name.clone() }),
    );
    for scope in scopes {
        let mut after = 0;
        loop {
            let page = page(location, &scope, after).await?;
            if page.binding != binding {
                return Err(Error::StaleGeneration);
            }
            existing.extend(
                page.records
                    .into_iter()
                    .map(|r| (r.scope, r.key, r.value, r.tags)),
            );
            match page.next_after_id {
                Some(next) if next > after => after = next,
                _ => break,
            }
        }
    }
    // Review count is a read-only way to obtain the Profile-wide commit
    // watermark. It is not an expected revision on the write itself.
    let count: ReviewCount = serde_json::from_value(
        control(
            location,
            "profile.review.count",
            json!({"scope":Scope::Global}),
        )
        .await?,
    )
    .map_err(|_| Error::Unavailable)?;
    if count.binding != binding || count.commit_sequence < 0 {
        return Err(Error::StaleGeneration);
    }
    // These exact native Profile reads validate the one supported schema;
    // there is no version negotiation, migration or downgrade path.
    let schema = "Version3";
    let mut notes = std::collections::BTreeMap::new();
    for project in &projects {
        let list = control(location, "memories.list", json!({"project":project})).await?;
        let mut entries = Vec::new();
        for entry in list["entries"].as_array().ok_or(Error::Unavailable)? {
            entries.push(ExistingNote {
                kind: entry["kind"].as_str().ok_or(Error::Unavailable)?.into(),
                title: entry["title"].as_str().ok_or(Error::Unavailable)?.into(),
                body: entry["body"].as_str().ok_or(Error::Unavailable)?.into(),
                pinned: entry["pinned"] == json!(true),
            });
        }
        notes.insert(project.clone(), entries);
    }
    Ok(Observation {
        binding,
        projects,
        unregistered_projects,
        unavailable_projects,
        existing,
        commit_sequence: count.commit_sequence,
        schema,
        notes,
    })
}

async fn plan_projects(
    location: &Location,
    export: &Export,
    observation: &Observation,
) -> Result<Vec<ProjectPlan>> {
    let mut plans = Vec::new();
    let mut seen_names: BTreeSet<String> = observation
        .projects
        .iter()
        .chain(observation.unregistered_projects.iter())
        .chain(observation.unavailable_projects.iter())
        .map(|n| n.to_ascii_lowercase())
        .collect();
    let mut planned_roots: Vec<std::path::PathBuf> = Vec::new();
    let mut listed_names = BTreeSet::new();

    for p in &export.projects {
        listed_names.insert(p.name.clone());
        if observation.projects.contains(&p.name) {
            plans.push(ProjectPlan {
                name: p.name.clone(),
                action: ProjectAction::Ready,
                skip_reason: None,
            });
            continue;
        }
        if observation.unregistered_projects.contains(&p.name) {
            plans.push(ProjectPlan {
                name: p.name.clone(),
                action: ProjectAction::Register,
                skip_reason: None,
            });
            continue;
        }
        if observation.unavailable_projects.contains(&p.name) {
            plans.push(ProjectPlan {
                name: p.name.clone(),
                action: ProjectAction::Skip,
                skip_reason: Some("unavailable".into()),
            });
            continue;
        }
        if !project_name_valid(&p.name) {
            plans.push(ProjectPlan {
                name: p.name.clone(),
                action: ProjectAction::Skip,
                skip_reason: Some("invalid_project".into()),
            });
            continue;
        }
        if !seen_names.insert(p.name.to_ascii_lowercase()) {
            plans.push(ProjectPlan {
                name: p.name.clone(),
                action: ProjectAction::Skip,
                skip_reason: Some("conflict".into()),
            });
            continue;
        }
        let check = control(location, "project.check", json!({"root": p.root})).await?;
        if check["ok"] == json!(true)
            && let Some(root) = check["root"].as_str()
        {
            let path = std::path::PathBuf::from(root);
            if planned_roots
                .iter()
                .any(|other| other.starts_with(&path) || path.starts_with(other))
            {
                plans.push(ProjectPlan {
                    name: p.name.clone(),
                    action: ProjectAction::Skip,
                    skip_reason: Some("overlaps_project".into()),
                });
            } else {
                planned_roots.push(path);
                plans.push(ProjectPlan {
                    name: p.name.clone(),
                    action: ProjectAction::Add {
                        root: root.to_owned(),
                    },
                    skip_reason: None,
                });
            }
        } else {
            let reason = check["reason"].as_str().unwrap_or("not_found").to_owned();
            plans.push(ProjectPlan {
                name: p.name.clone(),
                action: ProjectAction::Skip,
                skip_reason: Some(reason),
            });
        }
    }

    // Older exports without `projects` may still target a project already
    // present in daemon state as `unregistered`.
    for name in export
        .preferences
        .iter()
        .filter_map(|p| match &p.scope {
            Scope::Project { name } => Some(name),
            Scope::Global => None,
        })
        .chain(export.memory.iter().map(|n| &n.project))
    {
        if !listed_names.contains(name)
            && observation.unregistered_projects.contains(name)
            && listed_names.insert(name.clone())
        {
            plans.push(ProjectPlan {
                name: name.clone(),
                action: ProjectAction::Register,
                skip_reason: None,
            });
        }
    }

    Ok(plans)
}

pub(in crate::transfer) fn effective_projects(
    observation: &Observation,
    project_plans: &[ProjectPlan],
) -> Vec<String> {
    let mut projects = observation.projects.clone();
    for plan in project_plans {
        if matches!(
            plan.action,
            ProjectAction::Register | ProjectAction::Add { .. }
        ) && !projects.contains(&plan.name)
        {
            projects.push(plan.name.clone());
        }
    }
    projects
}

pub(super) fn project_name_valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

pub(in crate::transfer) fn preference_identity(p: &Exported) -> Option<PreferenceIdentity> {
    let tags = canonical_tags(&p.tags)?;
    Some((p.scope.clone(), p.key.clone(), p.value.clone(), tags))
}

fn preference_refusal(p: &Exported, projects: &[String]) -> Option<&'static str> {
    if !matches!(p.status.as_str(), "confirmed" | "suggested") {
        return Some("status");
    }
    if let Scope::Project { name } = &p.scope
        && (!project_name_valid(name) || !projects.iter().any(|project| project == name))
    {
        return Some(if project_name_valid(name) {
            "not_served"
        } else {
            "invalid_scope"
        });
    }
    if canonical_tags(&p.tags).is_none() {
        return Some("tags");
    }
    let text_ok = |s: &str, max| {
        !s.contains('\0')
            && s.chars().count() <= max
            && s.chars().any(|c| !c.is_control() && !c.is_whitespace())
    };
    if !text_ok(&p.key, 120) || !text_ok(&p.value, 4096) || !p.rule.valid() {
        return Some("invalid_record");
    }
    None
}

pub(in crate::transfer) fn preference_plan(
    export: &Export,
    projects: &[String],
    existing: &[PreferenceIdentity],
) -> Vec<Value> {
    let indexes = file_indexes(export);
    let mut known = existing.to_vec();
    let mut plans = Vec::with_capacity(export.preferences.len() + export.dropped.len());
    for (index, p) in export.preferences.iter().enumerate() {
        let file_index = indexes[index];
        let reason = preference_refusal(p, projects).or_else(|| {
            let identity = preference_identity(p)?;
            if known.contains(&identity) {
                Some(if existing.contains(&identity) {
                    "exists"
                } else {
                    "source_duplicate"
                })
            } else {
                known.push(identity);
                None
            }
        });
        let action = if reason.is_some() {
            "skip"
        } else if p.status == "confirmed" {
            "confirm"
        } else {
            "suggest"
        };
        plans.push(json!({
            "file_index":file_index,
            "action":action,
            "conflict":matches!(reason, Some("exists" | "source_duplicate")).then_some(reason),
            "skip_reason":reason
        }));
    }
    let mut omitted = export.dropped.to_vec();
    omitted.sort_unstable();
    for file_index in omitted {
        plans.push(json!({
            "file_index":file_index,
            "action":"skip",
            "conflict":null,
            "skip_reason":"environment"
        }));
    }
    plans.sort_by_key(|plan| plan["file_index"].as_u64().unwrap_or(0));
    plans
}

fn memory_text(raw: &str, max: usize) -> Option<String> {
    let text = raw.trim();
    (!text.is_empty()
        && text.chars().count() <= max
        && !text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t'))
    .then(|| text.to_owned())
}

fn normalized_title(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(in crate::transfer) fn memory_plan(
    export: &Export,
    observation: &Observation,
    served_projects: &[String],
) -> Value {
    let mut simulated = observation.notes.clone();
    let mut plans = Vec::with_capacity(export.memory.len());
    let mut counts: std::collections::BTreeMap<&str, serde_json::Map<String, Value>> =
        Default::default();
    let mut unserved = std::collections::BTreeSet::new();
    for (index, note) in export.memory.iter().enumerate() {
        let project_ok = project_name_valid(&note.project);
        let served = project_ok && served_projects.iter().any(|p| p == &note.project);
        if project_ok && !served {
            unserved.insert(note.project.as_str());
        }
        let kind_ok = matches!(
            note.kind.as_str(),
            "caution" | "lesson" | "attempt" | "environment"
        );
        let title = memory_text(&note.title, 120);
        let body = memory_text(&note.body, 2000);
        let reason = if !project_ok {
            Some("invalid_project")
        } else if !served {
            Some("not_served")
        } else if !kind_ok {
            Some("invalid_kind")
        } else if title.is_none() || body.is_none() {
            Some("invalid_record")
        } else {
            None
        };
        let mut action = "skip";
        let mut pin_change = false;
        if reason.is_none() {
            let title = title.as_deref().unwrap_or_default();
            let body = body.as_deref().unwrap_or_default();
            let entries = simulated.entry(note.project.clone()).or_default();
            let same = entries.iter().position(|entry| {
                entry.kind == note.kind && normalized_title(&entry.title) == normalized_title(title)
            });
            let position = match same {
                Some(position) => {
                    action = if entries[position].body == body {
                        "unchanged"
                    } else {
                        entries[position].body = body.to_owned();
                        "correct"
                    };
                    position
                }
                None => {
                    entries.push(ExistingNote {
                        kind: note.kind.clone(),
                        title: title.to_owned(),
                        body: body.to_owned(),
                        pinned: false,
                    });
                    action = "add";
                    entries.len() - 1
                }
            };
            pin_change = note.pinned && !entries[position].pinned;
            if note.pinned {
                entries[position].pinned = true;
            }
            let count = counts.entry(note.project.as_str()).or_default();
            let n = count.get(action).and_then(Value::as_u64).unwrap_or(0);
            count.insert(action.into(), json!(n + 1));
            if pin_change {
                let n = count.get("pin").and_then(Value::as_u64).unwrap_or(0);
                count.insert("pin".into(), json!(n + 1));
            }
        }
        plans.push(json!({
            "memory_index":index,
            "project":if project_ok { Some(note.project.as_str()) } else { None },
            "action":action,
            "conflict":null,
            "skip_reason":reason,
            "pin_change":pin_change
        }));
    }
    let projects: serde_json::Map<_, _> = counts
        .iter()
        .map(|(project, count)| {
            (
                (*project).to_owned(),
                json!({"action":"import","planned":count}),
            )
        })
        .collect();
    let environment = export
        .memory
        .iter()
        .filter(|note| note.kind == "environment")
        .count();
    json!({
        "notes":plans,
        "projects":projects,
        "unserved_projects":unserved,
        "environment":{
            "included":environment > 0,
            "included_count":environment,
            "omitted":environment == 0,
            "reason":if environment == 0 { Some("not_carried_by_source_export") } else { None }
        }
    })
}

pub(super) async fn preflight_inner(
    location: &Location,
    export: &Export,
) -> Result<(Value, Observation, Vec<ProjectPlan>)> {
    validate_export(export)?;
    let observation = observe(location).await?;
    let project_plans = plan_projects(location, export, &observation).await?;
    let effective = effective_projects(&observation, &project_plans);
    let report = build_report(export, &observation, &project_plans, &effective);
    Ok((report, observation, project_plans))
}

/// Read-only, redacted import plan. It never returns preference or memory
/// contents, paths, credentials or raw errors.
pub async fn preflight(location: &Location, export: &Export) -> Result<Value> {
    preflight_inner(location, export)
        .await
        .map(|(report, _, _)| report)
}

pub(super) fn same_destination(a: &Observation, b: &Observation) -> bool {
    a.binding == b.binding
        && a.projects == b.projects
        && a.unregistered_projects == b.unregistered_projects
        && a.unavailable_projects == b.unavailable_projects
        && a.existing == b.existing
        && a.commit_sequence == b.commit_sequence
        && a.schema == b.schema
        && a.notes == b.notes
}
