//! Workspace discovery, verification and persistence.
//!
//! Discovery order: `$NUMERIXWEAVE_VENV` (its `bin/python`), the persisted
//! `<app_data_dir>/workspace.toml`, then a walk up from cwd (8 levels) for a
//! `pyproject.toml` containing `[tool.uv.workspace]`; otherwise `NeedsPicker`.
//! Everything except the Tauri commands is AppHandle-free.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tauri::Manager;

/// The resolved workspace: checkout root and the Python to run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub root: PathBuf,
    /// Usually `<root>/.venv/bin/python`.
    pub python: PathBuf,
}

/// Outcome of [`Workspace::verify`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyOutcome {
    /// The interpreter runs.
    Ok,
    /// The interpreter is missing or cannot run.
    MissingPython,
}

/// Errors that can arise during workspace discovery.
#[derive(Debug)]
pub enum WorkspaceError {
    /// Nothing found automatically; the user must pick a folder.
    NeedsPicker,
    Io(std::io::Error),
    Toml(String),
}

impl std::fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WorkspaceError::NeedsPicker => write!(f, "no workspace found — open folder picker"),
            WorkspaceError::Io(e) => write!(f, "I/O error: {e}"),
            WorkspaceError::Toml(s) => write!(f, "TOML error: {s}"),
        }
    }
}

impl From<std::io::Error> for WorkspaceError {
    fn from(e: std::io::Error) -> Self {
        WorkspaceError::Io(e)
    }
}

/// First directory at or above `start` (8 levels) whose `pyproject.toml`
/// contains `[tool.uv.workspace]`.
pub fn find_workspace_root(start: &Path) -> Option<PathBuf> {
    find_workspace_root_with_limit(start, 8)
}

/// [`find_workspace_root`] with an explicit depth cap.
pub fn find_workspace_root_with_limit(start: &Path, max_levels: usize) -> Option<PathBuf> {
    let mut current = start.to_path_buf();
    for _ in 0..=max_levels {
        let candidate = current.join("pyproject.toml");
        if candidate.is_file() {
            if let std::result::Result::Ok(contents) = std::fs::read_to_string(&candidate) {
                if contents.contains("[tool.uv.workspace]") {
                    return Some(current);
                }
            }
        }
        match current.parent() {
            Some(p) => current = p.to_path_buf(),
            None => break,
        }
    }
    None
}

/// `workspace.toml` contents. Tokens, ports and service settings are never persisted.
#[derive(Debug, Serialize, Deserialize)]
struct WorkspaceToml {
    root: PathBuf,
    python: PathBuf,
}

/// Persist a [`Workspace`] to an arbitrary TOML file path.
pub fn save_workspace(toml_path: &Path, ws: &Workspace) -> Result<(), WorkspaceError> {
    let data = WorkspaceToml {
        root: ws.root.clone(),
        python: ws.python.clone(),
    };
    let text = toml::to_string_pretty(&data).map_err(|e| WorkspaceError::Toml(e.to_string()))?;
    if let Some(parent) = toml_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(toml_path, text)?;
    Ok(())
}

/// Load a [`Workspace`]; `None` if the file is missing or unparsable.
pub fn load_workspace(toml_path: &Path) -> Option<Workspace> {
    let text = std::fs::read_to_string(toml_path).ok()?;
    let data: WorkspaceToml = toml::from_str(&text).ok()?;
    Some(Workspace {
        root: data.root,
        python: data.python,
    })
}

/// Workspace with `<root>/.venv/bin/python` (macOS/Linux layout; Windows
/// `.venv\Scripts\python.exe` is not selected).
pub fn workspace_from_root(root: PathBuf) -> Workspace {
    let python = root.join(".venv").join("bin").join("python");
    Workspace { root, python }
}

