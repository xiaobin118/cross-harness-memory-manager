//! Opt-in directory inventory. Discovery never reads bodies or assigns a
//! project. Re-discover the selected directories before explicit enrollment.
use crate::{
    Error, Result, adapter, file_ops,
    model::{self, Access, Harness, RegisteredRoot},
    registry,
};
use serde::Serialize;
use std::{
    collections::{BTreeSet, HashSet},
    env, fs,
    path::{Component, Path, PathBuf},
};

#[derive(clap::Args)]
pub struct Locations {
    /// Discover guest sources for a Windows state directory, without Linux CHM.
    #[cfg(windows)]
    #[arg(long, value_name = "DISTRIBUTION")]
    wsl: Option<String>,
    /// Explicit Linux home for custom installations and isolated fixtures.
    #[cfg(windows)]
    #[arg(long, requires = "wsl", value_name = "LINUX_PATH")]
    wsl_home: Option<String>,
    /// Search these workspaces for DSH projects. Defaults to the current project only.
    #[arg(long, value_name = "DIR")]
    workspace: Vec<PathBuf>,
    /// Descend this many levels within each explicit workspace.
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(0..=8))]
    depth: u8,
    /// Additional Claude autoMemoryDirectory, without reading settings files.
    #[arg(long, value_name = "DIR")]
    claude_memory: Vec<PathBuf>,
}

#[derive(Serialize)]
pub struct Candidate {
    id: String,
    harness: Harness,
    path: PathBuf,
    origin: &'static str,
    access: &'static str,
    supported: usize,
    inventory_only: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<Entry>>,
}

#[derive(Serialize)]
struct Entry {
    path: PathBuf,
    access: &'static str,
}

#[derive(Default, Serialize)]
pub struct Inventory {
    candidates: Vec<Candidate>,
    warnings: BTreeSet<(&'static str, &'static str)>,
    truncated: bool,
}

// Bind approval to an existing directory, not just a reusable pathname.
// Editing a file in place or saving it via rename does not invalidate the ID.
fn token(root: &RegisteredRoot, origin: &str) -> Result<String> {
    let key = file_ops::identity(&adapter::open_root(root)?)?;
    model::identity(("candidate-v1", root.harness(), root.path(), origin, key))
}

impl Inventory {
    fn base(&mut self, var: &'static str, default: &str) -> Option<PathBuf> {
        let path = match env::var_os(var) {
            Some(value) => PathBuf::from(value),
            None => env::home_dir()?.join(default),
        };
        if path.is_absolute() {
            Some(path)
        } else {
            self.warnings.insert((var, "invalid-path"));
            None
        }
    }

    fn probe(&mut self, harness: Harness, path: PathBuf, origin: &'static str, files: bool) {
        if let Err(error) = self.inspect(harness, &path, origin, files) {
            // A broken project must not mask unrelated available candidates.
            self.warnings.insert((origin, error.code()));
        }
    }

    fn inspect(
        &mut self,
        harness: Harness,
        path: &Path,
        origin: &'static str,
        files: bool,
    ) -> Result<()> {
        if !model::check_components(path)? {
            if origin == "claude-custom" {
                self.warnings.insert((origin, "root-unavailable"));
            }
            return Ok(());
        }
        // No placeholder project or corresponding source IDs leave this call.
        let root = RegisteredRoot::new(harness, "inventory", path)?;
        // A custom Claude path must not reinterpret global profiles or a
        // protected Codex directory through a less restrictive adapter.
        for existing in &self.candidates {
            if existing.path == root.path() {
                return if existing.harness == harness {
                    Ok(())
                } else {
                    Err(Error::ScopeMismatch)
                };
            }
            if existing.harness == Harness::Codex
                && existing.path.join(adapter::CODEX_SUMMARIES) == root.path()
            {
                return Err(Error::ScopeMismatch);
            }
        }
        let id = token(&root, origin)?;
        let items = adapter::discover(&root)?;
        if token(&root, origin)? != id {
            return Err(Error::Unstable);
        }
        let access = match (harness, origin) {
            (Harness::Dsh, "dsh-global") => "inventory-only",
            (Harness::Codex, _) => "sealed",
            _ => "read-only",
        };
        let supported = items
            .iter()
            .filter(|item| access != "inventory-only" && item.access() == Access::ReadOnly)
            .count();
        self.candidates.push(Candidate {
            id,
            harness,
            path: root.path().to_owned(),
            origin,
            access,
            supported,
            inventory_only: items.len() - supported,
            files: files.then(|| {
                items
                    .iter()
                    .map(|item| Entry {
                        path: item.path().to_owned(),
                        access: if item.access() == Access::InventoryOnly {
                            "inventory-only"
                        } else {
                            access
                        },
                    })
                    .collect()
            }),
        });
        Ok(())
    }

