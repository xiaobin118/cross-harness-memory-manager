use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const FIRST: &str = "orangesampleone\r\n";
const NEXT: &str = "orangesampletwo\n";

fn invoke(dir: &Path, args: &[&str], key: Option<&[u8]>, expected: Option<&str>) -> Value {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chm"));
    cmd.current_dir(dir)
        .args(["--state-dir", "state", "--json"]);
    if key.is_some() {
        cmd.arg("--key-stdin");
    }
    let mut child = cmd
        .arg("memory")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(key) = key
        && let Err(error) = child.stdin.take().unwrap().write_all(key)
    {
        // Argument errors and keyless audit may close stdin before the write.
        assert!(
            (expected.is_some() || args == ["audit"])
                && error.kind() == std::io::ErrorKind::BrokenPipe
        );
    }
    let out = child.wait_with_output().unwrap();
    for bytes in [&out.stdout, &out.stderr] {
        let text = String::from_utf8_lossy(bytes);
        assert!(
            !text.contains("orangesample")
                && !text.contains("blob_ref")
                && !text.contains("ciphertext_hash")
        );
        if let Some(key) = key.filter(|key| !key.is_empty()) {
            assert!(!bytes.windows(key.len()).any(|w| w == key));
        }
    }
    assert_eq!(
        out.status.success(),
        expected.is_none(),
        "{args:?} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value: Value = serde_json::from_slice(if expected.is_some() {
        &out.stderr
    } else {
        &out.stdout
    })
    .unwrap();
    assert_eq!(value["schema_version"], 1);
    if let Some(code) = expected {
        assert_eq!(value["error"], code);
    }
    value
}

fn check_state(dir: &Path, key: &[u8]) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check_state(&path, key);
            continue;
        }
        let bytes = fs::read(path).unwrap();
        assert!(!bytes.windows(key.len()).any(|s| s == key));
        assert!(!bytes.windows(12).any(|s| s == b"orangesample"));
        assert!(!bytes.windows(9).any(|s| s == b"MEMORY.md"));
        for text in [FIRST, NEXT] {
            let digest = Sha256::digest(text.as_bytes());
            assert!(!bytes.windows(digest.len()).any(|s| s == &digest[..]));
            assert!(!String::from_utf8_lossy(&bytes).contains(&format!("{digest:x}")));
        }
    }
}

