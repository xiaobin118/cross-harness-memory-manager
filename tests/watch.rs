use chm::{
    model::{Harness, RegisteredRoot},
    watch::Watcher,
};
use std::{fs, time::Duration};

#[test]
fn watch_starts_with_every_root_then_polls_even_without_notifications() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let roots: Vec<_> = ["one", "two"]
        .iter()
        .map(|name| {
            let path = temp.path().join(name);
            fs::create_dir(&path).unwrap();
            RegisteredRoot::new(Harness::Dsh, "demo", &path).unwrap()
        })
        .collect();
    // Simulate a root going offline after registration. Watch setup must
    // still return its id for the initial and periodic recovery attempts.
    fs::rename(roots[1].path(), temp.path().join("offline")).unwrap();
    let mut watcher = Watcher::new(&roots);
    let initial = watcher.next_batch(Duration::from_secs(20));
    assert_eq!(initial.len(), 2);
    for (wake, root) in initial.iter().zip(&roots) {
        assert_eq!(wake.root_id, root.id());
    }
    assert!(initial[1].gap);
    let periodic = watcher.next_batch(Duration::ZERO);
    assert_eq!(periodic.len(), 2);
    assert!(periodic[1].gap);
}

#[test]
fn empty_registry_returns_without_blocking() {
    let mut watcher = Watcher::new(&[]);
    assert!(watcher.next_batch(Duration::from_secs(20)).is_empty());
}
