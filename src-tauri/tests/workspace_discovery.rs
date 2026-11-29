//! Workspace discovery, persistence and verification, without a Tauri runtime.

use numerixweave_studio_lib::workspace::{
    find_workspace_root, find_workspace_root_with_limit, load_workspace, save_workspace,
    verify_python, workspace_from_root, VerifyOutcome, Workspace,
};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use tempfile::TempDir;

/// Serialises tests that mutate process environment variables.
static ENV_MUTEX: Mutex<()> = Mutex::new(());

fn write_workspace_pyproject(dir: &std::path::Path) {
    let content = r#"[project]
name = "test-workspace"
version = "0.1.0"

[tool.uv.workspace]
members = ["apps/*", "libs/*"]
"#;
    fs::write(dir.join("pyproject.toml"), content).expect("write pyproject.toml");
}

fn write_non_workspace_pyproject(dir: &std::path::Path) {
    let content = r#"[project]
name = "not-a-workspace"
version = "0.1.0"
"#;
    fs::write(dir.join("pyproject.toml"), content).expect("write non-workspace pyproject.toml");
}

#[test]
fn synth_workspace_found() {
    let tmp = TempDir::new().expect("temp dir");
    let root = tmp.path();
    let child = root.join("apps").join("tifem").join("src");
    fs::create_dir_all(&child).expect("create nested dirs");

    write_workspace_pyproject(root);

    let found = find_workspace_root(&child);
    assert!(
        found.is_some(),
        "expected discovery to find the workspace root"
    );
    assert_eq!(
        found.unwrap().canonicalize().unwrap(),
        root.canonicalize().unwrap(),
        "discovered root should equal the temp root"
    );
}

#[test]
fn non_workspace_pyproject_ignored() {
    let tmp = TempDir::new().expect("temp dir");
    let root = tmp.path();
    let child = root.join("subpkg").join("src");
    fs::create_dir_all(&child).expect("create nested dirs");

    write_non_workspace_pyproject(root);

    let found = find_workspace_root(&child);
    assert!(
        found.is_none(),
        "a pyproject.toml without [tool.uv.workspace] should not be treated as a workspace root"
    );
}

#[test]
fn walk_depth_is_capped() {
    let tmp = TempDir::new().expect("temp dir");
    let root = tmp.path();

    let mut deep = root.to_path_buf();
    for i in 0..10 {
        deep = deep.join(format!("l{i}"));
    }
    fs::create_dir_all(&deep).expect("create deep dirs");

    write_workspace_pyproject(root);

    let found = find_workspace_root_with_limit(&deep, 5);
    assert!(
        found.is_none(),
        "walk capped at 5 levels should not reach the workspace root 10 levels up"
    );

    let found = find_workspace_root_with_limit(&deep, 11);
    assert!(
        found.is_some(),
        "walk capped at 11 levels should reach the workspace root 10 levels up"
    );
}

#[test]
fn env_var_overrides() {
    let _guard = ENV_MUTEX.lock().expect("env mutex");

    let tmp = TempDir::new().expect("temp dir");
    let venv_dir = tmp.path().join("my_venv");
    let bin_dir = venv_dir.join("bin");
    fs::create_dir_all(&bin_dir).expect("create bin dir");

    let python = bin_dir.join("python");
    fs::write(&python, b"#!/bin/sh\n").expect("write fake python");

    std::env::set_var("NUMERIXWEAVE_VENV", &venv_dir);

    let app_data_dir = tmp.path().join("app_data_clean");
    fs::create_dir_all(&app_data_dir).expect("create app_data_dir");

    let result = numerixweave_studio_lib::workspace::discover(&app_data_dir);

    std::env::remove_var("NUMERIXWEAVE_VENV");

    let ws = result.expect("discover should succeed when NUMERIXWEAVE_VENV is set");
    assert_eq!(
        ws.python.canonicalize().unwrap(),
        python.canonicalize().unwrap(),
        "python path should come from NUMERIXWEAVE_VENV"
    );
}

#[test]
fn persistence_roundtrip() {
    let tmp = TempDir::new().expect("temp dir");
    let toml_path = tmp.path().join("workspace.toml");

    let ws = Workspace {
        root: PathBuf::from("/tmp/my_project"),
        python: PathBuf::from("/tmp/my_project/.venv/bin/python"),
    };

    save_workspace(&toml_path, &ws).expect("save_workspace should succeed");

    assert!(
        toml_path.exists(),
        "workspace.toml should have been created"
    );

    let loaded = load_workspace(&toml_path).expect("load_workspace should return Some");
    assert_eq!(ws, loaded, "loaded workspace must equal the saved one");
}