#[test]
fn codex_read_only_through_real_cli_restarts_and_sealed_outbox() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path();
    fs::create_dir(dir.join("codex")).unwrap();
    let file = dir.join("codex/MEMORY.md");
    fs::write(&file, FIRST).unwrap();
    let registration = invoke(
        dir,
        &[
            "root",
            "add",
            "--project",
            "demo",
            "--harness",
            "codex",
            "--path",
            "codex",
        ],
        None,
        None,
    );
    let root = registration["root"]["id"].as_str().unwrap();
    let mut key = [0; 32];
    getrandom::fill(&mut key).unwrap();
    let run = |args: &[&str]| invoke(dir, args, Some(&key), None);
    let first = run(&["scan"]);
    let item = &first["items"][0];
    let id = item["memory_id"].as_str().unwrap();
    assert_eq!(item["version"], 1);
    assert!(item["source_id"].is_string());
    assert_eq!(fs::read(&file).unwrap(), FIRST.as_bytes());
    let staged = dir.join("codex/staged.tmp");
    fs::write(&staged, NEXT).unwrap();
    fs::rename(staged, &file).unwrap();
    let mut wrong = key;
    wrong[0] ^= 1;
    invoke(dir, &["scan"], Some(&wrong), Some("key-unavailable"));
    invoke(dir, &["scan"], None, Some("key-unavailable"));
    let next = run(&["watch", "--once"]);
    let edit = &next["watch"]["items"][0];
    assert_eq!(edit["version"], 2);
    assert_eq!(edit["memory_id"], id);
    assert_eq!(edit["source_id"], item["source_id"]);
    assert_eq!(run(&["recover"])["recovery"]["delivered"], 0);
    let summary = run(&["show", id]);
    assert_eq!(summary["memory"]["version"], 2);
    assert_eq!(summary["memory"]["indexed"], false);
    assert_eq!(
        run(&["search", "orangesampletwo", "--project", "demo"])["memories"],
        json!([])
    );
    invoke(
        dir,
        &[
            "projection",
            "bind",
            id,
            "--root",
            root,
            "--path",
            "MEMORY.md",
        ],
        Some(&key),
        Some("inventory-only"),
    );
    assert_eq!(fs::read(&file).unwrap(), NEXT.as_bytes());
    let state = dir.join("state");
    assert!(state.join("ingress.sqlite3").is_file());
    assert!(state.join("memory.sqlite3").is_file());
    let snapshots = fs::read_dir(state.join("vault"))
        .unwrap()
        .collect::<std::io::Result<Vec<_>>>()
        .unwrap();
    assert!(snapshots.len() >= 2);
    assert!(
        snapshots
            .iter()
            .all(|entry| entry.file_name().to_string_lossy().starts_with("sealed-"))
    );
    check_state(&state, &key);
    let events = run(&["audit"]);
    assert_eq!(invoke(dir, &["audit"], None, None), events);
    let entries = events["events"].as_array().unwrap();
    assert!(
        entries
            .iter()
            .any(|e| e["memory_id"] == id && e["version"] == 1)
    );
    assert!(
        entries
            .iter()
            .any(|e| e["memory_id"] == id && e["version"] == 2)
    );
    let marker = state.join("key-id");
    fs::rename(&marker, state.join("marker-backup")).unwrap();
    invoke(dir, &["scan"], Some(&wrong), Some("key-unavailable"));
    assert!(!marker.exists());
}

