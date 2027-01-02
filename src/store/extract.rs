//! Explicit publication of a closed vocabulary, never declassification of a
//! snapshot. No source words, frontmatter, filename or free text are copied.
use super::{Store, diagnose, recall::existing_lock};
use crate::{
    Error, Result, adapter, collector, file_ops,
    keys::KeyProvider,
    model::{Harness, identity, project_scope},
    registry,
    vault::has_sensitive_marker,
};
use serde::Serialize;
use std::{collections::HashSet, io};
use zeroize::Zeroizing;

#[derive(Serialize)]
pub struct Selection<'a> {
    pub project: &'a str,
    pub memory: &'a str,
    pub version: u64,
    pub target: &'a str,
    pub line: Option<usize>,
}

#[derive(Serialize)]
struct Candidate {
    line: usize,
    preview: &'static str,
}

#[derive(Serialize)]
pub struct Extraction {
    source_id: String,
    memory_id: String,
    version: u64,
    target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    candidates: Option<Vec<Candidate>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    topic: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    token: Option<String>,
    published: bool,
}

// Only positive whole-line matches. Substrings could invert a negation or
// truncate an exception. A new supported phrase requires a reviewed template.
fn template(line: &str) -> Option<&'static str> {
    let line = line.trim().trim_start_matches('\u{feff}');
    if line.len() > 256 || has_sensitive_marker(line.as_bytes()) {
        return None;
    }
    let line = ["- ", "* ", "+ "]
        .iter()
        .find_map(|p| line.strip_prefix(p))
        .unwrap_or(line);
    let line = line.trim().trim_end_matches(['.', '。']).trim_end();
    let normalized = Zeroizing::new(line.to_ascii_lowercase());
    let phrase = [
        "user preference: ",
        "preference: ",
        "用户偏好：",
        "用户偏好: ",
        "the user prefers to ",
        "user prefers to ",
    ]
    .iter()
    .find_map(|p| normalized.strip_prefix(p))
    .unwrap_or(&normalized);
    Some(match phrase {
        "use pnpm" | "use `pnpm`" | "prefer pnpm" | "使用 pnpm" | "优先使用 pnpm" => {
            "Package manager preference: pnpm.\n"
        }
        "use npm" | "use `npm`" | "prefer npm" | "使用 npm" => {
            "Package manager preference: npm.\n"
        }
        "use yarn" | "use `yarn`" | "prefer yarn" | "使用 yarn" => {
            "Package manager preference: yarn.\n"
        }
        "prefer concise responses"
        | "user prefers concise responses"
        | "the user prefers concise responses"
        | "简洁回答"
        | "回答简洁" => "Response preference: concise.\n",
        "reply in chinese" | "respond in chinese" | "使用中文回答" | "用中文回复"
        | "使用中文回复" => "Response language preference: Chinese (中文).\n",
        "reply in english" | "respond in english" | "使用英文回答" | "用英文回复" => {
            "Response language preference: English.\n"
        }
        "run pytest before committing" | "run `pytest` before committing" | "提交前运行 pytest" => {
            "Project convention: pytest before commits.\n"
        }
        "run tests before committing" | "提交前运行测试" => {
            "Project convention: tests before commits.\n"
        }
        _ => return None,
    })
}

