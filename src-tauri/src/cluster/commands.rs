//! The commands of the window. Only the user reaches them, by clicks.

use serde::Serialize;
use std::future::Future;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};

use super::answers::{Check, Target};
use super::bundle::Tools;
use super::work::{
    own_jobs, Clusters, FetchOffer, Fetching, Jobs, Looked, Outcome, Setting, Shown, Source, Take,
    Wanted,
};
use crate::blender::{ask, change};
use crate::documents::ChosenFiles;
use crate::results::{load_settings, ClusterProgram};
use crate::{folders, workspace, AppState};

const FOLDER: &str = "cluster";

/// What the settings say, for the window.
#[derive(Debug, Serialize)]
pub struct ClusterSettings {
    pub program: Option<String>,
    pub words: Vec<String>,
    pub folder: Option<String>,
    /// Jobs of this Studio that would no longer be listed after a change.
    pub own_jobs: usize,
}

/// Remove what earlier plans left behind.
pub fn clean_up(app: &AppHandle) {
    let done = setting(app).and_then(|setting| app.state::<Clusters>().clean_up(&setting));
    if let Err(problem) = done {
        eprintln!("[cluster] nothing was cleaned up: {problem}");
    }
}

fn data(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(data(app)?.join("settings.toml"))
}

fn setting(app: &AppHandle) -> Result<Setting, String> {
    let state = app.state::<AppState>();
    let results = state.results.lock().map_err(|_| "state poisoned")?;
    Ok(Setting {
        data: data(app)?.join(FOLDER),
        results: results.folder.clone(),
        chosen: load_settings(&settings_file(app)?)?.cluster,
        tools: None,
    })
}

/// The same with the NumerixWeave that packs cases. It takes longer: folders may be on a drive that does
/// not answer.
async fn setting_with_tools(app: &AppHandle) -> Result<Setting, String> {
    let mut setting = setting(app)?;
    if let Ok(workspace) = workspace::discover(&data(app)?) {
        let name = format!("{}{}", super::bundle::PROGRAM, std::env::consts::EXE_SUFFIX);
        setting.tools = Some(Tools {
            program: workspace.python.with_file_name(name),
            readable: folders::prepare_for_start(app, &workspace).await.folders,
        });
    }
    Ok(setting)
}

/// An answer waits for the thread of the window, which waits for the end of the programs when Studio
/// ends. So there is no answer then.
async fn unless_over<T>(clusters: &Clusters, work: impl Future<Output = T>) -> T {
    let done = work.await;
    if clusters.is_over() {
        std::future::pending::<()>().await;
    }
    done
}

/// The dialog blocks its thread until the user has answered.
async fn picked(app: &AppHandle, is_folder: bool) -> Result<Option<PathBuf>, String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || ask(&app, is_folder))
        .await
        .map_err(|e| e.to_string())
}

fn check_program(path: &Path) -> Result<(), String> {
    let found = path
        .metadata()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    #[cfg(unix)]
    let can_run = std::os::unix::fs::PermissionsExt::mode(&found.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let can_run = true;
    match found.is_file() && can_run {
        true => Ok(()),
        false => Err(format!("{} is not a program.", path.display())),
    }
}

/// Only plain words, such as the name of a group of commands.
fn check_words(words: &[String]) -> Result<(), String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || ['-', '_', '.'].contains(&c);
    let is_plain = |word: &String| {
        (1..=60).contains(&word.len()) && !word.starts_with('-') && word.chars().all(plain)
    };
    match words.len() <= 5 && words.iter().all(is_plain) {
        true => Ok(()),
        false => Err("Up to five words of letters, digits, -, _ and . can stand there.".into()),
    }
}

