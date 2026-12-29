mod common;

use chm::{
    Result,
    adapter::{discover, read},
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    store::{Decision, DecisionBatch, Store},
    vault::Vault,
};
use common::Fixture;
use std::fs;

fn hits(f: &Fixture, project: &str, query: &str) -> Vec<String> {
    f.run(&["search", query, "--project", project])["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["memory_id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn embedded_han_terms_are_scoped() {
    let f = Fixture::new();
    f.register("dsh");
    let first = "在发布前检查构建缓存是否过期\ncheck the cache before publishing a release";
    f.replace("dsh/caching.md", first.as_bytes());
    let other = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    fs::write(other.path().join("caching.md"), "缓存 cache cache cache").unwrap();
    f.run(&[
        "root",
        "add",
        "--harness",
        "dsh",
        "--project",
        "other",
        "--path",
        other.path().to_str().unwrap(),
    ]);
    f.run(&["scan"]);
    let id = |project| {
        f.run(&["list", "--project", project])["memories"][0]["memory_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let demo_id = id("demo");
    let other_id = id("other");
    assert_ne!(demo_id, other_id);
    let expected = std::slice::from_ref(&demo_id);
    assert_eq!(hits(&f, "demo", "缓存"), expected);
    assert_eq!(hits(&f, "demo", "构建缓存"), expected);
    assert_eq!(hits(&f, "demo", "在发布前检查构建缓存是否过期"), expected);
    assert_eq!(hits(&f, "other", "缓存"), [other_id]);
    assert!(hits(&f, "other", "构建缓存").is_empty());
    assert_eq!(hits(&f, "demo", "CACHE before"), expected);
    assert!(hits(&f, "demo", "before cache").is_empty());
    assert!(hits(&f, "demo", "ach").is_empty());
    assert!(hits(&f, "demo", "quartz").is_empty());
    f.replace("dsh/caching.md", "修改后的条目".as_bytes());
    f.run(&["scan", "--project", "demo"]);
    assert!(hits(&f, "demo", "缓存").is_empty());
    let edited = f.run(&["search", "条目", "--project", "demo"]);
    assert_eq!(edited["memories"][0]["memory_id"], demo_id);
    assert_eq!(edited["memories"][0]["version"], 2);
    f.expect_bytes("dsh/caching.md", "修改后的条目".as_bytes());
}

#[test]
fn ranked_hits_precede_sorted_literal_only_hits_without_punctuation_expansion() {
    let f = Fixture::new();
    f.register("dsh");
    f.replace("dsh/ranked.md", "缓存".as_bytes());
    f.replace("dsh/a.md", "检查缓存失效".as_bytes());
    f.replace("dsh/b.md", "清除缓存%_\"再试".as_bytes());
    f.run(&["scan"]);
    let ranked = hits(&f, "demo", "缓存");
    let a = hits(&f, "demo", "检查缓存失效");
    let b = hits(&f, "demo", "清除缓存");
    assert_eq!(a.len(), 1);
    assert_eq!(b.len(), 1);
    let mut tail = vec![a[0].clone(), b[0].clone()];
    tail.sort();
    assert_eq!(ranked.len(), 3);
    assert_eq!(ranked[1..], tail);
    assert!(!tail.contains(&ranked[0]));
    assert_eq!(hits(&f, "demo", "缓存%_\""), b);
    assert!(hits(&f, "demo", "缓存%_X").is_empty());
}

struct Keys;
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([42; 32]))
    }
}

#[test]
fn sealed_replacement_is_not_found_by_literal_or_phrase() {
    let tmp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let src = tmp.path().join("src");
    fs::create_dir(&src).unwrap();
    let root = RegisteredRoot::new(Harness::Dsh, "demo", &src).unwrap();
    let vault = Vault::new(
        &tmp.path().join("vault"),
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        Keys,
    )
    .unwrap();
    let mut store = Store::open(&tmp.path().join("db"), &vault).unwrap();
    let input = |value: &str| {
        fs::write(src.join("topic.md"), value).unwrap();
        read(&discover(&root).unwrap()[0]).unwrap()
    };
    let edit = |event, body| DecisionBatch::new(event, "one", "demo", Decision::Revise { body });
    store
        .commit(None, edit("one", vault.put(input("检查缓存")).unwrap()))
        .unwrap();
    assert_eq!(store.search("demo", "缓存").unwrap(), ["one"]);
    store
        .commit(
            Some(1),
            edit("two", vault.put_sensitive(input("敏感缓存")).unwrap()),
        )
        .unwrap();
    for term in ["缓存", "检查缓存", "敏感缓存"] {
        assert!(store.search("demo", term).unwrap().is_empty());
    }
    for term in ["", "  ", "缓存\0"] {
        assert_eq!(
            store.search("demo", term).unwrap_err().code(),
            "invalid-input"
        );
    }
}
