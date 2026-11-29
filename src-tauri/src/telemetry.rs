//! Opt-in GUI interaction telemetry for collaborative debugging.
//!
//! The webview sends already-structured events through `record_gui_telemetry`.
//! This module appends one JSON object per line and mirrors the same line to
//! stderr, so `pnpm tauri dev` and `tail -f` show an identical event stream.

use serde::Serialize;
use serde_json::Value;
use std::fs::{create_dir_all, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::Manager;

const ENABLE_ENV: &str = "NUMERIXWEAVE_GUI_TELEMETRY";
const FILE_ENV: &str = "NUMERIXWEAVE_GUI_TELEMETRY_FILE";
const DEFAULT_FILE_NAME: &str = "gui-interactions.jsonl";
const MAX_EVENT_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryStatus {
    enabled: bool,
    path: Option<String>,
}

fn telemetry_enabled() -> bool {
    std::env::var(ENABLE_ENV)
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

fn telemetry_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os(FILE_ENV).filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    app.path()
        .app_log_dir()
        .map(|dir| dir.join(DEFAULT_FILE_NAME))
        .map_err(|error| format!("cannot resolve telemetry log directory: {error}"))
}

#[tauri::command]
pub fn gui_telemetry_status(app: tauri::AppHandle) -> Result<TelemetryStatus, String> {
    if !telemetry_enabled() {
        return Ok(TelemetryStatus {
            enabled: false,
            path: None,
        });
    }
    let path = telemetry_path(&app)?;
    eprintln!("[gui-telemetry] enabled; JSONL file: {}", path.display());
    Ok(TelemetryStatus {
        enabled: true,
        path: Some(path.to_string_lossy().into_owned()),
    })
}

#[tauri::command]
pub fn record_gui_telemetry(app: tauri::AppHandle, event: Value) -> Result<(), String> {
    if !telemetry_enabled() {
        return Ok(());
    }
    let path = telemetry_path(&app)?;
    let line = append_json_line(&path, &event)?;
    eprintln!("[gui-telemetry] {line}");
    Ok(())
}

/// Append one bounded JSON event as a line; returns the line.
pub fn append_json_line(path: &Path, event: &Value) -> Result<String, String> {
    let line = serde_json::to_string(event)
        .map_err(|error| format!("cannot serialize GUI telemetry event: {error}"))?;
    if line.len() > MAX_EVENT_BYTES {
        return Err(format!(
            "GUI telemetry event is {} bytes; maximum is {MAX_EVENT_BYTES}",
            line.len()
        ));
    }
    if let Some(parent) = path.parent() {
        create_dir_all(parent)
            .map_err(|error| format!("cannot create telemetry directory {parent:?}: {error}"))?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("cannot open telemetry file {path:?}: {error}"))?;
    writeln!(file, "{line}")
        .map_err(|error| format!("cannot append telemetry file {path:?}: {error}"))?;
    Ok(line)
}
