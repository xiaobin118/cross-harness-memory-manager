use chm::{
    Error, Result,
    adapter::{discover, read},
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    store::{Decision, DecisionBatch, Store},
    vault::Vault,
};
use std::fs;

struct Keys(bool);
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        if !self.0 {
            return Err(Error::KeyLocked);
        }
        Ok(DataKey::new([82; 32]))
    }
}

#[test]
fn audit_keeps_links_without_exposing_private_ids_tokens_or_snapshot_metadata() {
    let dir = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let root = dir.path().join("privatefolder");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("privatefile.md"), "secret privatecontent").unwrap();
    let root = RegisteredRoot::new(Harness::Dsh, "privateproject", &root).unwrap();
    let make_vault = |unlocked| {
        Vault::new(
            &dir.path().join("vault"),
            "00000000000000000000000000000000",
            Keys(unlocked),
        )
        .unwrap()
    };
    let db = dir.path().join("state.db");
    let vault = make_vault(true);
    let descriptor = discover(&root).unwrap().remove(0);
    let body = vault.put(read(&descriptor).unwrap()).unwrap();
    assert!(body.indexable().is_none());
    let mut store = Store::open(&db, &vault).unwrap();
    let token = "ab".repeat(32);
    let first = format!("resolve:{token}");
    let revise = || Decision::Revise { body: body.clone() };
    store
        .commit(
            None,
            DecisionBatch::new(&first, "private-id", "privateproject", revise()),
        )
        .unwrap();
    let next = DecisionBatch::new("second", "private-id", "privateproject", revise())
        .and(Decision::Observe {
            source_id: descriptor.source_id().clone(),
            body: body.clone(),
        })
        .and(Decision::OpenConflict {
            conflict_id: "private-conflict".into(),
            base: body.clone(),
            ours: body.clone(),
            theirs: body.clone(),
        })
        .with_trace(&first, &first);
    store.commit(Some(1), next.clone()).unwrap();
    store.commit(Some(1), next).unwrap();
    drop(store);

    let locked = make_vault(false);
    let mut store = Store::open(&db, &locked).unwrap();
    let audit = store.audit().unwrap();
    assert_eq!(audit.len(), 2);
    assert!(audit[0].position < audit[1].position);
    assert_eq!((audit[0].version, audit[1].version), (1, 2));
    assert_ne!(audit[0].event_id, audit[1].event_id);
    assert_eq!(audit[0].correlation_id, audit[1].correlation_id);
    assert_eq!(Some(&audit[0].event_id), audit[1].causation_id.as_ref());
    assert_eq!(audit[0].memory_id, audit[1].memory_id);
    assert_eq!(audit[1].kind, "conflict");
    assert!(audit[1].conflict_id.is_some());
    let json = serde_json::to_string(&audit).unwrap();
    for marker in [
        "private",
        "secret",
        "resolve:",
        &token,
        body.blob_ref(),
        "ciphertext_hash",
        "blob_ref",
        "payload",
        "index_text",
    ] {
        assert!(!json.contains(marker), "{marker}");
    }
    store.rebuild().unwrap();
    assert_eq!(audit, store.audit().unwrap());
}
