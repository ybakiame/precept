//! Read-only domain layer. Adapters supply records and current worktree evidence.
//! No SQLite opening, process execution, MCP transport, or mutation API lives here.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf};

pub mod agents;
pub mod briefing;
pub mod build_identity;
pub mod builtins;
pub mod contracts;
pub mod documents;
pub mod fingerprint;
pub mod git_exclude;
pub mod git_head;
pub mod import;
pub mod marked;
pub mod note_match;
pub mod pointer;
pub mod repo_fs;
pub mod typed_context;

pub type Result<T> = std::result::Result<T, Error>;

/// Sanitized errors: never include records, supplied selectors or host paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    UnknownProject,
    InvalidArguments,
    UnknownTool,
    ProjectOverride,
    InvalidRecord,
    AdapterUnavailable,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub root: PathBuf,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Suggested,
    Confirmed,
    Rejected,
    Deprecated,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Global,
    Project,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Preference {
    pub id: u64,
    pub scope: Scope,
    pub project: Option<String>,
    pub key: String,
    pub value: String,
    pub status: Status,
    /// Canonical tags (see [`operator::canonical_tags`]); agents may use them
    /// to find relevant preferences, never to drop confirmed ones.
    pub tags: Vec<String>,
    /// Where it applies, priority, declared enforcement.
    #[serde(default)]
    pub rule: operator::RuleOptions,
    /// Off rules are never delivered.
    #[serde(default = "on")]
    pub enabled: bool,
}
fn on() -> bool {
    true
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Worktree {
    pub head: Option<String>,
    pub branch: Option<String>,
    pub dirty: Option<bool>,
    pub change_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_fingerprint: Option<String>,
}

pub trait ProjectRegistry {
    fn project(&self, name: &str) -> Result<Project>;
}
pub trait PreferenceRepository {
    fn preferences(&self, project: &str) -> Result<Vec<Preference>>;
}
/// Implementations must report unavailable evidence as None, never invent a clean state.
/// Fingerprints must use Python's acp-worktree-v1 algorithm or remain None.
pub trait WorktreeInspector {
    fn inspect(&self, project: &Project, fingerprint: bool) -> Result<Worktree>;
    /// File names (without `.md`) directly under `dir` that Git tracks with
    /// no uncommitted change; `None` when Git cannot tell.
    fn reviewed(
        &self,
        _project: &Project,
        _dir: &str,
    ) -> Option<std::collections::BTreeSet<String>> {
        None
    }
}
/// Supplies live allowlisted metadata without coupling resolution to filesystem access.
pub trait DocumentRepository {
    fn metadata(&self, project: &Project, include_content: bool) -> Result<Vec<Value>>;
}
pub trait PermissionEvaluator {
    fn evaluate(&self, name: &str, arguments: &Value) -> Result<ReadRequest>;
}
#[derive(Debug, PartialEq, Eq)]
pub enum ReadRequest {
    Context { include_documents: bool },
}
/// Validates tool-shaped requests only; this is not an MCP/JSON-RPC implementation.
pub struct ReadOnlyPermissions;
impl PermissionEvaluator for ReadOnlyPermissions {
    fn evaluate(&self, name: &str, arguments: &Value) -> Result<ReadRequest> {
        let args = arguments.as_object().ok_or(Error::InvalidArguments)?;
        if args.contains_key("project") || args.contains_key("project_id") {
            return Err(Error::ProjectOverride);
        }
        match name {
            "get_effective_context" => {
                if args
                    .keys()
                    .any(|k| k != "include_documents" && k != "selector")
                {
                    return Err(Error::InvalidArguments);
                }
                if let Some(selector) = args.get("selector") {
                    serde_json::from_value::<contracts::SelectorQuery>(selector.clone())
                        .map_err(|_| Error::InvalidArguments)?
                        .validate()?;
                }
                let include_documents = match args.get("include_documents") {
                    None => false,
                    Some(Value::Bool(b)) => *b,
                    _ => return Err(Error::InvalidArguments),
                };
                Ok(ReadRequest::Context { include_documents })
            }
            _ => Err(Error::UnknownTool),
        }
    }
}

pub const AUTHORITY: &str = "Current repository files and contracts outrank preferences and work-session notes; verify conflicts.";
pub const WARNINGS: [&str; 3] = [
    "Only confirmed preferences are included.",
    "Documents are live references, not a complete project audit.",
    "This context does not authorize filesystem edits or external actions.",
];

fn preference_json(p: Preference) -> Value {
    let mut value = json!({
        "id":p.id,"key":p.key,"value":p.value,"scope":p.scope,"status":p.status,"tags":p.tags
    });
    if !p.rule.applies_to.is_empty() {
        value["applies_to"] = json!(p.rule.applies_to);
    }
    if p.rule.priority != 0 {
        value["priority"] = json!(p.rule.priority);
    }
    if p.rule.enforcement != operator::Enforcement::Advisory {
        value["enforcement"] = json!(p.rule.enforcement);
    }
    value
}

fn compact_preference(p: Preference) -> Value {
    json!({
        "id": p.id,
        "key": p.key,
        "scope": p.scope,
        "enforcement": p.rule.enforcement,
        "tags": p.tags,
        "applies_to": p.rule.applies_to,
        "body_omitted": true,
    })
}

fn compact_rule(rule: &Value) -> Value {
    json!({
        "id": rule.get("id").cloned().unwrap_or(Value::Null),
        "key": rule.get("key").cloned().unwrap_or(Value::Null),
        "scope": rule.get("scope").cloned().unwrap_or(json!("project")),
        "enforcement": rule.get("enforcement").cloned().unwrap_or(json!("advisory")),
        "tags": rule.get("tags").cloned().unwrap_or(json!([])),
        "applies_to": rule.get("applies_to").cloned().unwrap_or(json!({})),
        "body_omitted": true,
    })
}

fn merge_rule_index(scoped: Vec<Value>, full: Vec<Value>) -> Vec<Value> {
    let mut scoped: std::collections::BTreeMap<String, Value> = scoped
        .into_iter()
        .filter_map(|rule| {
            let id = rule.get("id")?.as_str()?.to_owned();
            Some((id, rule))
        })
        .collect();
    let mut merged = Vec::with_capacity(full.len());
    for rule in full {
        let id = rule.get("id").and_then(Value::as_str).unwrap_or_default();
        merged.push(scoped.remove(id).unwrap_or_else(|| compact_rule(&rule)));
    }
    merged.extend(scoped.into_values());
    merged
}

fn merge_preference_index(scoped: Vec<Preference>, full: Vec<Preference>) -> Vec<Value> {
    let mut scoped: std::collections::BTreeMap<u64, Value> = scoped
        .into_iter()
        .map(|preference| (preference.id, preference_json(preference)))
        .collect();
    let mut merged = Vec::with_capacity(full.len());
    for preference in full {
        let id = preference.id;
        merged.push(
            scoped
                .remove(&id)
                .unwrap_or_else(|| compact_preference(preference)),
        );
    }
    merged.extend(scoped.into_values());
    merged
}

/// Immutable project binding. Every lookup revalidates the registry and record scope.
/// Trustworthy adapters are required; this is not a hostile same-user sandbox.
pub struct ContextResolver<'a> {
    project: String,
    registry: &'a dyn ProjectRegistry,
    preferences: &'a dyn PreferenceRepository,
    worktree: &'a dyn WorktreeInspector,
    documents: &'a dyn DocumentRepository,
    root_identity: Option<repo_fs::RootIdentity>,
    checkout_root: Option<PathBuf>,
    builtins: std::collections::BTreeSet<String>,
}
impl<'a> ContextResolver<'a> {
    pub fn new(
        project: &str,
        registry: &'a dyn ProjectRegistry,
        preferences: &'a dyn PreferenceRepository,
        worktree: &'a dyn WorktreeInspector,
        documents: &'a dyn DocumentRepository,
    ) -> Result<Self> {
        let resolver = Self {
            project: project.to_owned(),
            registry,
            preferences,
            worktree,
            documents,
            root_identity: None,
            checkout_root: None,
            builtins: std::collections::BTreeSet::new(),
        };
        resolver.bound_project()?;
        Ok(resolver)
    }
    pub fn with_root_identity(mut self, identity: repo_fs::RootIdentity) -> Self {
        self.root_identity = Some(identity);
        self
    }
    /// Serve repository rules, contracts, documents and Git inspection from a
    /// daemon-verified linked worktree root instead of the main checkout root,
    /// while keeping all project-scoped preferences on `project`.
    pub fn with_checkout_root(mut self, root: PathBuf, identity: repo_fs::RootIdentity) -> Self {
        self.checkout_root = Some(root);
        self.root_identity = Some(identity);
        self
    }
    pub fn with_builtins(mut self, builtins: std::collections::BTreeSet<String>) -> Self {
        self.builtins = builtins;
        self
    }
    fn rule_inventory(&self, project: &Project) -> contracts::Snapshot {
        match &self.root_identity {
            Some(identity) => contracts::Snapshot::read_expected(&project.root, identity),
            None => contracts::Snapshot::read(&project.root),
        }
    }
    fn snapshot(&self, project: &Project) -> contracts::Snapshot {
        self.rule_inventory(project)
            .with_reviewed(self.worktree.reviewed(project, contracts::DIR))
    }

