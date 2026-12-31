//! Where run results are kept: the user's settings, the folder itself, and its size.
//!
//! The settings live in `<app_data_dir>/settings.toml`. Nothing in this module deletes results.
//! Everything except the Tauri commands is AppHandle-free.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

use crate::AppState;

const DEFAULT_FOLDER_NAME: &str = "nw-studio-results";
const DEFAULT_WARN_ABOVE_GB: f64 = 20.0;

/// Held while `settings.toml` is read, changed and written.
pub(crate) static SETTINGS: Mutex<()> = Mutex::new(());

/// `settings.toml`. A key that is missing has its default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResultsSettings {
    /// Keep no conversations with an agent on disk.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub forget_conversations: bool,
    /// Absolute path; `None` is the default folder in the home directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results_folder: Option<PathBuf>,
    /// Where the drive of the chosen folder was mounted, see [`mount_root`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results_mount: Option<PathBuf>,
    /// Size in GB (10^9 bytes) from which the user is warned; 0 is never.
    pub warn_above_gb: f64,
    /// Folders beside the home folder that the service may read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub readable_folders: Vec<PathBuf>,
    /// Folders with runs beside the results folder, which are listed where they are.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub run_folders: Vec<PathBuf>,
    /// The program Blender, when the user has chosen it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blender: Option<PathBuf>,
    /// The folder of NW Blender, with its `render_preset.py`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nw_blender: Option<PathBuf>,
    /// The program that submits jobs to the clusters of the user. Without it there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cluster: Option<ClusterProgram>,
    /// The address of a server for local models, in place of LM Studio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_server: Option<String>,
}

/// A program with the commands of `docs/cluster-runner.md`. The user chooses it; nothing in a case or
/// a results folder can name one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClusterProgram {
    pub program: PathBuf,
    /// Words before the name of a command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<String>,
    /// Where it starts, for a program that finds its settings there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
}

impl Default for ResultsSettings {
    fn default() -> Self {
        Self {
            forget_conversations: false,
            results_folder: None,
            results_mount: None,
            warn_above_gb: DEFAULT_WARN_ABOVE_GB,
            readable_folders: Vec::new(),
            run_folders: Vec::new(),
            blender: None,
            nw_blender: None,
            cluster: None,
            local_server: None,
        }
    }
}

/// The folder that the running service writes to.
#[derive(Debug, Clone, Default)]
pub struct ResultsInUse {
    /// `None`: a temporary folder that the service removes when it stops.
    pub folder: Option<PathBuf>,
    /// Why the chosen folder is not used.
    pub problem: String,
}

/// What the webview shows about the folder.
#[derive(Debug, Serialize)]
pub struct ResultsInfo {
    pub folder: String,
    pub default_folder: String,
    pub warn_above_gb: f64,
    /// `true` when results are lost at the end of the session.
    pub temporary: bool,
    pub problem: String,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct FolderUsage {
    pub bytes: u64,
    pub files: u64,
    /// Time of the last change of the oldest file, in milliseconds since 1970.
    pub oldest_modified_ms: Option<u64>,
    /// Entries that could not be read and are missing from the numbers.
    pub unreadable: u64,
}

/// Missing settings are the defaults; settings that cannot be read are an error, because
/// guessing would send results to another folder than the user chose.
pub fn load_settings(path: &Path) -> Result<ResultsSettings, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            toml::from_str(&text).map_err(|e| format!("{} is not valid: {e}", path.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ResultsSettings::default()),
        Err(e) => Err(format!("{} cannot be read: {e}", path.display())),
    }
}

pub fn save_settings(path: &Path, settings: &ResultsSettings) -> Result<(), String> {
    let text = toml::to_string_pretty(settings).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    // Written aside first, so that a full disk does not leave half a file.
    let partial = path.with_extension("toml.partial");
    std::fs::write(&partial, text).map_err(|e| e.to_string())?;
    std::fs::rename(&partial, path).map_err(|e| e.to_string())
}

/// Check a folder that the user chose. It must exist: a folder on a drive that is not
/// connected must not be created again on the system disk.
pub fn check_folder(folder: &Path, home: &Path) -> Result<(), String> {
    if !folder.is_absolute() {
        return Err("The results folder needs a full path.".into());
    }
    let resolved = folder.canonicalize().map_err(|e| {
        format!(
            "The results folder {} is not available: {e}",
            folder.display()
        )
    })?;
    if !resolved.is_dir() {
        return Err(format!("{} is not a folder.", folder.display()));
    }
    let home = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
    if home.starts_with(&resolved) {
        return Err("Choose a folder that holds only results, not the home folder.".into());
    }
    check_writable(&resolved)
}

