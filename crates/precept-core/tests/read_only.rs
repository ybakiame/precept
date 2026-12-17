use precept_core::*;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::PathBuf};

struct Memory {
    roots: BTreeMap<String, PathBuf>,
    prefs: Vec<Preference>,
    snapshot: Worktree,
}
impl ProjectRegistry for Memory {
    fn project(&self, name: &str) -> Result<Project> {
        Ok(Project {
            name: name.into(),
            root: self.roots.get(name).ok_or(Error::UnknownProject)?.clone(),
        })
    }
}
impl PreferenceRepository for Memory {
    fn preferences(&self, _: &str) -> Result<Vec<Preference>> {
        Ok(self.prefs.clone())
    }
}
impl WorktreeInspector for Memory {
    fn inspect(&self, _: &Project, _: bool) -> Result<Worktree> {
        Ok(self.snapshot.clone())
    }
}
impl Memory {
    fn resolver(&self, project: &str) -> Result<ContextResolver<'_>> {
        ContextResolver::new(project, self, self, self, &documents::FileDocuments)
    }
}
fn fixture() -> (precept_test_support::TempDir, Memory, Value) {
    let data: Value = serde_json::from_str(include_str!("preference-resolution.v1.json")).unwrap();
    let temp = precept_test_support::tempdir().unwrap();
    let mut roots = BTreeMap::new();
    for (name, marker) in data["projects"].as_object().unwrap() {
        let root = temp.path().join(name);
        fs::create_dir(&root).unwrap();
        fs::write(root.join("AGENTS.md"), marker.as_str().unwrap()).unwrap();
        roots.insert(name.clone(), root);
    }
    let prefs = data["preferences"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, p)| {
            serde_json::from_value(
                json!({"id":i+1,"scope":if p["scope"]=="global" {"global"} else {"project"},
            "project":if p["scope"]=="global" {Value::Null} else {p["scope"].clone()},
            "key":p["key"],"value":p["value"],"status":p["status"],"tags":["fixture"]}),
            )
            .unwrap()
        })
        .collect();
    (
        temp,
        Memory {
            roots,
            prefs,
            snapshot: Worktree::default(),
        },
        data,
    )
}
#[test]
fn shared_v1_preferences_documents_and_forbidden_markers() {
    let (_temp, mem, data) = fixture();
    assert_eq!(data["contract"], "precept.p1.preference-context.v1");
    for name in ["alpha", "beta"] {
        let resolver = mem.resolver(name).unwrap();
        let context = resolver.context(true).unwrap();
        let effective: BTreeMap<_, _> = context["preferences"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                (
                    p["key"].as_str().unwrap(),
                    json!({"value":p["value"],"scope":p["scope"]}),
                )
            })
            .collect();
        assert_eq!(
            serde_json::to_value(effective).unwrap(),
            data["expected_effective"][name]
        );
        assert_eq!(context["documents"][0]["content"], data["projects"][name]);
        if name == "alpha" {
            for marker in data["forbidden_alpha_strings"].as_array().unwrap() {
                assert!(!context.to_string().contains(marker.as_str().unwrap()));
            }
        }
    }
}