/// Check only that the interpreter runs; packages, protocol and providers are
/// classified by the capability preflight, so a startup failure is never
/// mislabeled as a missing package.
pub fn verify_python(python: &Path) -> VerifyOutcome {
    if !python.exists() {
        return VerifyOutcome::MissingPython;
    }
    match Command::new(python)
        .args(["-c", "pass"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        std::result::Result::Ok(status) if status.success() => VerifyOutcome::Ok,
        _ => VerifyOutcome::MissingPython,
    }
}

impl Workspace {
    pub fn verify(&self) -> VerifyOutcome {
        verify_python(&self.python)
    }
}

/// Discover the workspace (see module docs). The result is not persisted.
pub fn discover(app_data_dir: &Path) -> Result<Workspace, WorkspaceError> {
    // A stale $NUMERIXWEAVE_VENV (no bin/python) must not shadow the later steps.
    if let std::result::Result::Ok(venv) = std::env::var("NUMERIXWEAVE_VENV") {
        let venv_path = PathBuf::from(&venv);
        let python = venv_path.join("bin").join("python");
        if python.exists() {
            let root = venv_path
                .parent()
                .and_then(find_workspace_root)
                .unwrap_or_else(|| venv_path.parent().unwrap_or(&venv_path).to_path_buf());
            return Ok(Workspace { root, python });
        }
    }

    let toml_path = app_data_dir.join("workspace.toml");
    if let Some(ws) = load_workspace(&toml_path) {
        return Ok(ws);
    }

    if let std::result::Result::Ok(cwd) = std::env::current_dir() {
        if let Some(root) = find_workspace_root(&cwd) {
            return Ok(workspace_from_root(root));
        }
    }

    Err(WorkspaceError::NeedsPicker)
}

/// Boot-time workspace state: `ready`, `missing_python` or `needs_picker`.
#[tauri::command]
pub async fn ensure_workspace_ready(app: tauri::AppHandle) -> Result<String, String> {
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("cannot resolve app_data_dir: {e}"))?;

    match discover(&app_data_dir) {
        std::result::Result::Ok(ws) => {
            let outcome = ws.verify();
            match outcome {
                VerifyOutcome::Ok => Ok("ready".to_string()),
                VerifyOutcome::MissingPython => Ok("missing_python".to_string()),
            }
        }
        Err(WorkspaceError::NeedsPicker) => Ok("needs_picker".to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Validate and persist a user-picked workspace folder; returns its root.
#[tauri::command]
pub async fn select_workspace(app: tauri::AppHandle, folder: String) -> Result<String, String> {
    let root = PathBuf::from(&folder);

    let resolved_root = find_workspace_root(&root).ok_or_else(|| {
        "chosen folder does not appear to be a NumerixWeave workspace".to_string()
    })?;

    let ws = workspace_from_root(resolved_root);

    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("cannot resolve app_data_dir: {e}"))?;
    let toml_path = app_data_dir.join("workspace.toml");
    save_workspace(&toml_path, &ws).map_err(|e| e.to_string())?;

    Ok(ws.root.to_string_lossy().to_string())
}

/// Persist `<folder>/.venv/bin/python` (and the root above it); returns the python path.
///
/// The user picks the parent because a hidden `.venv` cannot be selected in a
/// folder picker.
#[tauri::command]
pub async fn select_python(app: tauri::AppHandle, folder: String) -> Result<String, String> {
    let root = PathBuf::from(&folder);

    let python = root.join(".venv").join("bin").join("python");
    if !python.exists() {
        return Err(format!("No .venv/bin/python found in: {}", root.display()));
    }

    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("cannot resolve app_data_dir: {e}"))?;
    let toml_path = app_data_dir.join("workspace.toml");

    let mut ws = load_workspace(&toml_path).ok_or_else(|| {
        "No workspace configured yet. Please locate the NumerixWeave workspace first.".to_string()
    })?;

    // Re-resolve the root too: the checkout may have moved.
    let workspace_root = find_workspace_root(&root).ok_or_else(|| {
        format!(
            "Could not find NumerixWeave workspace (pyproject.toml) in or above: {}",
            root.display()
        )
    })?;

    ws.root = workspace_root;
    ws.python = python.clone();
    save_workspace(&toml_path, &ws).map_err(|e| e.to_string())?;

    Ok(python.to_string_lossy().to_string())
}