#[test]
fn concurrent_first_use_cannot_replace_another_pipe_key() {
    let dir = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let mut candidates = [[0; 32]; 2];
    for key in &mut candidates {
        getrandom::fill(key).unwrap();
    }
    let mut children = candidates
        .iter()
        .map(|key| {
            let child = Command::new(env!("CARGO_BIN_EXE_chm"))
                .current_dir(dir.path())
                .args([
                    "--state-dir",
                    "state",
                    "--json",
                    "--key-stdin",
                    "memory",
                    "scan",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            (key, child)
        })
        .collect::<Vec<_>>();
    for (key, child) in &mut children {
        child.stdin.take().unwrap().write_all(*key).unwrap();
    }
    let mut wins = 0;
    for (key, child) in children {
        let out = child.wait_with_output().unwrap();
        if out.status.success() {
            wins += 1;
            invoke(dir.path(), &["scan"], Some(key), None);
        } else {
            let error: Value = serde_json::from_slice(&out.stderr).unwrap();
            assert_eq!(error["error"], "key-unavailable");
        }
    }
    assert_eq!(wins, 1);
}

#[test]
fn stdin_key_is_exact_isolated_and_never_review_text() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path();
    let marker = dir.join("state/key-id");
    for n in [0, 31, 33] {
        invoke(dir, &["scan"], Some(&vec![45; n]), Some("invalid-input"));
        assert!(!marker.exists());
    }
    invoke(
        dir,
        &[
            "conflicts",
            "resolve",
            "abc",
            "--take",
            "text",
            "--expected",
            "abc",
        ],
        Some(&[45; 32]),
        Some("invalid-input"),
    );
    assert!(!marker.exists());
    let system = "cccccccccccccccccccccccccccccccc";
    fs::write(&marker, system).unwrap();
    invoke(dir, &["scan"], Some(&[45; 32]), Some("key-unavailable"));
    assert_eq!(fs::read_to_string(&marker).unwrap(), system);
}

#[test]
fn codex_reviewed_template_is_version_bound_and_isolated_from_source() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path();
    let register = |path: &str, harness: &str, project: &str| {
        fs::create_dir(dir.join(path)).unwrap();
        invoke(
            dir,
            &[
                "root",
                "add",
                "--project",
                project,
                "--harness",
                harness,
                "--path",
                path,
            ],
            None,
            None,
        )["root"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let original = register("codex", "codex", "demo");
    let target = register("topics", "dsh", "demo");
    let unrelated = register("other", "dsh", "foreign");
    let source = dir.join("codex/MEMORY.md");
    let content = "orangesampleone\n- Use pnpm.\npassword: orangesampletwo\nDo not use pnpm\n使用中文回答。\n";
    fs::write(&source, content).unwrap();
    let mut key = [0; 32];
    getrandom::fill(&mut key).unwrap();
    let run = |args: &[&str]| invoke(dir, args, Some(&key), None);
    let scanned = run(&["scan"]);
    let id = scanned["items"][0]["memory_id"].as_str().unwrap();
    let args = [
        "extract-codex",
        "--memory",
        id,
        "--version",
        "1",
        "--project",
        "demo",
        "--target",
        &target,
    ];
    let mut wrong = args;
    wrong[8] = &unrelated;
    invoke(dir, &wrong, Some(&key), Some("scope-mismatch"));
    wrong[8] = &original;
    invoke(dir, &wrong, Some(&key), Some("scope-mismatch"));
    invoke(dir, &args, None, Some("key-unavailable"));
    let candidates = run(&args);
    let found = candidates["extraction"]["candidates"].as_array().unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(found[0]["line"], 2);
    assert_eq!(found[1]["line"], 5);
    let mut select = args.to_vec();
    select.extend(["--line", "3"]);
    invoke(dir, &select, Some(&key), Some("projection-denied"));
    select[10] = "2";
    let result = run(&select);
    let preview = &result["extraction"];
    let topic = dir.join("topics").join(preview["topic"].as_str().unwrap());
    assert!(!topic.exists());
    assert!(preview["preview"].as_str().unwrap().contains("pnpm"));
    assert!(!preview["preview"].as_str().unwrap().contains("Use pnpm."));
    let mut apply = select.clone();
    apply.extend(["--apply", preview["token"].as_str().unwrap()]);
    apply[10] = "5";
    invoke(dir, &apply, Some(&key), Some("policy-changed"));
    apply[10] = "2";
    fs::write(&source, "Use yarn").unwrap();
    invoke(dir, &apply, Some(&key), Some("stale-version"));
    fs::write(&source, content).unwrap();
    assert_eq!(run(&apply)["extraction"]["published"], true);
    assert_eq!(
        fs::read_to_string(&topic).unwrap(),
        preview["preview"].as_str().unwrap()
    );
    fs::write(&topic, "existing").unwrap();
    invoke(dir, &apply, Some(&key), Some("stale-version"));
    assert_eq!(fs::read_to_string(&topic).unwrap(), "existing");
    fs::write(&topic, preview["preview"].as_str().unwrap()).unwrap();
    run(&["scan"]);
    fs::write(
        dir.join("state/recall.json"),
        json!({"schema_version":1,"projects":[{"cwd":dir,"project":"demo"}]}).to_string(),
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_chm"))
        .arg("--state-dir")
        .arg(dir.join("state"))
        .args(["--json", "memory", "recall", "--cwd"])
        .arg(dir)
        .args(["--query", "pnpm"])
        .output()
        .unwrap();
    assert!(result.status.success());
    let recall: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(recall["status"], "ok");
    assert_eq!(recall["items"].as_array().unwrap().len(), 1);
    assert_eq!(recall["items"][0]["harness"], "dsh");
    assert_eq!(run(&["show", id])["memory"]["indexed"], false);
    assert_eq!(fs::read_to_string(&source).unwrap(), content);
    fs::write(&source, "Use yarn").unwrap();
    run(&["scan"]);
    invoke(dir, &select, Some(&key), Some("stale-version"));
    check_state(&dir.join("state"), &key);
}