#[test]
fn persistence_stores_only_root_and_python() {
    let tmp = TempDir::new().expect("temp dir");
    let toml_path = tmp.path().join("workspace.toml");
    let ws = Workspace {
        root: PathBuf::from("/tmp/my_project"),
        python: PathBuf::from("/tmp/my_project/.venv/bin/python"),
    };

    save_workspace(&toml_path, &ws).expect("save_workspace should succeed");
    let text = fs::read_to_string(&toml_path).expect("read workspace.toml");
    let mut keys: Vec<&str> = text
        .lines()
        .filter_map(|line| line.split_once('=').map(|(key, _)| key.trim()))
        .collect();
    keys.sort();
    assert_eq!(keys, ["python", "root"]);
    let lower = text.to_ascii_lowercase();
    assert!(!lower.contains("token"), "token must not be persisted");
    assert!(
        !lower.contains("selector"),
        "backend selector must not be persisted"
    );
    assert!(
        !text.contains("NUMERIXWEAVE_GUI_BACKEND"),
        "backend selector env must not be persisted"
    );
}

#[test]
fn load_workspace_missing_returns_none() {
    let tmp = TempDir::new().expect("temp dir");
    let toml_path = tmp.path().join("nonexistent.toml");
    let result = load_workspace(&toml_path);
    assert!(result.is_none(), "loading a missing file must return None");
}

#[test]
fn save_workspace_creates_parent_dirs() {
    let tmp = TempDir::new().expect("temp dir");
    let toml_path = tmp
        .path()
        .join("deeply")
        .join("nested")
        .join("workspace.toml");

    let ws = workspace_from_root(PathBuf::from("/some/root"));
    save_workspace(&toml_path, &ws).expect("save_workspace should create parent dirs");
    assert!(toml_path.exists());
}

#[test]
fn verify_missing_python() {
    let outcome = verify_python(std::path::Path::new("/absolutely/does/not/exist/python"));
    assert_eq!(
        outcome,
        VerifyOutcome::MissingPython,
        "non-existent binary should yield MissingPython"
    );
}

#[test]
fn verification_does_not_require_an_app_import() {
    let Some(python) = which_python() else {
        eprintln!("skipping: no python found on PATH");
        return;
    };
    assert_eq!(verify_python(&python), VerifyOutcome::Ok);
}

fn which_python() -> Option<PathBuf> {
    for name in &["python3", "python"] {
        if let std::result::Result::Ok(output) =
            std::process::Command::new("which").arg(name).output()
        {
            if output.status.success() {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path.is_empty() {
                    return Some(PathBuf::from(path));
                }
            }
        }
    }
    None
}

#[test]
fn discover_uses_persisted_workspace() {
    let _guard = ENV_MUTEX.lock().expect("env mutex");

    std::env::remove_var("NUMERIXWEAVE_VENV");

    let tmp = TempDir::new().expect("temp dir");
    let app_data_dir = tmp.path().join("app_data");
    fs::create_dir_all(&app_data_dir).expect("create app_data_dir");

    let ws = Workspace {
        root: PathBuf::from("/persisted/root"),
        python: PathBuf::from("/persisted/root/.venv/bin/python"),
    };
    let toml_path = app_data_dir.join("workspace.toml");
    save_workspace(&toml_path, &ws).expect("save");

    let discovered = numerixweave_studio_lib::workspace::discover(&app_data_dir)
        .expect("discover from persisted");
    assert_eq!(
        discovered, ws,
        "discover should return the persisted workspace"
    );
}

#[test]
fn stale_env_var_falls_through_to_persisted() {
    let _guard = ENV_MUTEX.lock().expect("env mutex");

    let tmp = TempDir::new().expect("temp dir");

    let stale_venv = tmp.path().join("stale_venv");
    fs::create_dir_all(stale_venv.join("bin")).expect("create stale venv bin dir");
    std::env::set_var("NUMERIXWEAVE_VENV", &stale_venv);

    let app_data_dir = tmp.path().join("app_data");
    fs::create_dir_all(&app_data_dir).expect("create app_data_dir");
    let expected = Workspace {
        root: PathBuf::from("/real/root"),
        python: PathBuf::from("/real/root/.venv/bin/python"),
    };
    save_workspace(&app_data_dir.join("workspace.toml"), &expected).expect("save");

    let result = numerixweave_studio_lib::workspace::discover(&app_data_dir);

    std::env::remove_var("NUMERIXWEAVE_VENV");

    let ws = result.expect("discover should fall through to persisted workspace");
    assert_eq!(
        ws, expected,
        "stale env var should be ignored; persisted workspace should be returned"
    );
}