#[test]
fn effective_context_carries_tags_for_project_and_global_fallbacks() {
    let (_temp, mut mem, _) = fixture();
    mem.prefs = [
        (1, Scope::Global, None, "global", "shared-global"),
        (2, Scope::Global, None, "override", "global-fallback"),
        (
            3,
            Scope::Project,
            Some("alpha"),
            "override",
            "project-value",
        ),
    ]
    .into_iter()
    .map(|(id, scope, project, key, value)| Preference {
        rule: Default::default(),
        enabled: true,
        id,
        scope,
        project: project.map(str::to_owned),
        key: key.into(),
        value: value.into(),
        status: Status::Confirmed,
        tags: vec![format!("tag-{id}")],
    })
    .collect();
    for project in ["alpha", "beta"] {
        for include_documents in [false, true] {
            let context = mem
                .resolver(project)
                .unwrap()
                .context(include_documents)
                .unwrap();
            let rows = context["preferences"].as_array().unwrap();
            let effective: BTreeMap<_, _> = rows
                .iter()
                .map(|row| (row["key"].as_str().unwrap(), row["value"].as_str().unwrap()))
                .collect();
            assert_eq!(effective["global"], "shared-global");
            assert_eq!(
                effective["override"],
                if project == "alpha" {
                    "project-value"
                } else {
                    "global-fallback"
                }
            );
            // Tags travel with each effective row and never change which wins.
            let tags: BTreeMap<_, _> = rows
                .iter()
                .map(|row| (row["key"].as_str().unwrap(), row["tags"].clone()))
                .collect();
            assert_eq!(tags["global"], json!(["tag-1"]));
            assert_eq!(
                tags["override"],
                if project == "alpha" {
                    json!(["tag-3"])
                } else {
                    json!(["tag-2"])
                }
            );
            assert!(rows.iter().all(|row| row.get("source").is_none()));
        }
    }
}
#[test]
fn shared_v1_denials_and_malformed_arguments() {
    let (_temp, mem, data) = fixture();
    let resolver = mem.resolver("alpha").unwrap();
    for call in data["must_reject_tool_calls"].as_array().unwrap() {
        assert!(
            resolver
                .read(call["name"].as_str().unwrap(), &call["arguments"])
                .is_err()
        );
    }
    for args in [
        Value::Null,
        json!([]),
        json!({"project_id":"beta"}),
        json!({"include_documents":1}),
    ] {
        assert!(resolver.read("get_effective_context", &args).is_err());
    }
    assert!(
        resolver
            .read("get_handoff", &json!({"task_id":"t"}))
            .is_err()
    );
    assert!(resolver.context(false).is_ok());
    assert!(matches!(mem.resolver("absent"), Err(Error::UnknownProject)));
}
#[test]
fn newest_confirmed_within_scope_wins_and_invalid_scope_never_leaks() {
    let (_temp, mut mem, _) = fixture();
    let mut newer = mem.prefs[0].clone();
    newer.id = 100;
    newer.value = "new-global".into();
    mem.prefs.push(newer.clone());
    newer.id = 101;
    newer.project = Some("beta".into()); // Malformed global record from an adapter.
    newer.value = "INVALID_SCOPE".into();
    mem.prefs.push(newer);
    let result = mem.resolver("alpha").unwrap().context(false).unwrap();
    assert!(result.to_string().contains("new-global"));
    assert!(!result.to_string().contains("INVALID_SCOPE"));
}
#[test]
fn documents_are_live_allowlisted_bounded_and_opt_in() {
    let (_temp, mem, _) = fixture();
    let root = &mem.roots["alpha"];
    fs::write(root.join("unlisted.txt"), "DO_NOT_READ").unwrap();
    fs::write(root.join("README.md"), vec![b'a'; 16384]).unwrap();
    let resolver = mem.resolver("alpha").unwrap();
    let result = resolver.context(false).unwrap();
    assert!(result["documents"][0].get("content").is_none());
    assert_eq!(result["documents"][1]["status"], "available");
    assert!(!result.to_string().contains("DO_NOT_READ"));
    fs::write(root.join("README.md"), vec![b'a'; 16385]).unwrap();
    fs::write(root.join("AGENTS.md"), [0xff, b'x']).unwrap();
    let result = resolver.context(true).unwrap();
    assert_eq!(result["documents"][1]["status"], "too_large");
    assert_eq!(result["documents"][0]["content"], "\u{fffd}x");
}
#[cfg(unix)]
#[test]
fn documents_deny_escaping_file_and_parent_symlinks() {
    let (_temp, mem, _) = fixture();
    let root = &mem.roots["alpha"];
    let outside = &mem.roots["beta"];
    fs::create_dir(outside.join("docs")).unwrap();
    fs::write(outside.join("docs/index.md"), "PRIVATE").unwrap();
    std::os::unix::fs::symlink(outside.join("AGENTS.md"), root.join("README.md")).unwrap();
    std::os::unix::fs::symlink(outside.join("docs"), root.join("docs")).unwrap();
    let result = mem.resolver("alpha").unwrap().context(true).unwrap();
    for doc in result["documents"].as_array().unwrap().iter().skip(1) {
        assert_eq!(doc["status"], "unavailable_or_outside_root");
    }
    assert!(!result.to_string().contains("BETA_PROJECT_CONTRACT"));
    assert!(!result.to_string().contains("PRIVATE"));
}

