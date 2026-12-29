//! Filesystem notifications are hints. Only a full adapter scan can supply
//! trusted bytes. Bound memory to one pending flag per registered root.
use crate::{
    adapter::{self, CODEX_SUMMARIES},
    model::{Harness, RegisteredRoot},
};
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher as _};
use std::{
    path::Path,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

const COALESCE: Duration = Duration::from_millis(30);

#[derive(Debug, PartialEq, Eq)]
pub struct Wake {
    pub root_id: String,
    pub gap: bool,
}

struct Signals {
    // None = idle, Some(false) = notified, Some(true) = possible loss.
    slots: Mutex<Vec<Option<bool>>>,
    ready: Condvar,
}

impl Signals {
    fn new(len: usize) -> Self {
        Self {
            slots: Mutex::new(vec![None; len]),
            ready: Condvar::new(),
        }
    }

    fn push(&self, index: usize, gap: bool) {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        // If a second change overflows the same slot, we can still recover the
        // current file but must not claim we observed all intermediate values.
        let occupied = slots[index].is_some();
        slots[index] = Some(gap || occupied);
        if !occupied {
            self.ready.notify_one();
        }
    }
}

fn relevant(root: &RegisteredRoot, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root.path()) else {
        return false;
    };
    if relative.as_os_str().is_empty() {
        return true;
    }
    if root.harness() == Harness::Codex && relative == Path::new(CODEX_SUMMARIES) {
        return true;
    }
    // DSH topic recognition assumes the adapter already limited traversal.
    if root.harness() != Harness::Codex && relative.components().count() != 1 {
        return false;
    }
    adapter::resource_role(root.harness(), relative).is_some()
}

fn receive(signals: &Signals, index: usize, root: &RegisteredRoot, event: notify::Result<Event>) {
    match event {
        Err(_) => signals.push(index, true),
        Ok(event) if event.need_rescan() => signals.push(index, true),
        Ok(event)
            if !event.kind.is_access()
                && (event.paths.is_empty()
                    || event.paths.iter().any(|path| relevant(root, path))) =>
        {
            signals.push(index, event.paths.is_empty());
        }
        _ => {}
    }
}

// Subscribe only to adapter directories. Never recurse through arbitrary
// subtrees or follow an untrusted link for the Codex summaries directory.
fn subscribe(
    root: &RegisteredRoot,
    index: usize,
    signals: Arc<Signals>,
) -> Option<RecommendedWatcher> {
    adapter::open_root(root).ok()?;
    let registered = root.clone();
    let mut watcher = RecommendedWatcher::new(
        move |event| receive(&signals, index, &registered, event),
        Config::default().with_follow_symlinks(false),
    )
    .ok()?;
    watcher
        .watch(root.path(), RecursiveMode::NonRecursive)
        .ok()?;
    if root.harness() == Harness::Codex {
        let path = root.path().join(CODEX_SUMMARIES);
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            // The optional directory may appear later. Its creation wakes
            // the root. Periodic scans also cover newly created directories.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(watcher),
            Err(_) => return None,
        };
        if !meta.is_dir() || meta.is_symlink() {
            return None;
        }
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            return None;
        }
        watcher.watch(&path, RecursiveMode::NonRecursive).ok()?;
    }
    Some(watcher)
}

pub struct Watcher {
    subscriptions: Vec<(String, Option<RecommendedWatcher>)>,
    signals: Arc<Signals>,
    last_full: Option<Instant>,
}

impl Watcher {
    pub fn new(roots: &[RegisteredRoot]) -> Self {
        let signals = Arc::new(Signals::new(roots.len()));
        let subscriptions = roots
            .iter()
            .enumerate()
            .map(|(index, root)| {
                (
                    root.id().to_owned(),
                    subscribe(root, index, signals.clone()),
                )
            })
            .collect();
        Self {
            subscriptions,
            signals,
            last_full: None,
        }
    }

