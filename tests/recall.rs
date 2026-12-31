use serde_json::{Value, json};
#[path = "recall/activity.rs"]
mod activity;
#[path = "common/age.rs"]
mod age;
#[path = "recall/cards.rs"]
mod cards;
#[path = "recall/curation.rs"]
mod curation;
#[path = "recall/layered.rs"]
mod layered;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

struct Lab {
    _temp: tempfile::TempDir,
    dir: PathBuf,
    state: PathBuf,
}
impl Lab {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let dir = dunce::canonicalize(temp.path()).unwrap();
        let state = dir.join("state");
        for path in [
            "work/inner",
            "other",
            "unmapped",
            "topics",
            "prefs",
            "foreign",
        ] {
            fs::create_dir_all(dir.join(path)).unwrap();
        }
        let lab = Self {
            _temp: temp,
            dir,
            state,
        };
        for (project, folder) in [("demo", "topics"), ("other", "foreign"), ("prefs", "prefs")] {
            lab.run(&[
                "root",
                "add",
                "--harness",
                "dsh",
                "--project",
                project,
                "--path",
                folder,
            ]);
        }
        lab.config(json!([]));
        lab
    }

    fn config(&self, global: Value) {
        self.set(json!({"schema_version":1,
            "projects":[{"cwd":self.dir.join("work"),"project":"demo"},
                       {"cwd":self.dir.join("other"),"project":"other"}],"global":global}));
    }
    fn set(&self, v: Value) {
        fs::write(self.state.join("recall.json"), v.to_string()).unwrap();
    }
    fn put(&self, path: &str, body: &str) {
        fs::write(self.dir.join(path), body).unwrap();
    }
    fn cli(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_chm"));
        cmd.current_dir(&self.dir)
            .arg("--state-dir")
            .arg(&self.state)
            .args(["--json", "memory"]);
        cmd
    }
    fn run(&self, args: &[&str]) -> Value {
        let out = self.cli().args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn recall(&self, dir: &str, query: &str) -> Value {
        self.run(&[
            "recall",
            "--cwd",
            self.dir.join(dir).to_str().unwrap(),
            "--query",
            query,
        ])
    }
}
#[test]
fn trusted_workspace_gets_current_version_with_provenance_and_never_mutates_the_log() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard version one");
    lab.put("foreign/b.md", "orchard other project");
    lab.run(&["scan"]);
    let first = lab.run(&["search", "orchard", "--project", "demo"]);
    let log = lab.run(&["audit"]);
    for _ in 0..2 {
        let view = lab.recall("work/inner", "orchard");
        assert_eq!(view["status"], "ok");
        assert_eq!(view["items"].as_array().unwrap().len(), 1);
        let item = &view["items"][0];
        assert_eq!(item["body"], "orchard version one");
        assert_eq!(item["scope"], "project");
        assert_eq!(item["memory_id"], first["memories"][0]["memory_id"]);
        assert_eq!(item["version"], 1);
        assert!(item["source_id"].is_string());
    }
    assert_eq!(lab.run(&["audit"]), log);
    lab.put("topics/a.md", "orchard version two");
    lab.run(&["scan"]);
    let v2 = lab.recall("work", "Which version of orchard should we use?");
    assert_eq!(
        v2["items"][0]["memory_id"],
        first["memories"][0]["memory_id"]
    );
    assert_eq!(v2["items"][0]["version"], 2);
    assert_eq!(v2["items"][0]["body"], "orchard version two");
    assert_eq!(lab.recall("work", "absent")["status"], "no-match");
    assert_eq!(lab.recall("unmapped", "orchard")["status"], "unmapped");
}
#[test]
fn global_is_opt_in_per_revision_not_per_directory_or_name() {
    let lab = Lab::new();
    lab.put("prefs/style.md", "orchard approved style");
    lab.put("prefs/neighbor.md", "orchard not shared");
    lab.put("topics/p.md", "orchard private");
    lab.run(&["scan"]);
    assert_eq!(lab.recall("other", "orchard")["status"], "no-match");
    let id =
        lab.run(&["search", "approved", "--project", "prefs"])["memories"][0]["memory_id"].clone();
    lab.config(json!([{"project":"prefs","memory_id":id,"version":1}]));
    let other = lab.recall("other", "orchard");
    assert_eq!(other["items"].as_array().unwrap().len(), 1);
    assert_eq!(other["items"][0]["scope"], "global");
    assert_eq!(other["items"][0]["memory_id"], id);
    assert_eq!(
        lab.recall("work", "orchard")["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(lab.recall("unmapped", "orchard")["items"], json!([]));
    lab.put("prefs/style.md", "orchard unreviewed version");
    lab.run(&["scan"]);
    let stale = lab.recall("other", "orchard");
    assert_eq!(stale["status"], "stale-version");
    assert_eq!(stale["items"], json!([]));
    assert!(!stale.to_string().contains("unreviewed"));
    for word in ["approved", "unreviewed", "nonexistent"] {
        assert_eq!(lab.recall("other", word), stale);
    }
    lab.config(json!([{"project":"prefs","memory_id":id,"version":2}]));
    assert_eq!(lab.recall("other", "orchard")["items"][0]["version"], 2);
    lab.config(json!([{"project":"demo","memory_id":id,"version":2}]));
    assert_eq!(lab.recall("other", "orchard"), stale);
}
#[test]
fn stale_global_text_cannot_change_the_order_or_budget_of_approved_hits() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard");
    lab.put("topics/b.md", "turquoise");
    lab.put("prefs/style.md", "original");
    lab.run(&["scan"]);
    let id =
        lab.run(&["search", "original", "--project", "prefs"])["memories"][0]["memory_id"].clone();
    lab.config(json!([{"project":"prefs","memory_id":id,"version":1}]));
    let cwd = lab.dir.join("work");
    let ranked = |unapproved: &str| {
        lab.put("prefs/style.md", unapproved);
        lab.run(&["scan", "--project", "prefs"]);
        let query = "orchard turquoise";
        let full = lab.recall("work", query);
        assert_eq!(full["warnings"], json!(["stale-version"]));
        assert_eq!(full["items"].as_array().unwrap().len(), 2);
        let first = lab.run(&[
            "recall",
            "--cwd",
            cwd.to_str().unwrap(),
            "--query",
            query,
            "--max-items",
            "1",
        ]);
        assert_eq!(first["items"], json!([full["items"][0]]));
        assert_eq!(first["truncated"], true);
        (full, first)
    };
    assert_eq!(ranked("orchard"), ranked("turquoise"));
}

#[test]
fn recall_prefers_more_matches_for_both_phrases_and_task_terms() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard path other words");
    lab.put("topics/b.md", "orchard path orchard path");
    lab.run(&["scan"]);
    for query in ["orchard path", "orchard turquoise"] {
        let view = lab.recall("work", query);
        assert_eq!(view["items"][0]["body"], "orchard path orchard path");
        assert_eq!(view["items"][1]["body"], "orchard path other words");
    }
}