/// The highest folder above `folder` on the same device, which is where its drive is mounted.
#[cfg(unix)]
fn mount_root(folder: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let resolved = folder.canonicalize().ok()?;
    let device = resolved.metadata().ok()?.dev();
    resolved
        .ancestors()
        .take_while(|parent| parent.metadata().is_ok_and(|m| m.dev() == device))
        .last()
        .map(Path::to_path_buf)
}

#[cfg(not(unix))]
fn mount_root(_folder: &Path) -> Option<PathBuf> {
    None
}

/// Without its drive, a mount point can be an ordinary empty folder of the disk below. Results
/// written there would be hidden as soon as the drive is mounted again.
fn check_mounted(folder: &Path, chosen_mount: Option<&Path>) -> Result<(), String> {
    match (chosen_mount, mount_root(folder)) {
        (Some(before), Some(now)) if before != now && before.starts_with(&now) => Err(format!(
            "The drive of the results folder {} is not connected.",
            folder.display()
        )),
        _ => Ok(()),
    }
}

fn check_writable(folder: &Path) -> Result<(), String> {
    let probe = folder.join(format!(".nw-studio-write-test-{}", std::process::id()));
    std::fs::write(&probe, b"")
        .and_then(|()| std::fs::remove_file(&probe))
        .map_err(|e| format!("Studio cannot write to {}: {e}", folder.display()))
}

/// The folder for the next start of the service, or why results will be temporary.
pub fn prepare(settings: Result<ResultsSettings, String>, home: &Path) -> ResultsInUse {
    let checked = settings.and_then(|settings| match settings.results_folder {
        Some(folder) => check_folder(&folder, home)
            .and_then(|()| check_mounted(&folder, settings.results_mount.as_deref()))
            .map(|()| folder),
        None => {
            let folder = home.join(DEFAULT_FOLDER_NAME);
            std::fs::create_dir_all(&folder)
                .map_err(|e| format!("{} cannot be created: {e}", folder.display()))?;
            check_writable(&folder).map(|()| folder)
        }
    });
    match checked {
        Ok(folder) => ResultsInUse {
            folder: Some(folder),
            problem: String::new(),
        },
        Err(problem) => ResultsInUse {
            folder: None,
            problem,
        },
    }
}

/// Add up a folder. Links are counted as links and not followed, so nothing outside is counted
/// and a link to a parent folder does not loop.
pub fn measure(folder: &Path) -> Result<FolderUsage, String> {
    let mut usage = FolderUsage::default();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(e) if directory == folder => {
                return Err(format!("{} cannot be read: {e}", folder.display()));
            }
            // A run may remove its own files while they are counted.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                usage.unreadable += 1;
                continue;
            }
        };
        for entry in entries {
            // On Unix and Windows this describes the entry itself, not the target of a link.
            let (entry, metadata) = match entry.and_then(|e| e.metadata().map(|m| (e, m))) {
                Ok(found) => found,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => {
                    usage.unreadable += 1;
                    continue;
                }
            };
            if metadata.is_dir() {
                pending.push(entry.path());
                continue;
            }
            // The desktop writes these on its own; they are not results.
            if entry.file_name() == ".DS_Store" {
                continue;
            }
            usage.files += 1;
            usage.bytes += metadata.len();
            if let Some(modified) = metadata.modified().ok().and_then(millis) {
                usage.oldest_modified_ms = Some(
                    usage
                        .oldest_modified_ms
                        .map_or(modified, |old| old.min(modified)),
                );
            }
        }
    }
    Ok(usage)
}

fn millis(time: SystemTime) -> Option<u64> {
    u64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

struct Places {
    settings: PathBuf,
    home: PathBuf,
}

fn places(app: &tauri::AppHandle) -> Result<Places, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    Ok(Places {
        settings: data.join("settings.toml"),
        home,
    })
}

/// Choose the folder for a service that is about to start, and remember the choice.
pub(crate) fn prepare_for_start(app: &tauri::AppHandle) -> Option<PathBuf> {
    // The window can ask while the service starts. Both write and remove the same test file.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|broken| broken.into_inner());
    let in_use = match places(app) {
        Ok(places) => prepare(load_settings(&places.settings), &places.home),
        Err(problem) => ResultsInUse {
            folder: None,
            problem,
        },
    };
    let folder = in_use.folder.clone();
    if let Ok(mut guard) = app.state::<AppState>().results.lock() {
        *guard = in_use;
    }
    folder
}