    /// First call returns all roots immediately. Periodic scans have an
    /// independent deadline so a continuous event stream cannot starve them.
    /// Unavailable backends fall back to polling with the gap flag set.
    pub fn next_batch(&mut self, interval: Duration) -> Vec<Wake> {
        if self.subscriptions.is_empty() {
            return Vec::new();
        }
        let mut slots = self.signals.slots.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(last) = self.last_full {
            let remaining = interval.saturating_sub(last.elapsed());
            if !remaining.is_zero() {
                (slots, _) = self
                    .signals
                    .ready
                    .wait_timeout_while(slots, remaining, |s| s.iter().all(Option::is_none))
                    .unwrap_or_else(|e| e.into_inner());
                // Wait a fixed window from the first wake, never restart the
                // window on a later notification, and respect the deadline.
                let window = COALESCE.min(interval.saturating_sub(last.elapsed()));
                if !window.is_zero() {
                    (slots, _) = self
                        .signals
                        .ready
                        .wait_timeout_while(slots, window, |_| true)
                        .unwrap_or_else(|e| e.into_inner());
                }
            }
        }
        let full = self.last_full.is_none_or(|last| last.elapsed() >= interval);
        if full {
            self.last_full = Some(Instant::now());
        }
        let mut batch = Vec::new();
        for ((id, backend), slot) in self.subscriptions.iter().zip(slots.iter_mut()) {
            let signal = slot.take();
            if full || signal.is_some() {
                batch.push(Wake {
                    root_id: id.clone(),
                    gap: backend.is_none() || signal.unwrap_or(false),
                });
            }
        }
        batch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::{EventKind, event::Flag};

    fn root(harness: Harness) -> (tempfile::TempDir, RegisteredRoot) {
        let temp =
            tempfile::tempdir_in(std::fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let root = RegisteredRoot::new(harness, "test", temp.path()).unwrap();
        (temp, root)
    }

    #[test]
    fn bounded_signals_merge_changes_and_retain_loss_per_root() {
        let (_temp, root) = root(Harness::Dsh);
        let signals = Signals::new(3);
        let change = || Event::new(EventKind::Any).add_path(root.path().join("缓存.md"));
        receive(&signals, 0, &root, Ok(change()));
        receive(&signals, 1, &root, Ok(change()));
        assert_eq!(
            *signals.slots.lock().unwrap(),
            [Some(false), Some(false), None]
        );
        for _ in 0..5000 {
            receive(&signals, 1, &root, Ok(change()));
        }
        receive(
            &signals,
            2,
            &root,
            Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan)),
        );
        assert_eq!(
            *signals.slots.lock().unwrap(),
            [Some(false), Some(true), Some(true)]
        );
    }

    #[test]
    fn missing_optional_summaries_does_not_disable_the_codex_root_watch() {
        let (_temp, root) = root(Harness::Codex);
        let signals = Arc::new(Signals::new(1));
        // A platform without native notifications uses polling for either
        // configuration. Compare with the same directory as a shallow root.
        let shallow = RegisteredRoot::new(Harness::Dsh, "test", root.path()).unwrap();
        let native = subscribe(&shallow, 0, signals.clone()).is_some();
        assert_eq!(subscribe(&root, 0, signals).is_some(), native);
    }

    #[test]
    fn busy_roots_do_not_reset_the_periodic_deadline() {
        let signals = Arc::new(Signals::new(2));
        let mut watcher = Watcher {
            signals: signals.clone(),
            subscriptions: vec![("one".into(), None), ("two".into(), None)],
            last_full: None,
        };
        let interval = Duration::from_secs(10);
        assert_eq!(watcher.next_batch(interval).len(), 2);
        let last = watcher.last_full;
        signals.push(0, false);
        signals.push(0, false);
        let partial = watcher.next_batch(interval);
        assert_eq!(
            partial,
            [Wake {
                root_id: "one".into(),
                gap: true
            }]
        );
        assert_eq!(watcher.last_full, last);
        signals.push(0, false);
        assert_eq!(watcher.next_batch(Duration::ZERO).len(), 2);
        assert_eq!(*signals.slots.lock().unwrap(), [None, None]);
    }

    #[test]
    fn ignored_paths_do_not_wake_scans_but_rename_destinations_do() {
        let (_temp, root) = root(Harness::Dsh);
        let signals = Signals::new(1);
        for name in [
            "save.tmp",
            ".chm-abc.tmp",
            "MEMORY.md",
            ".chm/ghost.md",
            "private/sub.md",
        ] {
            receive(
                &signals,
                0,
                &root,
                Ok(Event::new(EventKind::Any).add_path(root.path().join(name))),
            );
        }
        assert_eq!(*signals.slots.lock().unwrap(), [None]);
        let rename = Event::new(EventKind::Any)
            .add_path(root.path().join("save.tmp"))
            .add_path(root.path().join("topic.md"));
        receive(&signals, 0, &root, Ok(rename));
        assert_eq!(*signals.slots.lock().unwrap(), [Some(false)]);
        let (_temp, root) = self::root(Harness::Codex);
        assert!(relevant(
            &root,
            &root.path().join("rollout_summaries/entry.md")
        ));
        assert!(!relevant(&root, &root.path().join("other/entry.md")));
    }
}