#[test]
fn nested_route_overrides_the_parent_and_item_limit_never_splits_a_result() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard private");
    lab.put("foreign/b.md", "orchard other");
    lab.put("foreign/c.md", "orchard neighbor");
    lab.run(&["scan"]);
    lab.set(json!({"schema_version":1, "projects":[
        {"cwd":lab.dir.join("work/inner"),"project":"other"},
        {"cwd":lab.dir.join("work"),"project":"demo"}]}));
    let cwd = lab.dir.join("work/inner");
    let view = lab.run(&[
        "recall",
        "--cwd",
        cwd.to_str().unwrap(),
        "--query",
        "orchard",
        "--max-items",
        "1",
    ]);
    assert_eq!(view["truncated"], true);
    assert_eq!(view["items"].as_array().unwrap().len(), 1);
    assert_ne!(view["items"][0]["body"], "orchard private");
    assert_eq!(
        lab.recall("work", "orchard")["items"][0]["body"],
        "orchard private"
    );
}
#[test]
fn failed_scan_does_not_inject_an_old_revision_and_sealed_text_is_never_searchable() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard previous");
    lab.run(&["scan"]);
    lab.put("topics/a.md", "orchard updated");
    lab.put("topics/b.md", "api_key=synthetichidden");
    let result = lab.cli().arg("scan").output().unwrap();
    assert!(!result.status.success());
    let dirty = lab.recall("work", "orchard");
    assert_eq!(dirty["status"], "capture-not-clean");
    assert_eq!(dirty["items"], json!([]));
    let mut child = lab
        .cli()
        .args(["scan", "--key-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&[17; 32]).unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
    assert_eq!(lab.recall("work", "synthetichidden")["status"], "no-match");
    assert_eq!(
        lab.recall("work", "orchard")["items"][0]["body"],
        "orchard updated"
    );
}
#[test]
fn ambiguous_or_missing_mapping_never_guesses_or_creates_storage() {
    let lab = Lab::new();
    let dir = lab.dir.join("work");
    lab.set(json!({"schema_version":1, "projects":[{"cwd":dir,"project":"demo"},{"cwd":dir,"project":"other"}]}));
    assert_eq!(lab.recall("work", "anything")["status"], "ambiguous");
    lab.set(json!({"schema_version":1,"projects":[{"cwd":".","project":"demo"}]}));
    assert_eq!(lab.recall("work", "anything")["status"], "invalid-config");
    assert!(!lab.state.join("memory.sqlite3").exists());
    let mut empty = Lab::new();
    empty.state = empty.dir.join("nonexistent");
    assert_eq!(empty.recall("work", "anything")["status"], "unavailable");
    assert!(!empty.state.exists());
}
#[test]
fn stdin_utf8_and_whole_report_budget() {
    let lab = Lab::new();
    lab.put("topics/cache.md", &"优先检查构建缓存。\r\n".repeat(30));
    lab.run(&["scan"]);
    let mut cmd = lab.cli();
    let mut child = cmd
        .current_dir(lab.dir.join("work"))
        .args(["recall", "--query-stdin", "--max-bytes", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all("构建缓存".as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success() && out.stdout.len() <= 256);
    let view: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(view["status"], "budget-exceeded");
    assert_eq!(view["truncated"], true);
    assert!(view["items"].as_array().unwrap().is_empty());
    assert_eq!(lab.recall("work", "构建缓存")["status"], "ok");
}
#[test]
fn blocked_source_never_returns_the_old_search_hit_or_path() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard internal text");
    lab.run(&["scan"]);
    fs::remove_file(lab.dir.join("topics/a.md")).unwrap();
    lab.run(&["scan"]);
    let blocked = lab.recall("work", "orchard");
    assert_eq!(blocked["status"], "restricted");
    assert_eq!(blocked["items"], json!([]));
    assert!(!blocked.to_string().contains("internal text"));
    assert!(!blocked.to_string().contains("topics"));
}

#[test]
fn sidebar_requires_clean_roots_and_keeps_nonempty_or_unavailable_projects() {
    let lab = Lab::new();
    let summary = || lab.run(&["root", "list", "--empty-projects"]);
    assert_eq!(summary()["empty_projects"], json!([]));
    assert!(!lab.state.join("memory.sqlite3").exists());
    lab.put("topics/note.md", "ordinary content");
    lab.put("foreign/blank.md", " \n\t　");
    lab.run(&["scan", "--project", "demo"]);
    lab.run(&["scan", "--project", "other"]);
    assert_eq!(summary()["empty_projects"], json!(["other"]));
    lab.run(&["scan", "--project", "demo"]);
    assert_eq!(summary()["empty_projects"], json!(["other"]));
    assert_eq!(summary()["roots"], lab.run(&["root", "list"])["roots"]);
    lab.put("foreign/blank.md", "now readable");
    lab.run(&["scan", "--project", "other"]);
    assert_eq!(summary()["empty_projects"], json!([]));
    lab.run(&["scan", "--project", "prefs"]);
    assert_eq!(summary()["empty_projects"], json!(["prefs"]));
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(lab.state.join("ingress.lock"))
        .unwrap();
    lock.lock().unwrap();
    assert_eq!(summary()["empty_projects"], json!([]));
}
