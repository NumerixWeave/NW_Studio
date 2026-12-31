//! The folders that the capability service may read: the home folder, and those the user added.
//!
//! A service from protocol 1.4 on takes them at its start. It can then read a case where it is,
//! and finds the files beside it. Without the option it refuses every absolute path.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use tauri::Manager;

use crate::results::{load_settings, save_settings, SETTINGS};
use crate::workspace::Workspace;

#[derive(Debug, Serialize)]
pub struct ReadableFolders {
    /// Always readable.
    pub home: String,
    /// Added by the user.
    pub added: Vec<String>,
}

fn settings_file(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(data.join("settings.toml"))
}

fn home(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path().home_dir().map_err(|e| e.to_string())
}

/// What a service from protocol 1.4 on is started with.
#[derive(Debug, Default)]
pub struct Readable {
    pub folders: Vec<PathBuf>,
    /// The service can always read the folder that it starts in, so it refuses one that holds a
    /// folder of the list. That happens for an environment in the home folder without a checkout.
    pub start_in: PathBuf,
}

/// How long a folder may take to answer, for example on a network drive that is away.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);

pub(crate) fn is_there(folder: &Path) -> bool {
    let (tell, answer) = mpsc::channel();
    let folder = folder.to_path_buf();
    std::thread::spawn(move || tell.send(folder.is_dir()));
    answer.recv_timeout(ANSWER_WITHIN).unwrap_or(false)
}

/// The folders for the next start. The service refuses to start with one that is not there, for
/// example on a drive that is not connected.
fn for_start(home: PathBuf, added: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut folders = vec![home];
    folders.extend(added);
    folders.retain(|folder| is_there(folder));
    folders
}

pub(crate) async fn prepare_for_start(app: &tauri::AppHandle, ws: &Workspace) -> Readable {
    let Ok(home) = home(app) else {
        return Readable::default();
    };
    let start_in = start_folder(&ws.root, &ws.python, &home);
    let added = settings_file(app)
        .and_then(|file| load_settings(&file))
        .map(|settings| settings.readable_folders)
        .unwrap_or_default();
    let folders = tauri::async_runtime::spawn_blocking(move || for_start(home, added))
        .await
        .unwrap_or_default();
    Readable { folders, start_in }
}

/// The checkout, or the first folder on the way to the Python program that does not hold `home`.
fn start_folder(workspace: &Path, python: &Path, home: &Path) -> PathBuf {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let home = real(home);
    let programs = python.parent().unwrap_or(workspace);
    [workspace, programs.parent().unwrap_or(programs), programs]
        .into_iter()
        .find(|folder| !home.starts_with(real(folder)))
        .unwrap_or(programs)
        .to_path_buf()
}

/// Windows gives a resolved path a prefix that Python does not take for the same folder.
fn without_prefix(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path,
    }
}

/// Check and resolve a folder that the user adds.
pub(crate) fn checked(folder: &Path, home: &Path) -> Result<PathBuf, String> {
    let resolved = folder
        .canonicalize()
        .map_err(|e| format!("{} is not available: {e}", folder.display()))?;
    if !resolved.is_dir() {
        return Err(format!("{} is not a folder.", folder.display()));
    }
    if home
        .canonicalize()
        .unwrap_or_else(|_| home.to_path_buf())
        .starts_with(&resolved)
        || resolved.parent().is_none()
    {
        return Err("Choose a smaller folder, not one that holds everything.".into());
    }
    Ok(without_prefix(resolved))
}

fn change(file: &Path, act: impl FnOnce(&mut Vec<PathBuf>)) -> Result<(), String> {
    let _one_at_a_time = SETTINGS.lock().map_err(|_| "state poisoned".to_string())?;
    // Settings that cannot be read are left as they are.
    let mut settings = load_settings(file)?;
    act(&mut settings.readable_folders);
    save_settings(file, &settings)
}

#[tauri::command]
pub fn readable_folders(app: tauri::AppHandle) -> Result<ReadableFolders, String> {
    let settings = load_settings(&settings_file(&app)?)?;
    let text = |path: &PathBuf| path.to_string_lossy().into_owned();
    Ok(ReadableFolders {
        home: text(&home(&app)?),
        added: settings.readable_folders.iter().map(text).collect(),
    })
}

/// Used from the next start of the service on.
#[tauri::command]
pub async fn add_readable_folder(app: tauri::AppHandle, folder: String) -> Result<(), String> {
    let (file, home) = (settings_file(&app)?, home(&app)?);
    // A network folder can take long to answer and must not hold up the window.
    tauri::async_runtime::spawn_blocking(move || {
        let folder = checked(Path::new(&folder), &home)?;
        change(&file, |folders| {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn remove_readable_folder(app: tauri::AppHandle, folder: String) -> Result<(), String> {
    change(&settings_file(&app)?, |folders| {
        folders.retain(|known| known.to_string_lossy() != folder);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn a_folder_that_holds_the_home_folder_is_never_added() {
        let root = tempdir().unwrap();
        let home = root.path().join("me");
        let cases = root.path().join("cases");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&cases).unwrap();
        assert!(checked(root.path(), &home).is_err());
        assert!(checked(&home, &home).is_err());
        assert!(checked(Path::new("/"), &home).is_err());
        assert!(checked(&root.path().join("gone"), &home).is_err());
        assert_eq!(
            checked(&cases, &home).unwrap(),
            cases.canonicalize().unwrap()
        );
    }

    #[test]
    fn a_folder_that_is_away_does_not_stop_the_service() {
        let home = tempdir().unwrap();
        let folders = for_start(home.path().into(), vec![home.path().join("drive")]);
        assert_eq!(folders, [home.path()]);
    }

    #[test]
    fn an_environment_in_the_home_folder_starts_the_service_in_itself() {
        let home = tempdir().unwrap();
        let python = home.path().join("nw-env/bin/python");
        let checkout = home.path().join("NumerixWeave");
        fs::create_dir_all(&checkout).unwrap();
        assert_eq!(
            start_folder(home.path(), &python, home.path()),
            home.path().join("nw-env")
        );
        assert_eq!(start_folder(&checkout, &python, home.path()), checkout);
        let python = home.path().join("bin/python");
        let above = home.path().parent().unwrap();
        assert_eq!(
            start_folder(above, &python, home.path()),
            home.path().join("bin")
        );
    }

    #[test]
    fn a_resolved_windows_path_loses_its_prefix() {
        let plain = |text: &str| without_prefix(PathBuf::from(text));
        assert_eq!(plain(r"\\?\D:\cases"), PathBuf::from(r"D:\cases"));
        assert_eq!(plain("/cases"), PathBuf::from("/cases"));
    }

    #[test]
    fn other_settings_stay_when_the_list_changes() {
        let data = tempdir().unwrap();
        let file = data.path().join("settings.toml");
        fs::write(&file, "warn_above_gb = 7.0\n").unwrap();
        change(&file, |folders| folders.push("/cases".into())).unwrap();
        let settings = load_settings(&file).unwrap();
        assert_eq!(settings.warn_above_gb, 7.0);
        assert_eq!(settings.readable_folders, [PathBuf::from("/cases")]);
        fs::write(&file, "not toml").unwrap();
        assert!(change(&file, Vec::clear).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "not toml");
    }
}