    /// Resolve check evidence without constructing a context response.
    /// A checkout with no checks needs no Git review or status projection.
    pub fn repository_check_rules(&self, root: &std::path::Path) -> Result<Vec<Value>> {
        let project = self.bound_project()?;
        let snapshot = self.rule_inventory(&project);
        let (snapshot, rules) = if snapshot.has_checks()? {
            let reviewed = self
                .worktree
                .reviewed(&project, contracts::DIR)
                .ok_or(Error::AdapterUnavailable)?;
            let snapshot = snapshot.with_reviewed(Some(reviewed));
            let projection = contracts::project(
                &self.project,
                self.preferences.preferences(&self.project)?,
                &snapshot,
                &contracts::SelectorQuery::default(),
                &self.builtins,
            )?;
            (snapshot, projection.repository_rules)
        } else {
            (snapshot, Vec::new())
        };
        if !snapshot.unchanged(root) {
            return Err(Error::InvalidRecord);
        }
        Ok(rules)
    }
    fn bound_project(&self) -> Result<Project> {
        let mut p = self.registry.project(&self.project)?;
        if p.name != self.project {
            return Err(Error::UnknownProject);
        }
        if let Some(root) = &self.checkout_root {
            p.root = root.clone();
        }
        Ok(p)
    }
    pub fn resolve_preferences(&self) -> Result<Vec<Preference>> {
        self.bound_project()?;
        Ok(legacy_preferences(confirmed_preferences(
            &self.project,
            self.preferences.preferences(&self.project)?,
        )))
    }
    pub fn context(&self, include_documents: bool) -> Result<Value> {
        self.prepare_context(include_documents, &contracts::SelectorQuery::default())?
            .finish(&self.bound_project()?.root)
    }
    /// Assemble one live read. The daemon rechecks admission before finish(); the
    /// source is checked again there. No raw typed explanation is ever projected.
    pub fn prepare_context(
        &self,
        include_documents: bool,
        selector: &contracts::SelectorQuery,
    ) -> Result<PreparedContext> {
        self.prepare_context_compact(include_documents, selector, false)
    }

