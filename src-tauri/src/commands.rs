//! Tauri command handlers.
//!
//! They live in a submodule because `#[tauri::command]` helper macros collide
//! ("defined multiple times") when declared in the crate root file.

use crate::sidecar::BackendInfo;
use crate::AppState;
use serde::{Deserialize, Serialize};
use tauri::Manager;

const MAX_FILE_FILTERS: usize = 16;
const MAX_EXTENSIONS_PER_FILTER: usize = 32;
const MAX_FILTER_LABEL: usize = 80;

/// Provider-described native dialog filter. `name` is the OS-visible label.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NativeFileFilter {
    #[serde(alias = "label")]
    pub name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default, alias = "media_types", alias = "mediaTypes")]
    pub media_types: Vec<String>,
}

/// Validate untrusted provider file-filter descriptors before they reach the OS dialog.
pub fn validate_native_file_filters(
    filters: Vec<NativeFileFilter>,
) -> Result<Vec<NativeFileFilter>, String> {
    if filters.is_empty() {
        return Err("native file dialog refused unvalidated or empty file filters".into());
    }
    if filters.len() > MAX_FILE_FILTERS {
        return Err("too many native file filters".into());
    }
    let mut out = Vec::with_capacity(filters.len());
    for filter in filters {
        let name = sanitize_filter_label(&filter.name)?;
        if filter.extensions.is_empty() {
            return Err(format!("file filter {name:?} has no extensions"));
        }
        if filter.extensions.len() > MAX_EXTENSIONS_PER_FILTER {
            return Err(format!("file filter {name:?} lists too many extensions"));
        }
        let mut extensions = Vec::with_capacity(filter.extensions.len());
        for ext in filter.extensions {
            extensions.push(normalize_extension(&ext)?);
        }
        out.push(NativeFileFilter {
            name,
            extensions,
            media_types: filter.media_types,
        });
    }
    Ok(out)
}

fn sanitize_filter_label(value: &str) -> Result<String, String> {
    let compact: String = value
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    if compact.is_empty() || compact.len() > MAX_FILTER_LABEL {
        return Err("file filter label is empty or too long".into());
    }
    if compact.contains('/') || compact.contains('\\') {
        return Err("file filter label must not contain a path separator".into());
    }
    Ok(compact)
}

fn normalize_extension(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let without_dot = trimmed.strip_prefix('.').unwrap_or(trimmed);
    if without_dot.is_empty() || without_dot.len() > 16 {
        return Err(format!("invalid file extension {raw:?}"));
    }
    if !without_dot.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        return Err(format!("invalid file extension {raw:?}"));
    }
    Ok(without_dot.to_ascii_lowercase())
}

/// IPC wrapper around [`validate_native_file_filters`].
#[tauri::command]
pub fn validate_native_file_filters_cmd(
    filters: Vec<NativeFileFilter>,
) -> Result<Vec<NativeFileFilter>, String> {
    validate_native_file_filters(filters)
}

/// Backend `{port, token, providers}`; `Err("sidecar not ready")` before spawn.
#[tauri::command]
pub fn get_backend(state: tauri::State<'_, AppState>) -> Result<BackendInfo, String> {
    let guard = state
        .sidecar
        .lock()
        .map_err(|_| "state poisoned".to_string())?;
    match guard.as_ref() {
        Some(sc) => Ok(sc.backend_info()),
        None => Err("sidecar not ready".to_string()),
    }
}

/// Gracefully stop the sidecar, then rediscover the workspace and spawn a new one.
#[tauri::command]
pub async fn restart_backend(app: tauri::AppHandle) -> Result<(), String> {
    let sidecar_opt = {
        let state = app.state::<AppState>();
        let mut guard = state
            .sidecar
            .lock()
            .map_err(|_| "state poisoned".to_string())?;
        // Stop the old health loop before shutdown; the replacement gets a new generation.
        state.invalidate_health_loops();
        guard.take()
    };

    if let Some(sc) = sidecar_opt {
        sc.shutdown().await;
    }

    crate::setup_backend(app).await;

    Ok(())
}

