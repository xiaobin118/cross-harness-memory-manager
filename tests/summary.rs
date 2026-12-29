use chm::{
    Error, Result,
    adapter::{discover, read},
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    store::{Decision, DecisionBatch, Store},
    vault::Vault,
};
use std::fs;

struct Keys;

impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([37; 32]))
    }
}

#[test]
fn summaries_only_show_current_metadata_in_the_selected_scope() -> Result<()> {
    let dir = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir())?)?;
    let vault = Vault::new(
        &dir.path().join("blobs"),
        "0123456789abcdef0123456789abcdef",
        Keys,
    )?;
    let db = dir.path().join("memory.sqlite3");
    let mut store = Store::open(&db, &vault)?;
    for (event, memory, project, expected, content) in [
        ("e1", "b", "other", None, "shared words"),
        ("e2", "a", "demo", None, "shared words"),
        ("e3", "a", "demo", Some(1), "secret synthetic content"),
    ] {
        let path = dir.path().join(project);
        fs::create_dir_all(&path)?;
        fs::write(path.join("topic.md"), content)?;
        let root = RegisteredRoot::new(Harness::Dsh, project, &path)?;
        let body = vault.put(read(&discover(&root)?[0])?)?;
        store.commit(
            expected,
            DecisionBatch::new(event, memory, project, Decision::Revise { body }),
        )?;
    }

    let a = store.summary("a")?;
    let b = store.summary("b")?;
    assert_eq!(
        (a.memory_id.as_str(), a.version, a.indexed),
        ("a", 2, false)
    );
    assert_eq!((b.memory_id.as_str(), b.version, b.indexed), ("b", 1, true));
    assert_ne!(a.scope, b.scope);
    assert_eq!(
        serde_json::to_value(&a)?,
        serde_json::json!({
            "memory_id": "a", "version": 2, "scope": a.scope, "indexed": false
        })
    );
    assert_eq!(store.memories(Some("demo"))?, std::slice::from_ref(&a));
    assert_eq!(store.memories(Some("other"))?, std::slice::from_ref(&b));
    assert_eq!(
        store.search_summaries("other", "shared words")?,
        std::slice::from_ref(&b)
    );
    assert!(store.search_summaries("demo", "shared words")?.is_empty());
    assert!(
        store
            .search_summaries("other", "words OR alpha")?
            .is_empty()
    );
    assert!(store.memories(Some("unknown"))?.is_empty());
    assert_eq!(store.memories(None)?, [a, b]);
    assert!(matches!(store.summary("absent"), Err(Error::Missing)));

    // Report actual index membership, even if external damage removed a row.
    rusqlite::Connection::open(&db)?.execute("DELETE FROM memory_fts", [])?;
    assert!(!store.summary("b")?.indexed);
    store.rebuild()?;
    assert!(store.summary("b")?.indexed);
    Ok(())
}