    pub fn prepare_context_compact(
        &self,
        include_documents: bool,
        selector: &contracts::SelectorQuery,
        compact: bool,
    ) -> Result<PreparedContext> {
        selector.validate()?;
        let project = self.bound_project()?;
        let snapshot = self.snapshot(&project);
        let preferences = self.preferences.preferences(&self.project)?;
        let projection = contracts::project(
            &self.project,
            preferences.clone(),
            &snapshot,
            selector,
            &self.builtins,
        )?;
        let compact = compact || selector.has_cost_selector();
        let full = compact
            .then(|| {
                contracts::project(
                    &self.project,
                    preferences,
                    &snapshot,
                    &contracts::SelectorQuery::default(),
                    &self.builtins,
                )
            })
            .transpose()?;
        let preferences = match &full {
            Some(full) => {
                merge_preference_index(projection.preferences.clone(), full.preferences.clone())
            }
            None => projection
                .preferences
                .iter()
                .cloned()
                .map(preference_json)
                .collect(),
        };
        let repository_rules = match &full {
            Some(full) => merge_rule_index(
                projection.repository_rules.clone(),
                full.repository_rules.clone(),
            ),
            None => projection.repository_rules.clone(),
        };
        let builtin_rules = match &full {
            Some(full) => {
                merge_rule_index(projection.builtin_rules.clone(), full.builtin_rules.clone())
            }
            None => projection.builtin_rules.clone(),
        };
        let mut repository = serde_json::to_value(self.worktree.inspect(&project, false)?)
            .map_err(|_| Error::InvalidRecord)?;
        repository
            .as_object_mut()
            .ok_or(Error::InvalidRecord)?
            .remove("worktree_fingerprint");
        Ok(PreparedContext {
            snapshot,
            response: json!({"project":self.project,"authority":AUTHORITY,"preferences":preferences,
            "documents":self.documents.metadata(&project, include_documents)?,
            "repository":repository,"warnings":WARNINGS,
            "contract_resolution":projection.contract_resolution,"repository_rules":repository_rules,
            "builtin_rules":builtin_rules,
            "pending_rules":projection.pending_rules}),
        })
    }
    /// Why each rule of `key` reaches a request with `selector`, or not.
    pub fn explain(&self, key: &str, selector: &contracts::SelectorQuery) -> Result<Value> {
        selector.validate()?;
        if key.is_empty() || key.chars().count() > 120 {
            return Err(Error::InvalidArguments);
        }
        let project = self.bound_project()?;
        let snapshot = self.snapshot(&project);
        contracts::explain(
            &self.project,
            self.preferences.preferences(&self.project)?,
            &snapshot,
            selector,
            &self.builtins,
            key,
        )
    }
    /// How every key this project's agents could receive resolves, without
    /// a request's selector (see [`contracts::resolve`]).
    pub fn resolve(&self) -> Result<Value> {
        let project = self.bound_project()?;
        let snapshot = self.snapshot(&project);
        contracts::resolve(
            &self.project,
            self.preferences.preferences(&self.project)?,
            &snapshot,
            &contracts::SelectorQuery::default(),
            &self.builtins,
        )
    }
    pub fn read(&self, name: &str, arguments: &Value) -> Result<Value> {
        match ReadOnlyPermissions.evaluate(name, arguments)? {
            ReadRequest::Context { include_documents } => {
                let selector = arguments
                    .get("selector")
                    .map(|v| serde_json::from_value::<contracts::SelectorQuery>(v.clone()))
                    .transpose()
                    .map_err(|_| Error::InvalidArguments)?
                    .unwrap_or_default();
                self.prepare_context(include_documents, &selector)?
                    .finish(&self.bound_project()?.root)
            }
        }
    }
}