/// Read a UTF-8 document the user picked in a native open dialog.
#[tauri::command]
pub fn read_text_file(path: String) -> Result<String, String> {
    std::fs::read_to_string(&path).map_err(|err| err.to_string())
}

/// Write provider-rendered document text to the path the user picked.
#[tauri::command]
pub fn write_text_file(path: String, contents: String) -> Result<(), String> {
    std::fs::write(&path, contents).map_err(|err| err.to_string())
}

/// Canonicalize `path` and reject anything outside `allowed_roots`.
#[tauri::command]
pub fn resolve_contained_path(path: String, allowed_roots: Vec<String>) -> Result<String, String> {
    contained_path(&path, &allowed_roots).map(|resolved| resolved.to_string_lossy().into_owned())
}

pub fn contained_path(path: &str, allowed_roots: &[String]) -> Result<std::path::PathBuf, String> {
    if path.contains('\0') {
        return Err("path contains NUL".to_string());
    }
    if allowed_roots.is_empty() {
        return Err("no allowed roots".to_string());
    }
    let canonical = std::fs::canonicalize(path).map_err(|err| err.to_string())?;
    for root in allowed_roots {
        if root.is_empty() {
            continue;
        }
        let Ok(canonical_root) = std::fs::canonicalize(root) else {
            continue;
        };
        if canonical.starts_with(&canonical_root) {
            return Ok(canonical);
        }
    }
    Err("path is outside the allowed roots".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn filter(name: &str, extensions: &[&str]) -> NativeFileFilter {
        NativeFileFilter {
            name: name.into(),
            extensions: extensions.iter().map(|item| (*item).to_string()).collect(),
            media_types: vec![],
        }
    }

    #[test]
    fn accepts_provider_mesh_and_voxel_filters() {
        let mesh = validate_native_file_filters(vec![filter(
            "Finite-element mesh",
            &[".inp", "msh", "vtu"],
        )])
        .expect("mesh filters");
        assert_eq!(mesh[0].extensions, vec!["inp", "msh", "vtu"]);
        let voxel =
            validate_native_file_filters(vec![filter("Voxel volume", &["npy", "h5", "tif"])])
                .expect("voxel filters");
        assert_eq!(voxel[0].extensions, vec!["npy", "h5", "tif"]);
    }

    #[test]
    fn rejects_wildcards_and_path_like_extensions() {
        assert!(validate_native_file_filters(vec![filter("All", &["*"])]).is_err());
        assert!(validate_native_file_filters(vec![filter("Escape", &["../etc"])]).is_err());
        assert!(validate_native_file_filters(vec![filter("a/b", &["inp"])]).is_err());
        assert!(validate_native_file_filters(vec![]).is_err());
    }

    #[test]
    fn accepts_a_nested_file_and_rejects_escapes() {
        let allowed = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let nested = allowed.path().join("results");
        fs::create_dir_all(&nested).unwrap();
        let artifact = nested.join("out.vtu");
        fs::write(&artifact, b"vtu").unwrap();
        let secret = outside.path().join("secret.txt");
        fs::write(&secret, b"no").unwrap();

        let roots = vec![allowed.path().to_string_lossy().into_owned()];
        let resolved = contained_path(artifact.to_str().unwrap(), &roots).unwrap();
        assert_eq!(resolved, artifact.canonicalize().unwrap());

        let escaped = nested.join("..").join("..");
        let escape_into_secret = escaped.join(secret.file_name().unwrap());
        assert!(contained_path(secret.to_str().unwrap(), &roots).is_err());
        assert!(contained_path(escape_into_secret.to_str().unwrap(), &roots).is_err());
        assert!(contained_path(artifact.to_str().unwrap(), &[]).is_err());
    }
}
