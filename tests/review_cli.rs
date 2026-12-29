use serde_json::Value;
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

struct Fixture(tempfile::TempDir);

impl Fixture {
    fn new() -> (Self, Value) {
        let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let dir = temp.path().join("root");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a.md"), "orchard").unwrap();
        fs::write(dir.join("b.md"), "granite").unwrap();
        let fixture = Self(temp);
        fixture.run(&[
            "root",
            "add",
            "--harness",
            "dsh",
            "--project",
            "demo",
            "--path",
            "root",
        ]);
        let items = fixture.run(&["scan"])["items"].clone();
        (fixture, items)
    }

    fn invoke(&self, args: &[&str], stdin: &str, success: bool) -> Value {
        let mut child = Command::new(env!("CARGO_BIN_EXE_chm"))
            .current_dir(self.0.path())
            .args(["--json", "--state-dir", "state", "memory"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        for bytes in [&out.stdout, &out.stderr] {
            for marker in ["orchard", "granite", "banyan", "cypress", "unpublished"] {
                assert!(!String::from_utf8_lossy(bytes).contains(marker));
            }
        }
        assert_eq!(
            out.status.success(),
            success,
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let result: Value =
            serde_json::from_slice(if success { &out.stdout } else { &out.stderr }).unwrap();
        assert_eq!(result["schema_version"], 1);
        result
    }

    fn run(&self, args: &[&str]) -> Value {
        self.invoke(args, "", true)
    }

    fn diverge(&self, items: &Value) -> Value {
        let memory = items[0]["memory_id"].as_str().unwrap();
        let source = items[1]["source_id"].as_str().unwrap();
        let preview = self.run(&["merge", source, "--into", memory]);
        assert_eq!(preview["plan"]["memory_id"], memory);
        assert_eq!(self.run(&["show", memory])["memory"]["version"], 1);
        let plan = preview["plan"]["plan_id"].as_str().unwrap();
        assert_eq!(self.run(&["apply", plan])["receipt"]["version"], 2);
        fs::write(self.0.path().join("root/a.md"), "banyan").unwrap();
        assert_eq!(self.run(&["scan"])["items"][0]["action"], "conflict");
        let list = self.run(&["conflicts", "list"]);
        let id = list["conflicts"][0]["conflict_id"].as_str().unwrap();
        let view = self.run(&["conflicts", "show", id])["conflict"].clone();
        assert_eq!(view["memory_id"], memory);
        assert_eq!(view["conflict_id"], id);
        view
    }
}

#[test]
fn merge_preview_and_explicit_apply_survive_process_restarts() {
    let (f, items) = Fixture::new();
    let args = [
        "merge",
        items[0]["source_id"].as_str().unwrap(),
        items[1]["source_id"].as_str().unwrap(),
    ];
    let preview = f.run(&args);
    let plan = preview["plan"]["plan_id"].as_str().unwrap();
    let count = || f.run(&["list"])["memories"].as_array().unwrap().len();
    assert_eq!(count(), 2);
    let first = f.run(&["apply", plan]);
    assert_eq!(first["receipt"]["version"], 1);
    assert_eq!(first, f.run(&["apply", plan]));
    assert_eq!(count(), 3);
}

#[test]
fn conflict_choices_close_once_without_touching_the_source() {
    for take in ["central", "source", "text"] {
        let (f, items) = Fixture::new();
        let view = f.diverge(&items);
        let id = view["conflict_id"].as_str().unwrap();
        let token = view["token"].as_str().unwrap();
        f.invoke(
            &[
                "conflicts",
                "resolve",
                id,
                "--take",
                take,
                "--expected",
                "obsolete",
            ],
            if take == "text" { "unpublished" } else { "" },
            false,
        );
        let mut args = vec![
            "conflicts",
            "resolve",
            id,
            "--take",
            take,
            "--expected",
            token,
        ];
        if take == "source" {
            args.extend(["--source", items[0]["source_id"].as_str().unwrap()]);
        }
        let text = if take == "text" { "cypress\n" } else { "" };
        let first = f.invoke(&args, text, true);
        assert_eq!(
            first["receipt"]["version"],
            if take == "central" { 2 } else { 3 }
        );
        assert_eq!(first, f.invoke(&args, text, true));
        f.run(&["scan"]);
        assert_eq!(
            f.run(&["conflicts", "list"])["conflicts"],
            serde_json::json!([])
        );
        assert_eq!(fs::read(f.0.path().join("root/a.md")).unwrap(), b"banyan");
    }
}