pub struct PreparedContext {
    snapshot: contracts::Snapshot,
    response: Value,
}
impl PreparedContext {
    pub fn finish(mut self, root: &std::path::Path) -> Result<Value> {
        if !self.snapshot.unchanged(root) {
            self.response["preferences"] = json!([]);
            self.response["repository_rules"] = json!([]);
            self.response["builtin_rules"] = json!([]);
            self.response["pending_rules"] = json!([]);
            self.response["contract_resolution"] = json!({"status":"source_changed"});
        }
        Ok(self.response)
    }
}
/// Confirmed, enabled rules of this project's scopes (personal and project).
fn confirmed_preferences(project: &str, preferences: Vec<Preference>) -> Vec<Preference> {
    preferences
        .into_iter()
        .filter(|p| {
            p.status == Status::Confirmed
                && p.enabled
                && match p.scope {
                    Scope::Global => p.project.is_none(),
                    Scope::Project => p.project.as_deref() == Some(project),
                }
        })
        .collect()
}
/// Whether a rule may apply to `query`: only a definite mismatch excludes it.
/// A dimension the request does not name keeps the rule (it is projected with
/// its `applies_to`, so the agent can judge).
fn applicable(p: &Preference, query: &contracts::SelectorQuery) -> bool {
    applies(&p.rule.applies_to, query)
}
/// Whether rules limited to `a` may apply to `query` (see [`applicable`]).
fn applies(a: &operator::AppliesTo, query: &contracts::SelectorQuery) -> bool {
    let one = |wanted: &[String], actual: &Option<String>| match actual {
        Some(v) if !wanted.is_empty() => wanted.contains(&v.to_lowercase()),
        _ => true,
    };
    let path = match &query.path {
        Some(q) if !a.paths.is_empty() => a.paths.iter().any(|e| match e.strip_suffix('/') {
            Some(dir) => q == dir || q.starts_with(e.as_str()),
            None => q == e || q.starts_with(&format!("{e}/")),
        }),
        _ => true,
    };
    let tags = match &query.task_tags {
        Some(t) if !a.task_tags.is_empty() && !t.is_empty() => t
            .iter()
            .any(|tag| a.task_tags.contains(&tag.to_lowercase())),
        _ => true,
    };
    one(&a.agents, &query.agent_id) && one(&a.languages, &query.language) && path && tags
}
/// Where a rule applies, in words ("languages rust; paths apps/").
pub(crate) fn where_(a: &operator::AppliesTo) -> String {
    let parts: Vec<String> = [
        ("agents", &a.agents),
        ("languages", &a.languages),
        ("paths", &a.paths),
        ("tasks tagged", &a.task_tags),
    ]
    .iter()
    .filter(|(_, v)| !v.is_empty())
    .map(|(w, v)| format!("{w} {}", v.join(", ")))
    .collect();
    if parts.is_empty() {
        "everywhere".into()
    } else {
        parts.join("; ")
    }
}
/// One effective rule per key among personal and project preferences:
/// project before personal, then higher priority, then the newest.
fn legacy_preferences(mut candidates: Vec<Preference>) -> Vec<Preference> {
    candidates.sort_by(|a, b| {
        a.key
            .cmp(&b.key)
            .then_with(|| (a.scope == Scope::Global).cmp(&(b.scope == Scope::Global)))
            .then_with(|| b.rule.priority.cmp(&a.rule.priority))
            .then_with(|| b.id.cmp(&a.id))
    });
    let mut effective = BTreeMap::new();
    for p in candidates {
        effective.entry(p.key.clone()).or_insert(p);
    }
    effective.into_values().collect()
}

/// Typed operator serialization only; authority remains in the daemon.
pub mod operator;