    fn children(&mut self, dir: &Path, origin: &'static str, budget: &mut usize) -> Vec<PathBuf> {
        let mut children = Vec::new();
        let result = (|| -> Result<()> {
            if !model::check_components(dir)? {
                return Ok(());
            }
            for entry in fs::read_dir(dir)? {
                if *budget == 0 {
                    self.truncated = true;
                    break;
                }
                *budget -= 1;
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(_) => {
                        self.warnings.insert((origin, "io"));
                        continue;
                    }
                };
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if origin == "dsh-project"
                    && (name.starts_with('.')
                        || matches!(
                            name.as_ref(),
                            "node_modules" | "target" | "vendor" | "__pycache__"
                        ))
                {
                    continue;
                }
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => children.push(entry.path()),
                    Ok(kind) if kind.is_symlink() => {
                        self.warnings.insert((origin, "unsafe-path"));
                    }
                    Err(_) => {
                        self.warnings.insert((origin, "io"));
                    }
                    _ => {}
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            self.warnings.insert((origin, e.code()));
        }
        children.sort();
        children
    }

    fn projects(&mut self, path: &Path, depth: u8, budget: &mut usize, files: bool) {
        self.probe(Harness::Dsh, path.join(".dsh/memory"), "dsh-project", files);
        if depth > 0 {
            for child in self.children(path, "dsh-project", budget) {
                self.projects(&child, depth - 1, budget, files);
            }
        }
    }
}

impl Locations {
    pub fn discover(&self, files: bool) -> Result<Inventory> {
        let mut out = Inventory::default();
        #[cfg(windows)]
        if let Some(name) = &self.wsl {
            let guest = crate::wsl_sources::Guest::resolve(name, self.wsl_home.as_deref())?;
            let dirs = |paths: &[PathBuf]| {
                paths
                    .iter()
                    .map(|p| guest.resolve_path(p))
                    .collect::<Result<Vec<_>>>()
            };
            let mut workspaces = dirs(&self.workspace)?;
            if workspaces.is_empty() {
                workspaces.push(guest.home.clone());
            }
            return self.inventory(
                out,
                files,
                [
                    Some(guest.home.join(".dsh")),
                    Some(guest.home.join(".codex")),
                    Some(guest.home.join(".claude")),
                ],
                &workspaces,
                &dirs(&self.claude_memory)?,
            );
        }
        let dirs = [
            out.base("DSH_HOME", ".dsh"),
            out.base("CODEX_HOME", ".codex"),
            out.base("CLAUDE_CONFIG_DIR", ".claude"),
        ];
        self.inventory(out, files, dirs, &self.workspace, &self.claude_memory)
    }

    fn inventory(
        &self,
        mut out: Inventory,
        files: bool,
        [dsh, codex, claude]: [Option<PathBuf>; 3],
        workspaces: &[PathBuf],
        custom: &[PathBuf],
    ) -> Result<Inventory> {
        if let Some(dir) = dsh {
            out.probe(Harness::Dsh, dir.join("memory"), "dsh-global", files);
        }
        if let Some(dir) = codex {
            out.probe(Harness::Codex, dir.join("memories"), "codex-home", files);
        }
        const MAX_ENTRIES: usize = 4096;
        if let Some(dir) = claude {
            let mut budget = MAX_ENTRIES;
            for project in out.children(&dir.join("projects"), "claude-project", &mut budget) {
                out.probe(
                    Harness::Claude,
                    project.join("memory"),
                    "claude-project",
                    files,
                );
            }
        }
        for dir in custom {
            out.probe(Harness::Claude, dir.clone(), "claude-custom", files);
        }
        let mut budget = MAX_ENTRIES;
        if workspaces.is_empty() {
            out.projects(&env::current_dir()?, 0, &mut budget, files);
        } else {
            for dir in workspaces {
                match model::check_components(dir) {
                    Ok(true) if dir.is_dir() => out.projects(dir, self.depth, &mut budget, files),
                    Ok(_) => {
                        out.warnings.insert(("workspace", "root-unavailable"));
                    }
                    Err(e) => {
                        out.warnings.insert(("workspace", e.code()));
                    }
                }
            }
        }
        out.candidates.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    /// Recompute every ID and validate the entire selection before persisting
    /// any registration. Empty selection means refresh existing approvals only.
    pub fn enroll(
        &self,
        state: &Path,
        project: &str,
        accepted: &[String],
        key_stdin: bool,
    ) -> Result<()> {
        if project.trim().is_empty() {
            return Err(Error::InvalidInput);
        }
        let state = state_path(state)?;
        let existing = registry::list(&state)?.roots;
        if existing.iter().any(|r| state.starts_with(r.path())) {
            return Err(Error::InvalidInput);
        }
        if accepted.is_empty() {
            if existing.iter().any(|r| r.project() == project) {
                return Ok(());
            }
            return Err(Error::RootUnavailable);
        }
        let inventory = self.discover(false)?;
        let mut roots = vec![];
        let mut seen = HashSet::new();
        for id in accepted {
            if !seen.insert(id) {
                return Err(Error::InvalidInput);
            }
            let candidate = inventory
                .candidates
                .iter()
                .find(|c| c.id == *id)
                .ok_or(Error::StaleVersion)?;
            if candidate.access == "inventory-only" {
                return Err(Error::InventoryOnly);
            }
            let root = RegisteredRoot::new(candidate.harness, project, &candidate.path)?;
            if token(&root, candidate.origin)? != *id {
                return Err(Error::StaleVersion);
            }
            roots.push(root);
        }
        if inventory
            .candidates
            .iter()
            .any(|c| state.starts_with(&c.path))
            || roots.iter().any(|r| r.path().starts_with(&state))
        {
            return Err(Error::InvalidInput);
        }
        if !key_stdin
            && roots.iter().any(|r| r.harness() == Harness::Codex)
            && !state.join("key-id").try_exists()?
        {
            return Err(Error::KeyUnavailable);
        }
        registry::enroll(&state, &roots)
    }
}

// Canonicalize even when the state directory has not been created. On
// Windows the caller may have used different casing for an existing parent.
fn state_path(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    for ancestor in path.ancestors() {
        if model::check_components(ancestor)? {
            let tail = path.strip_prefix(ancestor).map_err(|_| Error::UnsafePath)?;
            if tail.components().any(|c| c == Component::ParentDir) {
                return Err(Error::UnsafePath);
            }
            return Ok(dunce::canonicalize(ancestor)?.join(tail));
        }
    }
    Err(Error::UnsafePath)
}