#[tauri::command]
pub fn results_info(app: tauri::AppHandle) -> Result<ResultsInfo, String> {
    let places = places(&app)?;
    let in_use = app
        .state::<AppState>()
        .results
        .lock()
        .map_err(|_| "state poisoned".to_string())?
        .clone();
    let default_folder = places.home.join(DEFAULT_FOLDER_NAME);
    let (settings, unreadable) = match load_settings(&places.settings) {
        Ok(settings) => (settings, None),
        // The folder in use is the best that is known about the user's choice.
        Err(problem) => (
            ResultsSettings {
                results_folder: in_use.folder.clone(),
                ..Default::default()
            },
            Some(problem),
        ),
    };
    let folder = settings
        .results_folder
        .unwrap_or_else(|| default_folder.clone());
    Ok(ResultsInfo {
        folder: folder.to_string_lossy().into_owned(),
        default_folder: default_folder.to_string_lossy().into_owned(),
        warn_above_gb: settings.warn_above_gb,
        temporary: in_use.folder.is_none(),
        problem: unreadable.unwrap_or(in_use.problem),
    })
}

/// Save the settings. Another folder is used from the next start of the service on.
#[tauri::command]
pub async fn save_results_settings(
    app: tauri::AppHandle,
    folder: String,
    warn_above_gb: f64,
) -> Result<(), String> {
    let places = places(&app)?;
    // A network folder can take long to answer and must not hold up the window.
    tauri::async_runtime::spawn_blocking(move || {
        update_settings(
            &places.settings,
            &places.home,
            PathBuf::from(folder),
            warn_above_gb,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// An unchanged folder is not checked, so that the limit can be set while its drive is missing.
fn update_settings(
    path: &Path,
    home: &Path,
    folder: PathBuf,
    warn_above_gb: f64,
) -> Result<(), String> {
    if !warn_above_gb.is_finite() || warn_above_gb < 0.0 {
        return Err("The size limit must be a number that is not negative.".into());
    }
    // A drive can take long to answer, so the folder is looked at before the settings are held.
    let is_default = folder == home.join(DEFAULT_FOLDER_NAME);
    let known = load_settings(path).is_ok_and(|s| s.results_folder.as_ref() == Some(&folder));
    let mount = if is_default || known {
        None
    } else {
        check_folder(&folder, home)?;
        mount_root(&folder)
    };
    let _one_at_a_time = SETTINGS.lock().map_err(|_| "state poisoned".to_string())?;
    let before = load_settings(path);
    if before.is_err() && path.exists() {
        let copy = path.with_extension("toml.bak");
        std::fs::copy(path, &copy).map_err(|e| e.to_string())?;
    }
    let mut settings = before.unwrap_or_default();
    settings.warn_above_gb = warn_above_gb;
    if is_default {
        settings.results_folder = None;
        settings.results_mount = None;
    } else if !known {
        settings.results_mount = mount;
        settings.results_folder = Some(folder);
    }
    save_settings(path, &settings)
}

/// Size and oldest file of the folder in use; an error when results are temporary.
#[tauri::command]
pub async fn results_usage(app: tauri::AppHandle) -> Result<FolderUsage, String> {
    let folder = app
        .state::<AppState>()
        .results
        .lock()
        .map_err(|_| "state poisoned".to_string())?
        .folder
        .clone()
        .ok_or_else(|| "results are kept in a temporary folder".to_string())?;
    // A large folder takes a while and must not hold up the window.
    tauri::async_runtime::spawn_blocking(move || measure(&folder))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;
    use tempfile::tempdir;

    #[test]
    fn settings_survive_a_round_trip_and_have_defaults() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("data").join("settings.toml");
        assert_eq!(load_settings(&path).unwrap(), ResultsSettings::default());
        let chosen = ResultsSettings {
            results_folder: Some(dir.path().join("runs")),
            results_mount: Some(PathBuf::from("/Volumes/Data")),
            warn_above_gb: 1.5,
            ..Default::default()
        };
        save_settings(&path, &chosen).unwrap();
        assert_eq!(load_settings(&path).unwrap(), chosen);
        fs::write(&path, "warn_above_gb = 5\n").unwrap();
        assert_eq!(load_settings(&path).unwrap().warn_above_gb, 5.0);
    }

    #[test]
    fn unreadable_settings_make_results_temporary_and_say_so() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        fs::write(&path, "warn_above_gb = \n").unwrap();
        let in_use = prepare(load_settings(&path), dir.path());
        assert!(in_use.folder.is_none());
        assert!(in_use.problem.contains("settings.toml"));
    }

    #[test]
    fn the_default_folder_is_created_and_a_chosen_one_must_exist() {
        let home = tempdir().unwrap();
        let in_use = prepare(Ok(ResultsSettings::default()), home.path());
        assert_eq!(in_use.folder, Some(home.path().join(DEFAULT_FOLDER_NAME)));
        assert!(home.path().join(DEFAULT_FOLDER_NAME).is_dir());

        let missing = home.path().join("drive").join("runs");
        let in_use = prepare(
            Ok(ResultsSettings {
                results_folder: Some(missing.clone()),
                ..Default::default()
            }),
            home.path(),
        );
        assert!(in_use.folder.is_none());
        assert!(in_use.problem.contains("not available"));
        assert!(!missing.exists());
    }

    #[test]
    fn the_limit_can_be_set_while_the_folder_is_missing() {
        let home = tempdir().unwrap();
        let path = home.path().join("data").join("settings.toml");
        let runs = home.path().join("runs");
        fs::create_dir(&runs).unwrap();
        update_settings(&path, home.path(), runs.clone(), 20.0).unwrap();
        fs::remove_dir(&runs).unwrap();
        update_settings(&path, home.path(), runs.clone(), 50.0).unwrap();
        let saved = load_settings(&path).unwrap();
        assert_eq!(saved.results_folder, Some(runs));
        assert_eq!(saved.warn_above_gb, 50.0);
        assert!(update_settings(&path, home.path(), home.path().join("other"), 50.0).is_err());
        assert!(update_settings(&path, home.path(), home.path().join("other"), f64::NAN).is_err());
        assert_eq!(load_settings(&path).unwrap(), saved);
    }

    #[test]
    fn settings_that_cannot_be_read_are_kept_as_a_copy() {
        let home = tempdir().unwrap();
        let path = home.path().join("settings.toml");
        fs::write(
            &path,
            "results_folder = \"/Volumes/Data/runs\"\nwarn_above_gb = \n",
        )
        .unwrap();
        let folder = home.path().join(DEFAULT_FOLDER_NAME);
        update_settings(&path, home.path(), folder, 5.0).unwrap();
        assert_eq!(load_settings(&path).unwrap().warn_above_gb, 5.0);
        let copy = fs::read_to_string(home.path().join("settings.toml.bak")).unwrap();
        assert!(copy.contains("/Volumes/Data/runs"));
    }

    #[cfg(unix)]
    #[test]
    fn a_mount_point_without_its_drive_is_not_used() {
        let home = tempdir().unwrap();
        let point = home.path().canonicalize().unwrap().join("mnt");
        fs::create_dir(&point).unwrap();
        let now = mount_root(&point).unwrap();
        assert!(point.starts_with(&now) && now != point);
        assert!(check_mounted(&point, Some(&now)).is_ok());
        assert!(check_mounted(&point, None).is_ok());
        let in_use = prepare(
            Ok(ResultsSettings {
                results_folder: Some(point.clone()),
                results_mount: Some(point),
                ..Default::default()
            }),
            home.path(),
        );
        assert!(in_use.folder.is_none());
        assert!(in_use.problem.contains("not connected"));
    }

    #[test]
    fn refuses_folders_that_hold_more_than_results() {
        let home = tempdir().unwrap();
        let runs = home.path().join("runs");
        fs::create_dir(&runs).unwrap();
        assert!(check_folder(&runs, home.path()).is_ok());
        assert_eq!(fs::read_dir(&runs).unwrap().count(), 0);
        assert!(check_folder(home.path(), home.path()).is_err());
        assert!(check_folder(home.path().parent().unwrap(), home.path()).is_err());
        assert!(check_folder(Path::new("runs"), home.path()).is_err());
        let file = home.path().join("file");
        fs::write(&file, b"x").unwrap();
        assert!(check_folder(&file, home.path()).is_err());
    }

    #[test]
    fn measures_size_and_oldest_file_without_following_links() {
        let outside = tempdir().unwrap();
        fs::write(outside.path().join("big"), vec![0u8; 5000]).unwrap();
        let root = tempdir().unwrap();
        assert_eq!(measure(root.path()).unwrap(), FolderUsage::default());

        let nested = root.path().join("run").join("results");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.path().join("run").join("new"), vec![0u8; 10]).unwrap();
        let old = nested.join("old");
        fs::write(&old, vec![0u8; 100]).unwrap();
        let then = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(then)
            .unwrap();
        let usage = measure(root.path()).unwrap();
        assert_eq!((usage.bytes, usage.files, usage.unreadable), (110, 2, 0));
        assert_eq!(usage.oldest_modified_ms, Some(1_000_000_000_000));

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path(), root.path().join("elsewhere")).unwrap();
            std::os::unix::fs::symlink(root.path(), nested.join("loop")).unwrap();
            assert!(measure(root.path()).unwrap().bytes < 5000);
        }
        assert!(measure(&root.path().join("missing")).is_err());
    }
}
