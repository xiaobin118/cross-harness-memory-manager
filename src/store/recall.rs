//! A trusted per-state routing table. Neither a repository nor a model may
//! supply a project or broaden an approved global revision at query time.
mod catalog;
mod layered;
use super::{ContextItem, ContextPolicy, Store, load_status::Policy, query::SearchMode};
use crate::domain::{
    Plan,
    routing::{Card, Lookup, valid},
};
use crate::{
    Error, Result, keys::SystemKeys, model::check_components, registry::SCHEMA_VERSION,
    vault::Vault,
};
pub use catalog::CatalogEntry;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Routes {
    schema_version: u32,
    projects: Vec<Mapping>,
    #[serde(default)]
    global: Vec<Grant>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    codex_cards: Vec<Card>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    profile_grants: Vec<ProfileGrant>,
    #[serde(default)]
    pub(super) curation: Vec<Policy>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Mapping {
    cwd: PathBuf,
    project: String,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Grant {
    project: String,
    memory_id: String,
    version: u64,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct ProfileGrant {
    pin: Grant,
    target: String,
    digest: String,
}

impl ProfileGrant {
    fn matches(&self, card: &Card, target: &str) -> bool {
        self.pin.project == card.project
            && self.target == target
            && self.pin.memory_id == card.memory_id
            && self.pin.version == card.version
    }

    fn fingerprint(card: &Card, target: &str, item: &ContextItem) -> Result<String> {
        crate::model::identity((
            "profile-v1",
            card,
            target,
            &item.source_id,
            &item.binding_snapshot,
        ))
    }
}

impl Routes {
    pub(super) fn for_edit(state: &Path, project: &str) -> Result<(Self, String)> {
        let exists = check_components(&state.join("recall.json"))?;
        let routes = if exists {
            Self::load(state)?
        } else {
            Self {
                schema_version: SCHEMA_VERSION,
                projects: vec![],
                global: vec![],
                codex_cards: vec![],
                profile_grants: vec![],
                curation: vec![],
            }
        };
        let token = crate::model::identity((project, exists, &routes))?;
        Ok((routes, token))
    }

    pub(super) fn mapped(&self, project: &str) -> bool {
        self.projects
            .iter()
            .any(|mapping| mapping.project == project)
    }

    // Called under the exclusive registry lock. Never change a mapping or grant.
    pub(super) fn save(&self, state: &Path, project: &str, expected: &str) -> Result<()> {
        let bytes = self.encoded()?;
        let mut tmp = tempfile::NamedTempFile::new_in(state)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        if Self::for_edit(state, project)?.1 != expected {
            return Err(Error::PolicyChanged);
        }
        tmp.persist(state.join("recall.json"))
            .map_err(|e| e.error)?;
        Ok(())
    }

    fn encoded(&self) -> Result<Vec<u8>> {
        let mut bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() > 65536 {
            bytes = serde_json::to_vec(self)?;
        }
        if bytes.len() > 65536 {
            return Err(Error::InvalidInput);
        }
        Ok(bytes)
    }

    pub(super) fn load(state: &Path) -> Result<Self> {
        let file = state.join("recall.json");
        if !check_components(&file)? || !file.is_file() {
            return Err(Error::RootUnavailable);
        }
        let mut buf = Vec::new();
        File::open(file)?.take(65537).read_to_end(&mut buf)?;
        if buf.len() > 65536 {
            return Err(Error::InvalidInput);
        }
        let config: Self = serde_json::from_slice(&buf)?;
        let mut granted = HashSet::new();
        let mut owners = HashSet::new();
        let mut seen = HashSet::new();
        if config.profile_grants.len() > 256
            || config.profile_grants.iter().any(|g| {
                g.target.trim().is_empty()
                    || g.target == g.pin.project
                    || g.pin.project.trim().is_empty()
                    || g.pin.version == 0
                    || g.pin.memory_id.is_empty()
                    || g.digest.len() != 64
                    || !seen.insert((&g.pin.memory_id, &g.target))
            })
            || !valid(&config.codex_cards)
            || config.schema_version != SCHEMA_VERSION
            || config
                .curation
                .iter()
                .any(|rule| !rule.valid() || !owners.insert(&rule.project))
            || config.global.len() > 64
            || config.global.iter().any(|g| {
                g.project.trim().is_empty()
                    || g.version == 0
                    || g.memory_id.is_empty()
                    || !granted.insert(&g.memory_id)
            })
        {
            return Err(Error::InvalidInput);
        }
        Ok(config)
    }

    pub(super) fn profile_owner(&self, target: &str, id: &str, version: u64) -> Option<&str> {
        self.profile_grants
            .iter()
            .find(|g| {
                g.target == target
                    && g.pin.memory_id == id
                    && g.pin.version == version
                    && self.codex_cards.iter().any(|c| g.matches(c, target))
            })
            .map(|g| g.pin.project.as_str())
    }

    pub(super) fn granted_owner(&self, id: &str, version: u64) -> Option<&str> {
        self.global
            .iter()
            .find(|g| g.memory_id == id && g.version == version)
            .map(|g| g.project.as_str())
    }

    pub(super) fn resolve(&self, cwd: &Path) -> std::result::Result<&str, &'static str> {
        if !cwd.is_dir() || !check_components(cwd).unwrap_or(false) {
            return Err("unmapped");
        }
        let cwd = dunce::canonicalize(cwd).map_err(|_| "unmapped")?;
        let mut matched = None;
        let mut seen = HashSet::new();
        for route in &self.projects {
            if !route.cwd.is_absolute()
                || route.project.trim().is_empty()
                || route
                    .cwd
                    .components()
                    .any(|c| c == std::path::Component::ParentDir)
            {
                return Err("invalid-config");
            }
            // An offline unrelated workspace must not break a live one.
            if !check_components(&route.cwd).map_err(|_| "invalid-config")? {
                continue;
            }
            let dir = dunce::canonicalize(&route.cwd).map_err(|_| "invalid-config")?;
            if !seen.insert(dir.clone()) {
                return Err("ambiguous");
            }
            let depth = dir.components().count();
            if cwd.starts_with(&dir) && matched.is_none_or(|(best, _)| best < depth) {
                matched = Some((depth, route.project.as_str()));
            }
        }
        matched.map(|(_, project)| project).ok_or("unmapped")
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum Item {
    Hint(layered::Hint),
    Full {
        scope: &'static str,
        #[serde(flatten)]
        item: ContextItem,
    },
}

#[derive(Serialize)]
pub(crate) struct Report {
    schema_version: u32,
    status: &'static str,
    items: Vec<Item>,
    warnings: BTreeSet<&'static str>,
    truncated: bool,
}

impl Report {
    pub(crate) fn empty(status: &'static str) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            status,
            items: vec![],
            warnings: BTreeSet::new(),
            truncated: false,
        }
    }

    // Charge the serialized envelope (including escaping, scope and newline).
    // Never send a partial body or a mismatched ID. Drop only a suffix.
    pub(crate) fn render(mut self, max_bytes: usize) -> Result<Vec<u8>> {
        loop {
            let mut json = serde_json::to_vec(&self)?;
            json.push(b'\n');
            if json.len() <= max_bytes {
                return Ok(json);
            }
            if self.items.pop().is_none() {
                return Err(Error::InvalidInput);
            }
            self.truncated = true;
            if self.items.is_empty() {
                self.status = "budget-exceeded";
            }
        }
    }
}

impl<'a, K> Store<'a, K> {
    /// Both recall and annotation review operate only on an existing current
    /// database. Editing a card changes the routing file, never SQLite.
    pub fn open_for_cards(path: &Path, vault: &'a Vault<K>) -> Result<Self> {
        Self::open_existing(path, vault, OpenFlags::SQLITE_OPEN_READ_ONLY)
    }

    pub(super) fn open_existing(
        path: &Path,
        vault: &'a Vault<K>,
        flags: OpenFlags,
    ) -> Result<Self> {
        if !check_components(path)? || !path.is_file() {
            return Err(Error::RootUnavailable);
        }
        let db = Connection::open_with_flags(dunce::canonicalize(path)?, flags)?;
        db.busy_timeout(Duration::from_millis(250))?;
        if db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?
            != super::DATABASE_VERSION
        {
            return Err(Error::DatabaseIncompatible);
        }
        Ok(Self { db, vault })
    }
}

pub(super) fn existing_lock(state: &Path, name: &str) -> Result<File> {
    let path = state.join(name);
    if !check_components(&path)? || !path.is_file() {
        return Err(Error::RootUnavailable);
    }
    Ok(File::open(path)?)
}

pub(crate) fn collect<'a>(
    state: &Path,
    cwd: &Path,
    decide: impl FnOnce() -> Option<Plan<'a>>,
    max_items: usize,
    max_bytes: usize,
) -> Result<Report> {
    if !state.is_absolute() {
        return Ok(Report::empty("invalid-config"));
    }
    let config = Routes::load(state)?;
    let project = match config.resolve(cwd) {
        Ok(project) => project,
        Err(status) => return Ok(Report::empty(status)),
    };
    // Resolve a turn once, before any per-owner work. An opt-out should
    // not inspect grants, source snapshots or curation history.
    let Some(plan) = decide() else {
        return Ok(Report::empty("no-match"));
    };
    // Use existing files only. Even a missing or older library must not be
    // initialized or migrated by a session-start hook. Fail fast on contention.
    let registry_lock = existing_lock(state, "roots.lock")?;
    registry_lock
        .try_lock_shared()
        .map_err(|_| Error::Unstable)?;
    let capture_lock = existing_lock(state, "ingress.lock")?;
    capture_lock
        .try_lock_shared()
        .map_err(|_| Error::Unstable)?;
    let vault = Vault::unconfigured(state.join("vault"), SystemKeys);
    let store = Store::open_for_cards(&state.join("memory.sqlite3"), &vault)?;
    let mut shared: BTreeMap<&str, Vec<&Grant>> = BTreeMap::new();
    let mut report = Report::empty("no-match");
    // Check pins before searching. Whether an unapproved revision contains a
    // query term must not affect warnings, ranking or the result budget.
    let mut head = store
        .db
        .prepare("SELECT MAX(version) FROM revisions WHERE memory_id=?1 AND scope=?2")?;
    // Hint-only grants never enter full search or ticket expansion.
    let profile = matches!(plan, Plan::Layered(Lookup::Profile { .. }));
    let extra = config
        .profile_grants
        .iter()
        .filter(|g| profile && g.target == project)
        .map(|g| &g.pin);
    for grant in config.global.iter().chain(extra) {
        if grant.project == project {
            continue;
        }
        let version: Option<u64> = head.query_row(
            [
                &grant.memory_id,
                &crate::model::project_scope(&grant.project),
            ],
            |row| row.get(0),
        )?;
        if version == Some(grant.version) {
            shared.entry(&grant.project).or_default().push(grant);
        } else if matches!(plan, Plan::Full(_)) {
            report.warnings.insert("stale-version");
        }
    }
    let sources = std::iter::once((project, Vec::new())).chain(shared);
    for (owner, grants) in sources {
        let global = owner != project;
        // Apply the owner's inactivity window before LIMIT and phrase fallback.
        // A pin can never create or upgrade a cross-project grant.
        let rule = config.curation.iter().find(|rule| rule.project == owner);
        let curated = if let Some(rule) = rule {
            let ids = grants.iter().map(|g| g.memory_id.as_str()).collect();
            Some(store.curate_locked(owner, rule, global.then_some(&ids))?)
        } else {
            None
        };
        let pins: Vec<_> = match &curated {
            Some(report) => report
                .items
                .iter()
                .filter(|i| {
                    !i.dormant
                        && (!global
                            || grants
                                .iter()
                                .any(|g| g.memory_id == i.memory_id && g.version == i.version))
                })
                .map(|i| (i.memory_id.as_str(), i.version, i.importance))
                .collect(),
            None => grants
                .iter()
                .map(|g| (g.memory_id.as_str(), g.version, 0))
                .collect(),
        };
        let query = match plan {
            Plan::Full(query) => query,
            Plan::Layered(lookup) => {
                let approved = (global || curated.is_some()).then_some(pins.as_slice());
                layered::route(
                    &store,
                    &mut report,
                    &config,
                    layered::Route {
                        cards: &config.codex_cards,
                        project,
                        owner,
                        cwd,
                        approved,
                        lookup,
                        max_items,
                    },
                )?;
                if report.truncated
                    || (matches!(lookup, Lookup::Expand(_)) && !report.items.is_empty())
                {
                    break;
                }
                continue;
            }
        };
        let search = |mode| {
            store.search_locked(
                owner,
                query,
                (global || curated.is_some()).then_some(pins.as_slice()),
                max_items as i64 + 1,
                mode,
            )
        };
        let mut hits = search(SearchMode::RecallPhrase)?;
        if hits.is_empty() {
            hits = search(SearchMode::RecallTerms)?;
        }
        for hit in hits {
            if global
                && !grants
                    .iter()
                    .any(|g| g.memory_id == hit.memory_id && g.version == hit.version)
            {
                report.warnings.insert("stale-version");
                continue;
            }
            if report.items.len() == max_items {
                report.truncated = true;
                break;
            }
            let policy = ContextPolicy {
                versions: &[hit.version],
                bindings: &[],
                require_clean: true,
            };
            let pack = store.context_locked(owner, &[hit.memory_id], policy, || {})?;
            if let Some(item) = pack.items.into_iter().next() {
                if item.body.len() > max_bytes {
                    report.truncated = true;
                    break;
                }
                report.items.push(Item::Full {
                    scope: if global { "global" } else { "project" },
                    item,
                });
            } else {
                // Never include other projects' paths, project labels, blocked
                // IDs or snippets in a hook response.
                report.warnings.insert("restricted");
            }
        }
        if report.truncated {
            break;
        }
    }
    // A user may revoke a grant or remap the workspace during a lookup.
    if config != Routes::load(state)? || config.resolve(cwd) != Ok(project) {
        return Ok(Report::empty("unavailable"));
    }
    report.status = if !report.items.is_empty() {
        "ok"
    } else if report.truncated {
        "budget-exceeded"
    } else {
        report.warnings.first().copied().unwrap_or("no-match")
    };
    Ok(report)
}
