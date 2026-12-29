use chm::{
    Error, Result,
    adapter::{discover, read},
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot, SnapshotInput},
    vault::{BodyRef, Vault},
};
use std::{fs, path::Path};

#[derive(Clone, Copy)]
struct Keys(Option<u8>);

impl KeyProvider for Keys {
    fn unlock(&self, _key_id: &str) -> Result<DataKey> {
        self.0
            .map(|v| DataKey::new([v; 32]))
            .ok_or(Error::KeyLocked)
    }
}

fn input(dir: &Path, body: &[u8]) -> SnapshotInput {
    let root = dir.join("source");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("PATH_MARKER.md"), body).unwrap();
    let root = RegisteredRoot::new(Harness::Dsh, "demo", &root).unwrap();
    read(&discover(&root).unwrap()[0]).unwrap()
}

fn temp() -> tempfile::TempDir {
    tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap()
}

const PRIVATE: &[u8] = b"# TITLE_MARKER\r\napi_key=BODY_MARKER\r\n";
const KEY_ID: &str = "0123456789abcdef0123456789abcdef";

#[test]
fn sensitive_round_trip() {
    let dir = temp();
    let blobs = dir.path().join("vault");
    let vault = Vault::new(&blobs, KEY_ID, Keys(Some(7))).unwrap();
    let original = input(dir.path(), PRIVATE);
    let source = original.source_id.clone();
    let fingerprint = original.fingerprint;
    let reference = vault.put(original).unwrap();
    let value = serde_json::to_value(&reference).unwrap();
    assert_eq!(value.as_object().unwrap().len(), 2);
    assert!(value["blob_ref"].is_string() && value["ciphertext_hash"].is_string());
    let second = vault.put(input(dir.path(), PRIVATE)).unwrap();
    assert_ne!(reference, second);
    let stored = fs::read(blobs.join(value["blob_ref"].as_str().unwrap())).unwrap();
    for marker in [
        b"TITLE_MARKER".as_slice(),
        b"PATH_MARKER",
        b"BODY_MARKER",
        &fingerprint,
    ] {
        assert!(!stored.windows(marker.len()).any(|b| b == marker));
    }
    let restarted = Vault::new(&blobs, KEY_ID, Keys(Some(7))).unwrap();
    let restored = restarted.snapshot(&reference).unwrap();
    assert_eq!(restored.source_id, source);
    assert_eq!(restored.evidence.relative_path, Path::new("PATH_MARKER.md"));
    assert_eq!(restored.fingerprint, fingerprint);
    assert_eq!(restarted.get(&reference).unwrap(), PRIVATE);
    assert!(reference.indexable().is_none());
}

#[test]
fn locked_key_keeps_cursor() {
    let dir = temp();
    let blobs = dir.path().join("vault");
    let vault = Vault::new(&blobs, KEY_ID, Keys(None)).unwrap();
    let mut cursor = 4;
    let result = vault
        .put(input(dir.path(), PRIVATE))
        .inspect(|_| cursor += 1);
    assert_eq!(result.unwrap_err().code(), "key-locked");
    assert_eq!(cursor, 4);
    assert!(!blobs.exists() || fs::read_dir(&blobs).unwrap().next().is_none());
}

#[test]
fn tampered_blob_is_rejected() {
    let dir = temp();
    let blobs = dir.path().join("vault");
    let vault = Vault::new(&blobs, KEY_ID, Keys(Some(7))).unwrap();
    let reference = vault.put(input(dir.path(), PRIVATE)).unwrap();
    let wrong = Vault::new(&blobs, KEY_ID, Keys(Some(8))).unwrap();
    assert_eq!(
        wrong.get(&reference).unwrap_err().code(),
        "authentication-failed"
    );
    let path = blobs.join(reference.blob_ref());
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] ^= 1;
    fs::write(path, bytes).unwrap();
    assert_eq!(
        vault.get(&reference).unwrap_err().code(),
        "authentication-failed"
    );
}

