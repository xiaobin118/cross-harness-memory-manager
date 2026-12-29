use std::path::Path;

pub(super) const SUMMARIES: &str = "rollout_summaries";

pub(super) fn is_artifact(path: &Path) -> bool {
    matches!(
        path.to_str(),
        Some("MEMORY.md" | "raw_memories.md" | "memory_summary.md")
    ) || (path.parent() == Some(Path::new(SUMMARIES))
        && path.extension().is_some_and(|ext| ext == "md"))
}