impl<K: KeyProvider> Store<'_, K> {
    pub fn extract_codex(
        &self,
        selection: Selection<'_>,
        apply: Option<&str>,
    ) -> Result<Extraction> {
        let Selection {
            project,
            memory,
            version,
            target,
            line,
        } = selection;
        if memory.len() != 32
            || !memory.bytes().all(|b| b.is_ascii_hexdigit())
            || version == 0
            || line == Some(0)
            || line.is_none() && apply.is_some()
        {
            return Err(Error::InvalidInput);
        }
        let state = diagnose::state(&self.db)?;
        let registry_guard = existing_lock(state, "roots.lock")?;
        registry_guard.lock_shared()?;
        let ingress = existing_lock(state, "ingress.lock")?;
        ingress.lock_shared()?;
        let roots = registry::list(state)?.roots;
        let dest = roots
            .iter()
            .find(|r| r.id() == target && r.project() == project && r.harness() == Harness::Dsh)
            .ok_or(Error::ScopeMismatch)?;
        if roots.iter().any(|r| {
            state.starts_with(r.path())
                || (r.id() != target
                    && (dest.path().starts_with(r.path()) || r.path().starts_with(dest.path())))
        }) || dest.path().starts_with(state)
        {
            return Err(Error::ScopeMismatch);
        }
        #[cfg(windows)]
        if !matches!(crate::wsl_path::selection(dest.path()), Ok(None)) {
            return Err(Error::ProjectionDenied);
        }
        let scope = project_scope(project);
        let tx = self.db.unchecked_transaction()?;
        let check = diagnose::assessments(&tx, &scope, Some(&HashSet::from([memory])), false)?
            .pop()
            .ok_or(Error::Missing)?;
        if check.report.version != version {
            return Err(Error::StaleVersion);
        }
        if check.report.reasons != ["restricted"]
            || check.body.indexable().is_some()
            || check.roots.len() != 1
        {
            return Err(Error::ProjectionDenied);
        }
        let source_id = check.origin_source.ok_or(Error::ScopeMismatch)?;
        let root = roots
            .iter()
            .find(|r| {
                r.harness() == Harness::Codex
                    && r.project() == project
                    && check.roots.get(&source_id).is_some_and(|id| id == r.id())
            })
            .ok_or(Error::ScopeMismatch)?;
        if !collector::read_health(state)?
            .get(root.id())
            .is_some_and(|h| h.clean())
        {
            return Err(Error::CaptureNotClean);
        }
        let sealed = self.vault.snapshot(&check.body)?;
        let bytes = Zeroizing::new(sealed.bytes);
        if sealed.source_id.as_str() != source_id || sealed.evidence.root_id != root.id() {
            return Err(Error::ScopeMismatch);
        }
        let descriptor = adapter::discover(root)?
            .into_iter()
            .find(|d| d.source_id() == &sealed.source_id)
            .ok_or(Error::StaleVersion)?;
        let current = adapter::read(&descriptor)?;
        let live = Zeroizing::new(current.bytes);
        if current.must_seal || current.evidence != sealed.evidence || *live != *bytes {
            return Err(Error::StaleVersion);
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| Error::InvalidInput)?;
        let mut result = Extraction {
            source_id,
            memory_id: memory.to_owned(),
            version,
            target: target.to_owned(),
            line,
            candidates: None,
            preview: None,
            topic: None,
            token: None,
            published: false,
        };
        let Some(line) = line else {
            result.candidates = Some(
                text.lines()
                    .enumerate()
                    .filter_map(|(i, s)| {
                        template(s).map(|preview| Candidate {
                            line: i + 1,
                            preview,
                        })
                    })
                    .take(100)
                    .collect(),
            );
            return Ok(result);
        };
        let preview = text
            .lines()
            .nth(line - 1)
            .and_then(template)
            .ok_or(Error::ProjectionDenied)?;
        let topic = format!("chm-codex-{memory}-v{version}-l{line}.md");
        let dir = adapter::open_root(dest)?;
        match dir.symlink_metadata(&topic) {
            Ok(_) => return Err(Error::StaleVersion),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let parent = file_ops::identity(&dir)?;
        let token = identity((
            "codex-template-v1",
            &selection,
            &result.source_id,
            &check.body,
            &parent,
            &topic,
            preview,
        ))?;
        if let Some(approved) = apply {
            if approved != token {
                return Err(Error::PolicyChanged);
            }
            file_ops::create_topic(dest, &parent, &topic, preview.as_bytes())?;
            result.published = true;
        } else {
            result.token = Some(token)
        }
        result.preview = Some(preview);
        result.topic = Some(topic);
        Ok(result)
    }
}