#[test]
fn explicit_sensitivity_overrides_public_content() {
    let dir = temp();
    let vault = Vault::new(&dir.path().join("vault"), KEY_ID, Keys(Some(4))).unwrap();
    let plain = vault.put(input(dir.path(), b"# public")).unwrap();
    assert!(plain.indexable().is_some());
    assert_eq!(vault.get(&plain).unwrap(), b"# public");
    let secret = vault.put_sensitive(input(dir.path(), b"# public")).unwrap();
    assert!(secret.indexable().is_none());
    let restored = vault.snapshot(&secret).unwrap();
    assert!(vault.put(restored).unwrap().indexable().is_none());
    let mut value = serde_json::to_value(&secret).unwrap();
    value["blob_ref"] = "../escape".into();
    if let Ok(forged) = serde_json::from_value::<BodyRef>(value) {
        assert!(vault.get(&forged).is_err());
    }
}

#[test]
fn missing_blob_does_not_create_a_replacement() {
    let dir = temp();
    let blobs = dir.path().join("vault");
    let vault = Vault::new(&blobs, KEY_ID, Keys(Some(5))).unwrap();
    let reference = vault.put_sensitive(input(dir.path(), PRIVATE)).unwrap();
    fs::remove_file(blobs.join(reference.blob_ref())).unwrap();
    assert_eq!(
        vault.get(&reference).unwrap_err().code(),
        "snapshot-missing"
    );
    assert_eq!(fs::read_dir(&blobs).unwrap().count(), 0);
    let invalid_dir = dir.path().join("file");
    fs::write(&invalid_dir, b"file").unwrap();
    let unavailable = Vault::new(&invalid_dir, KEY_ID, Keys(Some(5))).unwrap();
    assert_eq!(unavailable.get(&reference).unwrap_err().code(), "io");
}

#[test]
fn automatic_detection_and_unverified_codex_scope_fail_closed() {
    let dir = temp();
    let vault = Vault::new(&dir.path().join("vault"), KEY_ID, Keys(None)).unwrap();
    for body in [
        "APIKEY = BODY_MARKER",
        "token: BODY_MARKER",
        "sensitive:true\nBODY_MARKER",
    ] {
        assert_eq!(
            vault
                .put(input(dir.path(), body.as_bytes()))
                .unwrap_err()
                .code(),
            "key-locked"
        );
    }
    let codex = dir.path().join("codex");
    fs::create_dir(&codex).unwrap();
    fs::write(
        codex.join("raw_memories.md"),
        include_bytes!("fixtures/codex/raw_memories.md"),
    )
    .unwrap();
    let root = RegisteredRoot::new(Harness::Codex, "unverified", &codex).unwrap();
    let snapshot = read(&discover(&root).unwrap()[0]).unwrap();
    assert_eq!(vault.put(snapshot).unwrap_err().code(), "key-locked");
}

#[test]
fn process_exit_leaves_no_plaintext_in_managed_state() {
    use std::process::Command;
    if std::env::var_os("CHM_TEST_VAULT_CHILD").is_some() {
        let scratch = temp();
        let vault = Vault::new(&scratch.path().join("blobs"), KEY_ID, Keys(Some(6))).unwrap();
        let source = temp();
        let snap = input(source.path(), PRIVATE);
        eprintln!("{snap:?}");
        let reference = vault.put(snap).unwrap();
        fs::write(
            scratch.path().join("reference.json"),
            serde_json::to_vec(&reference).unwrap(),
        )
        .unwrap();
        // The parent owns this temp directory and inspects it after exit.
        println!("{}", scratch.keep().display());
        return;
    }
    let dir = temp();
    let result = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "process_exit_leaves_no_plaintext_in_managed_state",
            "--nocapture",
        ])
        .env("CHM_TEST_VAULT_CHILD", "1")
        .env("TEMP", dir.path())
        .env("TMP", dir.path())
        .env("TMPDIR", dir.path())
        .output()
        .unwrap();
    assert!(result.status.success());
    fn check(data: &[u8]) {
        for marker in ["TITLE_MARKER", "PATH_MARKER", "BODY_MARKER"] {
            assert!(!data.windows(marker.len()).any(|v| v == marker.as_bytes()));
        }
    }
    check(&result.stdout);
    check(&result.stderr);
    fn inspect(dir: &Path) -> usize {
        let mut files = 0;
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            check(path.file_name().unwrap().as_encoded_bytes());
            if path.is_dir() {
                files += inspect(&path);
            } else {
                check(&fs::read(path).unwrap());
                files += 1;
            }
        }
        files
    }
    assert_eq!(inspect(dir.path()), 2);
}