#[test]
fn injected_metadata_and_explicit_denial_errors() {
    struct Docs;
    impl DocumentRepository for Docs {
        fn metadata(&self, project: &Project, include: bool) -> Result<Vec<Value>> {
            assert_eq!(project.name, "alpha");
            Ok(vec![
                json!({"path":"AGENTS.md", "status":"injected", "included":include}),
            ])
        }
    }
    let (_temp, mem, _) = fixture();
    let resolver = ContextResolver::new("alpha", &mem, &mem, &mem, &Docs).unwrap();
    assert_eq!(
        resolver.context(false).unwrap()["documents"][0]["status"],
        "injected"
    );
    assert_eq!(
        resolver.read("get_effective_context", &json!({"project":"beta"})),
        Err(Error::ProjectOverride)
    );
    assert_eq!(
        resolver.read("preference_confirm", &json!({"id":1})),
        Err(Error::UnknownTool)
    );
}

#[test]
fn context_reads_never_request_a_fingerprint() {
    use std::cell::RefCell;
    struct Spy(RefCell<Vec<bool>>);
    impl WorktreeInspector for Spy {
        fn inspect(&self, _: &Project, fingerprint: bool) -> Result<Worktree> {
            self.0.borrow_mut().push(fingerprint);
            Ok(Worktree::default())
        }
    }
    let (_temp, memory, _) = fixture();
    let spy = Spy(RefCell::new(Vec::new()));
    let resolver =
        ContextResolver::new("alpha", &memory, &memory, &spy, &documents::FileDocuments).unwrap();
    resolver.context(false).unwrap();
    resolver.context(true).unwrap();
    assert_eq!(*spy.0.borrow(), [false, false]);
}

#[test]
fn close_only_reviews_git_for_checks_and_rejects_changed_sources() {
    struct Spy(std::cell::Cell<usize>);
    impl WorktreeInspector for Spy {
        fn inspect(&self, _: &Project, _: bool) -> Result<Worktree> {
            panic!("check attachment must not request a context fingerprint")
        }
        fn reviewed(&self, p: &Project, dir: &str) -> Option<std::collections::BTreeSet<String>> {
            self.0.set(self.0.get() + 1);
            fs::remove_file(p.root.join(dir).join("style.md")).unwrap();
            Some(Default::default())
        }
    }
    let (_temp, mem, _) = fixture();
    let spy = Spy(std::cell::Cell::new(0));
    let resolver =
        ContextResolver::new("alpha", &mem, &mem, &spy, &documents::FileDocuments).unwrap();
    let root = &mem.roots["alpha"];
    assert!(resolver.repository_check_rules(root).unwrap().is_empty());
    assert!(resolver.repository_check_rules(&mem.roots["beta"]).is_err());
    let dir = root.join(contracts::DIR);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("style.md");
    fs::write(&path, "+++\nkey = \"style\"\n+++\nRule text.\n").unwrap();
    assert!(resolver.repository_check_rules(root).unwrap().is_empty());
    fs::write(&path, "invalid").unwrap();
    assert!(resolver.repository_check_rules(root).is_err());
    assert_eq!(spy.0.get(), 0);
    fs::write(path,"+++\nkey = \"style\"\nenforcement = \"verify\"\n[[check]]\nfile = \"AGENTS.md\"\n+++\nRule text.\n").unwrap();
    assert!(resolver.repository_check_rules(root).is_err());
    assert_eq!(spy.0.get(), 1);
}
