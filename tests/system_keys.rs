//! Opt in explicitly. This test needs an unlocked platform credential store.
#![cfg(any(windows, target_os = "linux"))]

use chm::{
    Error,
    keys::{KeyProvider, SERVICE, SystemKeys},
    model::{Harness, RegisteredRoot},
    registry,
    store::Store,
    vault::Vault,
};
use keyring::Entry;
use serde_json::Value;
use std::{fs, process::Command};
use zeroize::Zeroizing;

// The ID is always returned by a successful, collision-checked provision.
// Never accept an ID from arguments, environment, or a state directory.
struct Provisioned {
    id: String,
    armed: bool,
}

impl Drop for Provisioned {
    fn drop(&mut self) {
        if self.armed
            && let Ok(entry) = Entry::new(SERVICE, &self.id)
        {
            let _ = entry.delete_credential();
        }
    }
}

#[test]
#[ignore = "creates and removes a random credential in the Windows or Linux system store"]
fn system_vault_round_trip_and_removal() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let state = temp.path().join("state");
    let root = temp.path().join("codex");
    fs::create_dir(&root).unwrap();
    let file = root.join("MEMORY.md");
    let body = "synthetic-system-key-body";
    fs::write(&file, body).unwrap();
    registry::add(
        &state,
        RegisteredRoot::new(Harness::Codex, "demo", &root).unwrap(),
    )
    .unwrap();
    let mut key = Provisioned {
        id: SystemKeys.provision().unwrap(),
        armed: true,
    };
    fs::write(state.join("key-id"), &key.id).unwrap();
    let invoke = |command: &str, success: bool| {
        let out = Command::new(env!("CARGO_BIN_EXE_chm"))
            .current_dir(temp.path())
            .args(["--state-dir", "state", "--json", "memory", command])
            .output()
            .unwrap();
        assert_eq!(out.status.success(), success);
        for bytes in [&out.stdout, &out.stderr] {
            let text = String::from_utf8_lossy(bytes);
            assert!(!text.contains(body) && !text.contains(&key.id));
        }
        serde_json::from_slice::<Value>(if success { &out.stdout } else { &out.stderr }).unwrap()
    };
    // Each CLI call starts a new process without receiving key material.
    let scan = invoke("scan", true);
    let id = scan["items"][0]["memory_id"].as_str().unwrap();
    assert_eq!(invoke("recover", true)["recovery"]["delivered"], 0);
    let vault = Vault::new(&state.join("vault"), &key.id, SystemKeys).unwrap();
    let db = state.join("memory.sqlite3");
    let head = || Store::open(&db, &vault).unwrap().head(id).unwrap().unwrap();
    let first = head();
    assert!(first.body.indexable().is_none());
    assert_eq!(vault.get(&first.body).unwrap(), body.as_bytes());

    // Leave cleanup armed until deletion succeeds, then check absence both
    // before and after recovery without ever exposing secret bytes.
    let entry = Entry::new(SERVICE, &key.id).unwrap();
    entry.delete_credential().unwrap();
    key.armed = false;
    assert!(matches!(
        SystemKeys.unlock(&key.id),
        Err(Error::KeyUnavailable)
    ));
    fs::write(file, format!("{body}-changed")).unwrap();
    assert_eq!(invoke("recover", false)["error"], "key-unavailable");
    assert_eq!(head().version, first.version);
    assert_eq!(head().body, first.body);
    assert!(matches!(vault.get(&first.body), Err(Error::KeyUnavailable)));
    assert!(fs::read_to_string(state.join("key-id")).unwrap() == key.id);
    assert!(matches!(
        Entry::new(SERVICE, &key.id)
            .unwrap()
            .get_secret()
            .map(Zeroizing::new),
        Err(keyring::Error::NoEntry)
    ));
}
