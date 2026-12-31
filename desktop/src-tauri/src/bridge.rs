use serde::Deserialize;
use serde_json::Value;
#[cfg(windows)]
#[path = "../../../src/wsl_path.rs"]
mod wsl_path;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// Only the native picker supplies a directory. Retain the last successfully
/// previewed projection so apply cannot be used to commit other plans/merges.
pub struct Library {
    pub dir: PathBuf,
    pub cli: PathBuf,
    pub preview: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    id: String,
    version: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WslLocation {
    distribution: String,
    workspace: String,
    home: String,
    claude: String,
}

impl WslLocation {
    fn append(&self, args: &mut Vec<String>) -> Result<(), String> {
        if self.distribution.is_empty() || self.distribution.starts_with('-') {
            return Err("wsl-invalid-path".into());
        }
        args.push(format!("--wsl={}", self.distribution));
        for (name, value) in [
            ("workspace", &self.workspace),
            ("wsl-home", &self.home),
            ("claude-memory", &self.claude),
        ] {
            if !value.is_empty() {
                args.push(format!("--{name}={value}"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Basic,
    Lexical,
    Semantic,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Request {
    Roots {
        #[serde(default)]
        summary: bool,
    },
    WslList {},
    WslDiscover {
        location: WslLocation,
    },
    InitSystemKey {},
    WslEnroll {
        location: WslLocation,
        project: String,
        accept: Vec<String>,
    },
    Health {
        project: String,
    },
    Scan {
        project: String,
    },
    Search {
        project: String,
        query: String,
    },
    Status {
        project: String,
        #[serde(default)]
        names: bool,
    },
    Activity {
        project: String,
    },
    Evidence {
        project: String,
    },
    Diagnose {
        project: String,
    },
    Curate {
        project: String,
    },
    Policy {
        project: String,
        expected: String,
        edit: String,
    },
    Analyze {
        project: String,
        items: Vec<Selection>,
        engine: Engine,
    },
    Context {
        project: String,
        id: String,
        version: u64,
    },
    Conflicts {},
    Review {
        id: String,
    },
    Resolve {
        id: String,
        token: String,
        source: Option<String>,
    },
    Bind {
        id: String,
        root: String,
    },
    Plan {
        id: String,
    },
    Diff {
        id: String,
    },
    DiscardPreview {
        id: String,
    },
    Apply {
        id: String,
    },
    Undo {
        id: String,
    },
    Audit {},
}

impl Request {
    fn args(&self) -> Result<Vec<String>, String> {
        use Request::*;
        // Identifiers are positional, never additional options or ID lists.
        fn ident(value: &str) -> Result<String, String> {
            if value.is_empty() || value.starts_with('-') || value.contains([',', '\0']) {
                return Err("invalid-input".into());
            }
            Ok(value.into())
        }
        let scope = |s: &str| format!("--project={s}");
        Ok(match self {
            Roots { summary } => {
                let mut args = vec!["root".into(), "list".into()];
                if *summary {
                    args.push("--empty-projects".into());
                }
                args
            }
            WslList {} => vec!["wsl-list".into()],
            InitSystemKey {} => vec!["init-system-key".into()],
            WslDiscover { location } => {
                let mut args = vec!["discover".into()];
                location.append(&mut args)?;
                args
            }
            WslEnroll {
                location,
                project,
                accept,
            } => {
                if project.trim().is_empty()
                    || !(1..=64).contains(&accept.len())
                    || accept
                        .iter()
                        .any(|id| id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    return Err("invalid-input".into());
                }
                let mut args = vec!["agent".into(), "manage".into(), scope(project)];
                location.append(&mut args)?;
                args.extend(accept.iter().map(|id| format!("--accept={id}")));
                args
            }
            Health { project } => vec!["root".into(), "status".into(), scope(project)],
            Scan { project } => vec!["scan".into(), scope(project)],
            Search { project, query } => {
                vec!["search".into(), scope(project), "--".into(), query.clone()]
            }
            Status { project, names } => {
                let mut args = vec!["load-status".into(), scope(project)];
                if *names {
                    args.push("--file-names".into());
                }
                args
            }
            Activity { project } => vec!["activity".into(), "list".into(), scope(project)],
            Evidence { project } => vec!["evidence".into(), "list".into(), scope(project)],
            Diagnose { project } => vec!["diagnose".into(), scope(project)],
            Curate { project } => vec!["agent".into(), "curate".into(), scope(project)],
            Policy {
                project,
                expected,
                edit,
            } => vec![
                "agent".into(),
                "policy".into(),
                scope(project),
                format!("--expected={expected}"),
                format!("--edit={edit}"),
            ],
            Analyze {
                project,
                items,
                engine,
            } => {
                if !(1..=64).contains(&items.len())
                    || items.iter().any(|v| {
                        v.version == 0
                            || v.id.len() > 64
                            || !v.id.bytes().all(|c| c.is_ascii_hexdigit())
                            || v.id.is_empty()
                    })
                {
                    return Err("invalid-input".into());
                }
                match engine {
                    Engine::Basic => vec![
                        "context".into(),
                        scope(project),
                        "--require-clean".into(),
                        "--max-items=64".into(),
                        "--max-bytes=262144".into(),
                        format!(
                            "--ids={}",
                            items
                                .iter()
                                .map(|v| v.id.as_str())
                                .collect::<Vec<_>>()
                                .join(",")
                        ),
                        format!(
                            "--expect-version={}",
                            items
                                .iter()
                                .map(|v| v.version.to_string())
                                .collect::<Vec<_>>()
                                .join(",")
                        ),
                    ],
                    Engine::Lexical | Engine::Semantic => {
                        let mut args = vec!["agent".into(), "analyze".into(), scope(project)];
                        if matches!(engine, Engine::Semantic) {
                            args.push("--semantic".into());
                        }
                        args.extend(
                            items
                                .iter()
                                .map(|v| format!("--item={}@{}", v.id, v.version)),
                        );
                        args
                    }
                }
            }
            Context {
                project,
                id,
                version,
            } => vec![
                "context".into(),
                scope(project),
                format!("--ids={}", ident(id)?),
                format!("--expect-version={version}"),
            ],
            Conflicts {} => vec!["conflicts".into(), "list".into()],
            Review { id } => vec!["conflicts".into(), "show".into(), ident(id)?],
            Resolve { id, token, source } => {
                let mut args = vec![
                    "conflicts".into(),
                    "resolve".into(),
                    ident(id)?,
                    format!("--expected={token}"),
                ];
                if let Some(source) = source {
                    args.extend(["--take=source".into(), format!("--source={source}")]);
                } else {
                    args.push("--take=central".into());
                }
                args
            }
            Bind { id, root } => vec![
                "projection".into(),
                "bind".into(),
                ident(id)?,
                format!("--root={root}"),
                "--path=shared.md".into(),
            ],
            Plan { id } => vec!["projection".into(), "plan".into(), ident(id)?],
            Diff { id } => vec!["projection".into(), "diff".into(), ident(id)?],
            DiscardPreview { .. } => return Err("invalid-input".into()),
            Apply { id } => vec!["apply".into(), ident(id)?, "--require-exportable".into()],
            Undo { id } => vec!["undo".into(), ident(id)?],
            Audit {} => vec!["audit".into()],
        })
    }
}

pub fn target(dir: &Path) -> Result<Option<(String, String)>, String> {
    #[cfg(windows)]
    if let Some(guest) = wsl_path::selection(dir)? {
        return Ok(Some(guest));
    }
    if !dir.is_dir() {
        return Err("library-changed".into());
    }
    Ok(None)
}

impl Library {
    pub fn run(&mut self, dir: &Path, request: Request) -> Result<Value, String> {
        if dir != self.dir {
            return Err("library-changed".into());
        }
        if let Request::DiscardPreview { id } = &request {
            if self.preview.as_ref() == Some(id) {
                self.preview = None;
            }
            return Ok(Value::Null);
        }
        let guest = target(&self.dir)?;
        if (guest.is_some() || !cfg!(windows))
            && matches!(
                request,
                Request::WslList {}
                    | Request::WslDiscover { .. }
                    | Request::WslEnroll { .. }
                    | Request::InitSystemKey {}
            )
        {
            return Err("windows-library-required".into());
        }
        if let Request::Apply { id } = &request
            && self.preview.take().as_ref() != Some(id)
        {
            return Err("preview-required".into());
        }
        if matches!(
            request,
            Request::Diff { .. }
                | Request::Policy { .. }
                | Request::Scan { .. }
                | Request::WslEnroll { .. }
                | Request::InitSystemKey {}
                | Request::Resolve { .. }
                | Request::Bind { .. }
                | Request::Plan { .. }
                | Request::Undo { .. }
        ) {
            self.preview = None;
        }
        let mut command = Command::new(&self.cli);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        if let Some((distribution, state)) = &guest {
            command.args([
                "wsl",
                "--distribution",
                distribution,
                "--",
                "--require-existing-state",
                "--state-dir",
                state,
            ]);
        } else {
            command.arg("--state-dir").arg(&self.dir);
        }
        let result = command
            .args(["--json", "memory"])
            .args(request.args()?)
            .output()
            .map_err(|_| "cli-unavailable")?;
        let ok = result.status.success();
        let bytes = if ok { result.stdout } else { result.stderr };
        let mut json: Value = serde_json::from_slice(&bytes).map_err(|_| "cli-protocol")?;
        if json["schema_version"] != 1 {
            return Err("cli-protocol".into());
        }
        if !ok {
            if guest.is_some()
                && matches!(request, Request::Roots { .. })
                && json["error"] == "root-unavailable"
            {
                return Err("wsl-state-unavailable".into());
            }
            return Err(json["error"].as_str().unwrap_or("cli-protocol").into());
        }
        if let Request::Evidence { .. } = request {
            // Keep stable session references and signer identifiers out of the webview.
            let mut sessions = std::collections::HashMap::new();
            for row in json["items"].as_array_mut().ok_or("cli-protocol")? {
                let fields = row.as_object_mut().ok_or("cli-protocol")?;
                let reference = fields.remove("session_ref").ok_or("cli-protocol")?;
                let next = sessions.len() + 1;
                let number = sessions
                    .entry(reference.as_str().ok_or("cli-protocol")?.to_owned())
                    .or_insert(next);
                let signed = fields.remove("agent_id").is_some_and(|id| id.is_string());
                fields.insert("session".into(), Value::from(*number));
                fields.insert("signed".into(), Value::Bool(signed));
            }
        }
        if let Request::WslDiscover { .. } = request {
            json["configured"] =
                Value::Bool(self.dir.join("key-id").try_exists().map_err(|_| "io")?);
        }
        if let Request::Diff { id } = request {
            if json["diff"]["plan"]["plan_id"] != id {
                return Err("cli-protocol".into());
            }
            self.preview = Some(id);
        } else if let Request::Analyze {
            engine: Engine::Basic,
            ref items,
            ..
        } = request
        {
            if json["truncated"] != false
                || !json["warnings"].as_array().is_some_and(Vec::is_empty)
                || !json["items"].as_array().is_some_and(|rows| {
                    rows.len() == items.len()
                        && rows.iter().zip(items).all(|(row, selected)| {
                            row["memory_id"] == selected.id
                                && row["version"] == selected.version
                                && row.get("capture_warnings").is_none()
                        })
                })
            {
                return Err("analysis-incomplete".into());
            }
        }
        Ok(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_import_requires_explicit_candidates_and_pins_the_distribution() {
        let enrollment = |accept| Request::WslEnroll {
            location: WslLocation {
                distribution: "Ubuntu".into(),
                workspace: "~/果 园".into(),
                home: "/tmp/demo".into(),
                claude: String::new(),
            },
            project: "demo".into(),
            accept,
        };
        assert!(enrollment(vec![]).args().is_err());
        assert!(enrollment(vec!["--files".into()]).args().is_err());
        let id = "a".repeat(64);
        assert_eq!(
            enrollment(vec![id.clone()]).args().unwrap(),
            [
                "agent",
                "manage",
                "--project=demo",
                "--wsl=Ubuntu",
                "--workspace=~/果 园",
                "--wsl-home=/tmp/demo",
                &format!("--accept={id}")
            ]
        );
    }

    #[test]
    fn curation_only_uses_explicit_versions_and_trusted_engines() {
        let request = |id: &str| Request::Analyze {
            project: "demo".into(),
            engine: Engine::Basic,
            items: vec![Selection {
                id: id.into(),
                version: 3,
            }],
        };
        assert!(request("abc,def").args().is_err());
        let args = request("abcd").args().unwrap();
        assert!(args.iter().any(|s| s == "--require-clean"));
        assert!(args.iter().any(|s| s == "--expect-version=3"));
        assert!(serde_json::from_str::<Request>(
            r#"{"kind":"analyze","project":"demo","items":[],"engine":"semantic","python":"untrusted"}"#).is_err());
    }

    #[test]
    fn no_raw_cli_or_flag_injection() {
        for raw in [
            r#"{"kind":"exec","args":["recover"]}"#,
            r#"{"kind":"roots","dir":"other"}"#,
        ] {
            assert!(serde_json::from_str::<Request>(raw).is_err());
        }
        assert!(
            Request::Apply {
                id: "--help".into()
            }
            .args()
            .is_err()
        );
        let args = Request::Search {
            project: "--help".into(),
            query: "--key-stdin".into(),
        }
        .args()
        .unwrap();
        assert_eq!(args, ["search", "--project=--help", "--", "--key-stdin"]);
    }

    #[test]
    fn apply_requires_preview_in_selected_library() {
        let dir = std::env::temp_dir();
        let mut library = Library {
            dir: dir.clone(),
            cli: "missing".into(),
            preview: Some("first".into()),
        };
        let apply = || Request::Apply { id: "other".into() };
        assert_eq!(
            apply().args().unwrap(),
            ["apply", "other", "--require-exportable"]
        );
        assert_eq!(
            library.run(Path::new(""), apply()).unwrap_err(),
            "library-changed"
        );
        assert_eq!(library.run(&dir, apply()).unwrap_err(), "preview-required");
        library.preview = Some("other".into());
        library
            .run(&dir, Request::DiscardPreview { id: "first".into() })
            .unwrap();
        assert_eq!(library.preview.as_deref(), Some("other"));
        library
            .run(&dir, Request::DiscardPreview { id: "other".into() })
            .unwrap();
        assert_eq!(library.run(&dir, apply()).unwrap_err(), "preview-required");
    }
}
