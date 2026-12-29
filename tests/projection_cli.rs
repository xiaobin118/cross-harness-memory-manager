use serde_json::Value;
use std::{
    fs,
    process::{Command, Output, Stdio},
};

struct Fixture(tempfile::TempDir);

impl Fixture {
    fn new() -> (Self, String, String) {
        let fixture =
            Self(tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap());
        let dir = fixture.0.path();
        for name in ["dsh", "claude"] {
            fs::create_dir(dir.join(name)).unwrap();
        }
        fs::write(dir.join("dsh/topic.md"), b"orchard\r\n").unwrap();
        let add = |name| {
            fixture.run(&[
                "root",
                "add",
                "--harness",
                name,
                "--project",
                "demo",
                "--path",
                name,
            ])
        };
        add("dsh");
        let root = add("claude");
        let scan = fixture.run(&["scan"]);
        let memory = scan["items"][0]["memory_id"].as_str().unwrap();
        let bind = fixture.run(&[
            "projection",
            "bind",
            memory,
            "--root",
            root["root"]["id"].as_str().unwrap(),
            "--path",
            "shared.md",
        ]);
        let binding = bind["binding"]["binding_id"].as_str().unwrap();
        (fixture, memory.to_owned(), binding.to_owned())
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_chm"));
        cmd.current_dir(self.0.path())
            .args(["--json", "--state-dir", "state", "memory"])
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    fn result(out: Output) -> Value {
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["schema_version"], 1);
        let rendered = result.to_string();
        for marker in [
            "orchard",
            "granite",
            "blob_ref",
            "plaintext_hash",
            "ciphertext_hash",
        ] {
            assert!(!rendered.contains(marker));
        }
        result
    }

    fn run(&self, args: &[&str]) -> Value {
        Self::result(self.command(args).output().unwrap())
    }

    fn plan(&self, binding: &str) -> String {
        let plan = self.run(&["projection", "plan", binding]);
        plan["plan"]["plan_id"].as_str().unwrap().to_owned()
    }
}

#[test]
fn a_second_registration_invalidates_exclusive_ownership() {
    let (f, _, binding) = Fixture::new();
    let plan = f.plan(&binding);
    f.run(&[
        "root",
        "add",
        "--harness",
        "dsh",
        "--project",
        "other",
        "--path",
        "claude",
    ]);
    let out = f.command(&["apply", &plan]).output().unwrap();
    assert!(!out.status.success());
    assert!(!f.0.path().join("claude/shared.md").exists());
}

#[test]
fn two_processes_apply_one_plan_and_return_the_same_confirmation() {
    let (f, memory, binding) = Fixture::new();
    let target = f.0.path().join("claude/shared.md");
    let plan = f.plan(&binding);
    assert!(!target.exists());
    let args = ["apply", &plan];
    let left = f.command(&args).spawn().unwrap();
    let right = f.command(&args).spawn().unwrap();
    let first = Fixture::result(left.wait_with_output().unwrap());
    let second = Fixture::result(right.wait_with_output().unwrap());
    assert_eq!(first, second);
    assert_eq!(first["receipt"]["changed"], true);
    assert_eq!(first["receipt"]["version"], 1);
    assert_eq!(fs::read(&target).unwrap(), b"orchard\r\n");
    f.run(&["scan"]);
    f.run(&["scan"]);
    assert_eq!(f.run(&args), first);
    assert_eq!(f.run(&["list"])["memories"].as_array().unwrap().len(), 1);
    assert_eq!(f.run(&["show", &memory])["memory"]["version"], 1);
    let db = rusqlite::Connection::open(f.0.path().join("state/memory.sqlite3")).unwrap();
    let count: u64 = db
        .query_row(
            "SELECT count(*) FROM operations WHERE plan_id=?1 AND status='confirmed'",
            [&plan],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn bind_refuses_unmanaged_paths_and_other_projects() {
    let (f, memory, _) = Fixture::new();
    let dir = f.0.path();
    let roots = f.run(&["root", "list"]);
    let target = roots["roots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["harness"] == "claude")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    fs::create_dir(dir.join("other")).unwrap();
    let other = f.run(&[
        "root",
        "add",
        "--harness",
        "claude",
        "--project",
        "another",
        "--path",
        "other",
    ]);
    let foreign = other["root"]["id"].as_str().unwrap();
    for (root, path) in [
        (target, "../shared.md"),
        (target, "MEMORY.md"),
        (foreign, "shared.md"),
    ] {
        let out = f
            .command(&[
                "projection",
                "bind",
                &memory,
                "--root",
                root,
                "--path",
                path,
            ])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let error: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(error["schema_version"], 1);
        assert_ne!(error["error"], "invalid-arguments");
        assert!(!error.to_string().contains("orchard"));
    }
    assert!(!dir.join("shared.md").exists());
    for child in ["claude", "other"] {
        assert!(fs::read_dir(dir.join(child)).unwrap().next().is_none());
    }
}

#[test]
fn apply_requires_a_current_registration_for_the_planned_root() {
    let (f, _, binding) = Fixture::new();
    let dir = f.0.path();
    let plan = f.plan(&binding);
    // A stale plan must not fall back to a saved path after deregistration.
    let registry = dir.join("state/roots.json");
    let mut saved: Value = serde_json::from_slice(&fs::read(&registry).unwrap()).unwrap();
    saved["roots"]
        .as_array_mut()
        .unwrap()
        .retain(|r| r["harness"] != "claude");
    fs::write(registry, serde_json::to_vec(&saved).unwrap()).unwrap();
    let result = f.command(&["apply", &plan]).output().unwrap();
    assert!(!result.status.success());
    let error: Value = serde_json::from_slice(&result.stderr).unwrap();
    assert_eq!(error["schema_version"], 1);
    assert_eq!(error["error"], "root-unavailable");
    assert!(!dir.join("claude/shared.md").exists());
}

#[test]
fn undo_previews_then_restores_the_exact_previous_bytes() {
    let (f, memory, binding) = Fixture::new();
    let dir = f.0.path();
    let target = dir.join("claude/shared.md");
    f.run(&["apply", &f.plan(&binding)]);
    f.run(&["scan"]);
    fs::write(dir.join("dsh/topic.md"), b"granite\n").unwrap();
    f.run(&["scan"]);
    let write = f.run(&["apply", &f.plan(&binding)]);
    let op = write["receipt"]["operation_id"].as_str().unwrap();
    let reverse = f.run(&["undo", op]);
    assert_eq!(fs::read(&target).unwrap(), b"granite\n");
    let plan = reverse["plan"]["plan_id"].as_str().unwrap();
    let receipt = f.run(&["apply", plan]);
    assert_eq!(fs::read(&target).unwrap(), b"orchard\r\n");
    assert_eq!(f.run(&["apply", plan]), receipt);
    assert_eq!(f.run(&["show", &memory])["memory"]["version"], 2);
}
