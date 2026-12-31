//! Use the same reviewed, embedded script for local and WSL libraries. Never take
//! executable names, model paths or Python source from the renderer or a project.
use chm::{Error, Result};
use serde_json::{Value, json};
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn location(key: &str, suffix: &str) -> Option<PathBuf> {
    let path = match env::var_os(key) {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(env::var_os(if cfg!(windows) {
            "USERPROFILE"
        } else {
            "HOME"
        })?)
        .join(".chm-tools")
        .join(suffix),
    };
    path.is_absolute().then_some(path)
}

fn python() -> Option<PathBuf> {
    location(
        "CHM_CURATION_PYTHON",
        if cfg!(windows) {
            "venv/Scripts/python.exe"
        } else {
            "venv/bin/python"
        },
    )
    .filter(|p| p.is_file())
}

fn model() -> Option<PathBuf> {
    location("CHM_CURATION_MODEL", "model").filter(|p| p.join("model_optimized.onnx").is_file())
}

pub fn engines() -> Value {
    let ready = python().is_some();
    json!({"lexical":ready, "semantic":ready && model().is_some()})
}

pub fn run(state: &Path, project: &str, items: &[String], semantic: bool) -> Result<Value> {
    if !(1..=64).contains(&items.len()) || items.iter().any(|v| v.len() > 100 || !v.contains('@')) {
        return Err(Error::InvalidInput);
    }
    let mut cmd = Command::new(python().ok_or(Error::AnalysisUnavailable)?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.args([
        "-I",
        "-B",
        "-c",
        include_str!("../scripts/curation/curate.py"),
        "--chm",
    ])
    .arg(env::current_exe()?)
    .arg("--state-dir")
    .arg(state)
    .arg(format!("--project={project}"))
    .stdin(Stdio::null());
    for item in items {
        cmd.arg(format!("--item={item}"));
    }
    if semantic {
        cmd.arg("--model-dir")
            .arg(model().ok_or(Error::AnalysisUnavailable)?);
    }
    let out = cmd.output().map_err(|_| Error::AnalysisUnavailable)?;
    if !out.status.success() {
        return Err(Error::AnalysisUnavailable);
    }
    let report: Value =
        serde_json::from_slice(&out.stdout).map_err(|_| Error::AnalysisUnavailable)?;
    let mode = if semantic { "semantic" } else { "lexical" };
    if report["schema_version"] != 1
        || report["mode"] != mode
        || !report["pairs"].is_array()
        || !report["items"].as_array().is_some_and(|rows| {
            rows.len() == items.len()
                && rows.iter().zip(items).all(|(row, key)| {
                    row.get("body").is_none()
                        && row["memory_id"]
                            .as_str()
                            .is_some_and(|id| format!("{id}@{}", row["version"]) == *key)
                })
        })
    {
        return Err(Error::AnalysisUnavailable);
    }
    Ok(report)
}
