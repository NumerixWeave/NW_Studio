//! What a user needs to connect an AI assistant to the case tools of NumerixWeave.
//!
//! Studio does not talk to the assistant. It shows the command that connects one, and where the
//! list of folders is that the case tools may read.

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tauri::Manager;

use crate::workspace;

const LIST: &str = "case-folders.txt";
const LIST_HEAD: &str = "\
# Folders that the case tools may read, one absolute path per line.
# What an assistant reads can go to its cloud service: list only folders whose content may.
";

#[derive(Debug, Serialize)]
pub struct AssistantInfo {
    /// The case tools of the selected Python environment.
    pub program: String,
    /// The environment has the assistant server.
    pub installed: bool,
    pub python: String,
    /// The environment belongs to a NumerixWeave checkout and is kept by uv.
    pub checkout: bool,
    pub folder_list: String,
}

/// Where the case tools look for the list; it has to be the same place as theirs.
fn list_file(home: &Path) -> PathBuf {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let base = if cfg!(windows) {
        set("APPDATA").map_or_else(|| home.join("AppData").join("Roaming"), PathBuf::from)
    } else {
        set("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from)
    };
    base.join("numerixweave").join(LIST)
}

fn info(python: &Path, home: &Path) -> Result<AssistantInfo, String> {
    let name = format!("numerixweave-capabilities{}", std::env::consts::EXE_SUFFIX);
    let program = python
        .parent()
        .ok_or("The Python environment has no folder.")?
        .join(name);
    let installed = program.is_file()
        && Command::new(python)
            .args(["-c", "import mcp"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
    Ok(AssistantInfo {
        program: program.to_string_lossy().into_owned(),
        installed,
        python: python.to_string_lossy().into_owned(),
        checkout: python
            .ancestors()
            .nth(3)
            .is_some_and(|root| root.join("uv.lock").is_file()),
        folder_list: list_file(home).to_string_lossy().into_owned(),
    })
}

/// Create the list without any folder in it, unless there is one. The user fills it in.
fn make_list(file: &Path) -> Result<(), String> {
    if file.exists() {
        return Ok(());
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    fs::write(file, LIST_HEAD).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn assistant_info(app: tauri::AppHandle) -> Result<AssistantInfo, String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let python = workspace::discover(&data)
        .map_err(|e| e.to_string())?
        .python;
    tauri::async_runtime::spawn_blocking(move || info(&python, &home))
        .await
        .map_err(|e| e.to_string())?
}

/// Make sure that the list is there, and return where.
#[tauri::command]
pub async fn assistant_folder_list(app: tauri::AppHandle) -> Result<String, String> {
    let file = list_file(&app.path().home_dir().map_err(|e| e.to_string())?);
    make_list(&file)?;
    Ok(file.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn an_existing_list_is_never_changed_and_a_new_one_names_no_folder() {
        let home = tempdir().unwrap();
        let file = home.path().join("numerixweave").join(LIST);
        make_list(&file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.lines().all(|line| line.starts_with('#')));
        fs::write(&file, "/cases\n").unwrap();
        make_list(&file).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "/cases\n");
    }

    #[test]
    fn an_environment_without_the_case_tools_is_not_ready() {
        let home = tempdir().unwrap();
        let python = home.path().join("bin").join("python");
        let info = info(&python, home.path()).unwrap();
        assert!(!info.installed && !info.checkout);
        assert!(info.program.contains("numerixweave-capabilities"));
    }
}