#[tauri::command]
pub fn cluster_settings(app: AppHandle) -> Result<ClusterSettings, String> {
    let chosen = load_settings(&settings_file(&app)?)?.cluster;
    let text = |path: &PathBuf| path.to_string_lossy().into_owned();
    Ok(ClusterSettings {
        program: chosen.as_ref().map(|chosen| text(&chosen.program)),
        folder: (chosen.as_ref()).and_then(|chosen| chosen.folder.as_ref().map(text)),
        own_jobs: own_jobs(&setting(&app)?),
        words: chosen.map(|chosen| chosen.arguments).unwrap_or_default(),
    })
}

/// Ask for the program. The window cannot name one.
#[tauri::command]
pub async fn pick_cluster_program(app: AppHandle) -> Result<(), String> {
    let Some(program) = picked(&app, false).await? else {
        return Ok(());
    };
    check_program(&program)?;
    change(&settings_file(&app)?, |settings| {
        let before = settings.cluster.take();
        settings.cluster = Some(ClusterProgram {
            program,
            arguments: (before.as_ref()).map_or_else(Vec::new, |known| known.arguments.clone()),
            folder: before.and_then(|known| known.folder),
        });
    })
}

/// Ask for the folder in which the program starts.
#[tauri::command]
pub async fn pick_cluster_folder(app: AppHandle) -> Result<(), String> {
    let Some(folder) = picked(&app, true).await? else {
        return Ok(());
    };
    change(&settings_file(&app)?, |settings| {
        if let Some(chosen) = &mut settings.cluster {
            chosen.folder = Some(folder);
        }
    })
}

/// Start the program in a folder of Studio again, as before one was chosen.
#[tauri::command]
pub fn clear_cluster_folder(app: AppHandle) -> Result<(), String> {
    change(&settings_file(&app)?, |settings| {
        if let Some(chosen) = &mut settings.cluster {
            chosen.folder = None;
        }
    })
}

#[tauri::command]
pub fn save_cluster_words(app: AppHandle, words: Vec<String>) -> Result<(), String> {
    check_words(&words)?;
    change(&settings_file(&app)?, |settings| {
        if let Some(chosen) = &mut settings.cluster {
            chosen.arguments = words;
        }
    })
}

/// Use no clusters any more. Jobs on them go on.
#[tauri::command]
pub fn remove_cluster_program(app: AppHandle) -> Result<(), String> {
    change(&settings_file(&app)?, |settings| settings.cluster = None)
}

#[tauri::command]
pub async fn cluster_targets(
    app: AppHandle,
    clusters: State<'_, Clusters>,
) -> Result<Vec<Target>, String> {
    unless_over(&clusters, clusters.targets(&setting(&app)?)).await
}

#[tauri::command]
pub async fn cluster_check(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    target: String,
) -> Result<Check, String> {
    unless_over(&clusters, clusters.check(&setting(&app)?, &target)).await
}

/// Why the open case cannot be sent; nothing when it can.
#[tauri::command]
pub async fn cluster_case_problem(
    app: AppHandle,
    clusters: State<'_, Clusters>,
) -> Result<Option<String>, String> {
    let setting = setting_with_tools(&app).await?;
    Ok(unless_over(&clusters, clusters.case_problem(&setting)).await)
}

/// Ask for a folder that is sent as it is.
#[tauri::command]
pub async fn pick_folder_to_send(
    app: AppHandle,
    clusters: State<'_, Clusters>,
) -> Result<Option<String>, String> {
    let folder = picked(&app, true).await?;
    Ok(folder.map(|folder| {
        let shown = folder.to_string_lossy().into_owned();
        clusters.choose_folder(folder);
        shown
    }))
}

#[tauri::command]
pub async fn cluster_plan(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    files: State<'_, ChosenFiles>,
    wanted: Wanted,
) -> Result<Shown, String> {
    let setting = match &wanted.source {
        Source::Case { path, .. } => {
            files.check(path)?;
            setting_with_tools(&app).await?
        }
        Source::Folder { .. } => setting(&app)?,
    };
    unless_over(&clusters, clusters.plan(&setting, wanted)).await
}

