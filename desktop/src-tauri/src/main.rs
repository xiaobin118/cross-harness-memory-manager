#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;

use bridge::{Library, Request};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

type Session = Arc<Mutex<Option<Library>>>;

#[tauri::command]
async fn select_state(
    session: tauri::State<'_, Session>,
    windows_source: Option<bool>,
) -> Result<Option<PathBuf>, String> {
    let local = windows_source.unwrap_or_default();
    let Some(folder) = rfd::AsyncFileDialog::new()
        .set_title(if local {
            "选择 Windows 本地 CHM 状态目录，可选空文件夹"
        } else {
            "选择 CHM 状态目录"
        })
        .pick_folder()
        .await
    else {
        return Ok(None);
    };
    let dir = folder.path().to_path_buf();
    if !dir.is_absolute() || dir.to_str().is_none() {
        return Err("invalid-input".into());
    }
    if bridge::target(&dir)?.is_some() && local {
        return Err("windows-library-required".into());
    }
    // Tauri packages externalBin alongside the application. Never resolve
    // chm via PATH, the working directory or a webview-supplied path.
    let cli = std::env::current_exe()
        .map_err(|_| "cli-unavailable")?
        .with_file_name(if cfg!(windows) {
            "chm-sidecar.exe"
        } else {
            "chm-sidecar"
        });
    *session.lock().map_err(|_| "library-changed")? = Some(Library {
        dir: dir.clone(),
        cli,
        preview: None,
    });
    Ok(Some(dir))
}

#[tauri::command]
async fn run(
    dir: PathBuf,
    request: Request,
    session: tauri::State<'_, Session>,
) -> Result<Value, String> {
    let session = Arc::clone(session.inner());
    tauri::async_runtime::spawn_blocking(move || {
        session
            .lock()
            .map_err(|_| "library-changed")?
            .as_mut()
            .ok_or("library-changed")?
            .run(&dir, request)
    })
    .await
    .map_err(|_| "cli-unavailable")?
}

fn main() {
    tauri::Builder::default()
        .manage(Session::default())
        .invoke_handler(tauri::generate_handler![select_state, run])
        .run(tauri::generate_context!())
        .expect("CHM desktop failed to start");
}