/// After the click of the user on the plan with this digest.
#[tauri::command]
pub async fn cluster_submit(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    digest: String,
) -> Result<Outcome, String> {
    unless_over(&clusters, clusters.submit(&setting(&app)?, &digest)).await
}

#[tauri::command]
pub async fn cluster_ask_again(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    key: String,
) -> Result<Outcome, String> {
    unless_over(&clusters, clusters.ask_again(&setting(&app)?, &key)).await
}

#[tauri::command]
pub fn cluster_set_aside(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    key: String,
) -> Result<(), String> {
    clusters.set_aside(&setting(&app)?, &key)
}

#[tauri::command]
pub fn cluster_dismiss(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    key: String,
) -> Result<(), String> {
    clusters.dismiss(&setting(&app)?, &key)
}

#[tauri::command]
pub async fn cluster_stop_sending(clusters: State<'_, Clusters>) -> Result<(), String> {
    unless_over(&clusters, clusters.stop_sending()).await;
    Ok(())
}

#[tauri::command]
pub async fn cluster_jobs(app: AppHandle, clusters: State<'_, Clusters>) -> Result<Jobs, String> {
    unless_over(&clusters, clusters.jobs(&setting(&app)?)).await
}

#[tauri::command]
pub async fn cluster_look(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    id: String,
) -> Result<Looked, String> {
    unless_over(&clusters, clusters.look(&setting(&app)?, &id)).await
}

#[tauri::command]
pub async fn cluster_log(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    id: String,
    errors: bool,
) -> Result<Option<String>, String> {
    unless_over(&clusters, clusters.log(&setting(&app)?, &id, errors)).await
}

#[tauri::command]
pub async fn cluster_cancel(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    id: String,
) -> Result<(), String> {
    unless_over(&clusters, clusters.cancel(&setting(&app)?, &id)).await
}

#[tauri::command]
pub async fn cluster_fetch_offer(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    id: String,
) -> Result<FetchOffer, String> {
    unless_over(&clusters, clusters.fetch_offer(&setting(&app)?, &id)).await
}

/// Fetch the results of a job, at most so many bytes, and give back the name of the new run.
#[tauri::command]
pub async fn cluster_fetch(
    app: AppHandle,
    clusters: State<'_, Clusters>,
    id: String,
    most_bytes: u64,
    anew: bool,
    take: Take,
) -> Result<String, String> {
    let setting = setting(&app)?;
    let work = async {
        let jobs = clusters.jobs(&setting).await?.jobs;
        let job = jobs.into_iter().map(|entry| entry.job);
        let job = job.into_iter().find(|job| job.id == id);
        let job = job.ok_or("The cluster program does not know this job any more.")?;
        clusters.fetch(&setting, &job, most_bytes, anew, take).await
    };
    unless_over(&clusters, work).await
}

#[tauri::command]
pub fn cluster_fetching(clusters: State<'_, Clusters>) -> Option<Fetching> {
    clusters.fetching()
}

#[tauri::command]
pub async fn cluster_stop_fetching(clusters: State<'_, Clusters>) -> Result<(), String> {
    unless_over(&clusters, clusters.stop_fetching()).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_words_stand_before_a_command() {
        let check =
            |words: &[&str]| check_words(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
        assert!(check(&[]).is_ok() && check(&["api", "v1.2"]).is_ok());
        for bad in ["", "-x", "a b", "a;b", "$(x)", "a/b", "ä"] {
            assert!(check(&[bad]).is_err(), "{bad}");
        }
        assert!(check(&["a"; 6]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_or_a_plain_file_is_no_program() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("text");
        std::fs::write(&file, "x").unwrap();
        assert!(check_program(folder.path()).is_err());
        assert!(check_program(&file).is_err());
        assert!(check_program(&folder.path().join("gone")).is_err());
        assert!(check_program(Path::new("/bin/sh")).is_ok());
    }
}
