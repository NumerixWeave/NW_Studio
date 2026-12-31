//! The files that the user opens and saves.
//!
//! The dialogs run here, not in the webview, so that this module knows which files the user has
//! chosen. The webview can write to those only: a fault in the page, or text that slips into it
//! from a case or an assistant, cannot write anywhere else.

use std::collections::HashSet;
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri_plugin_dialog::DialogExt;

const YAML: [&str; 2] = ["yaml", "yml"];
/// The frontend compares with this text.
const FILE_CHANGED: &str = "The file was changed outside Studio.";
const NOT_CHOSEN: &str = "Studio saves only to a file that you have chosen.";

#[derive(Default)]
pub struct ChosenFiles(Mutex<HashSet<PathBuf>>);

impl ChosenFiles {
    fn add(&self, path: &Path) -> Result<(), String> {
        let mut files = self.0.lock().map_err(|_| "state poisoned".to_string())?;
        files.insert(path.to_path_buf());
        Ok(())
    }

    pub(crate) fn check(&self, path: &Path) -> Result<(), String> {
        let files = self.0.lock().map_err(|_| "state poisoned".to_string())?;
        files
            .contains(path)
            .then_some(())
            .ok_or(NOT_CHOSEN.to_string())
    }
}

/// Ask for a file. `save_as` is the proposed name for a new one.
#[cfg(not(feature = "scripted-dialogs"))]
fn ask(app: &tauri::AppHandle, save_as: Option<String>) -> Option<PathBuf> {
    let dialog = app.dialog().file().add_filter("YAML", &YAML);
    let picked = match save_as {
        Some(name) => dialog.set_file_name(name).blocking_save_file(),
        None => dialog.blocking_pick_file(),
    };
    picked.and_then(|path| path.into_path().ok())
}

/// Tests of the whole app cannot press buttons of the system. They name the file beforehand.
#[cfg(feature = "scripted-dialogs")]
fn ask(app: &tauri::AppHandle, _save_as: Option<String>) -> Option<PathBuf> {
    let _ = (app.dialog(), YAML);
    scripted_answer()
}

#[cfg(feature = "scripted-dialogs")]
pub(crate) fn scripted_answer() -> Option<PathBuf> {
    let script = std::env::var_os("STUDIO_DIALOG_SCRIPT")?;
    Some(std::fs::read_to_string(script).ok()?.trim().into()).filter(|p: &PathBuf| p.is_absolute())
}

async fn choose(
    app: tauri::AppHandle,
    chosen: tauri::State<'_, ChosenFiles>,
    save_as: Option<String>,
) -> Result<Option<String>, String> {
    // The dialog blocks its thread until the user has answered.
    let picked = tauri::async_runtime::spawn_blocking(move || ask(&app, save_as))
        .await
        .map_err(|e| e.to_string())?;
    let Some(path) = picked else {
        return Ok(None);
    };
    chosen.add(&path)?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn pick_document(
    app: tauri::AppHandle,
    chosen: tauri::State<'_, ChosenFiles>,
) -> Result<Option<String>, String> {
    choose(app, chosen, None).await
}

#[tauri::command]
pub async fn pick_save_path(
    app: tauri::AppHandle,
    chosen: tauri::State<'_, ChosenFiles>,
    name: String,
) -> Result<Option<String>, String> {
    choose(app, chosen, Some(name)).await
}

/// Read a UTF-8 document.
#[tauri::command]
pub fn read_text_file(path: String) -> Result<String, String> {
    std::fs::read_to_string(&path).map_err(|err| err.to_string())
}

/// Read the open file again, `None` when it is gone. Another program may have saved it in another
/// encoding, so bytes that are not UTF-8 are replaced, here and in the comparison before a write.
#[tauri::command]
pub fn read_open_file(path: String) -> Result<Option<String>, String> {
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

/// Write provider-rendered document text to a file that the user has chosen. With `expected`, a
/// file that has another text by now is left alone.
#[tauri::command]
pub fn write_text_file(
    chosen: tauri::State<'_, ChosenFiles>,
    path: String,
    contents: String,
    expected: Option<String>,
) -> Result<(), String> {
    chosen.check(Path::new(&path))?;
    write(Path::new(&path), &contents, expected.as_deref())
}

pub(crate) fn write(path: &Path, contents: &str, expected: Option<&str>) -> Result<(), String> {
    if let Some(expected) = expected {
        match std::fs::read(path) {
            Ok(now) if String::from_utf8_lossy(&now) != expected => return Err(FILE_CHANGED.into()),
            // Nothing is lost when the file is gone.
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(err.to_string()),
            _ => {}
        }
    }
    replace(path, contents).map_err(|err| err.to_string())
}

/// The file did not fit, which some drives say only when it is written out.
fn is_full(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded | ErrorKind::FileTooLarge
    )
}

/// Write beside the file and put the result in its place, so that a reader never sees half a
/// file and a full disk does not destroy the old one.
fn replace(path: &Path, contents: &str) -> std::io::Result<()> {
    let target = target_of(path)?;
    match partial_of(&target) {
        Ok(partial) => put(partial, &target, contents.as_bytes(), true),
        // Some folders let a user change a file but add none.
        Err(err) if err.kind() == ErrorKind::PermissionDenied => std::fs::write(&target, contents),
        Err(err) => Err(err),
    }
}

/// As [`replace`], but always the whole file or nothing. Without `may_replace`, a file that is
/// already there is left alone.
pub(crate) fn write_whole(path: &Path, contents: &[u8], may_replace: bool) -> std::io::Result<()> {
    let target = match may_replace {
        true => target_of(path)?,
        false => path.to_path_buf(),
    };
    put(partial_of(&target)?, &target, contents, may_replace)
}

fn target_of(path: &Path) -> std::io::Result<PathBuf> {
    // A link stays a link; the file that it names is replaced.
    let target = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    // Putting another file in its place needs no right to write to this one, so ask for it.
    match std::fs::OpenOptions::new().write(true).open(&target) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(err),
        _ => Ok(target),
    }
}

fn partial_of(target: &Path) -> std::io::Result<(File, PathBuf)> {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let partial = target.with_file_name(format!(".{name}.{}.partial", std::process::id()));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)?;
    Ok((file, partial))
}

fn put(
    (mut file, partial): (File, PathBuf),
    target: &Path,
    contents: &[u8],
    may_replace: bool,
) -> std::io::Result<()> {
    let done = file
        .write_all(contents)
        .and_then(|()| match file.sync_all() {
            // Not every network drive can do this.
            Err(err) if !is_full(&err) => Ok(()),
            done => done,
        })
        .and_then(|()| match target.metadata() {
            Ok(old) if may_replace => file.set_permissions(old.permissions()),
            _ => Ok(()),
        })
        // Some drives do not rename a file that is open.
        .map(|()| drop(file))
        .and_then(|()| match may_replace {
            true => std::fs::rename(&partial, target),
            false => put_new(&partial, target),
        });
    if done.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    done
}

/// A second name for a file is refused where the name is taken, which a plain rename is not.
fn put_new(partial: &Path, target: &Path) -> std::io::Result<()> {
    match std::fs::hard_link(partial, target) {
        Ok(()) => {
            let _ = std::fs::remove_file(partial);
            Ok(())
        }
        Err(_) => match target.symlink_metadata() {
            Ok(_) => Err(ErrorKind::AlreadyExists.into()),
            // Some drives know no second names.
            Err(err) if err.kind() == ErrorKind::NotFound => std::fs::rename(partial, target),
            Err(err) => Err(err),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn a_file_with_another_text_than_expected_is_left_alone() {
        let folder = tempdir().unwrap();
        let path = folder.path().join("case.yaml");
        write(&path, "one", Some("gone")).unwrap();
        write(&path, "two", Some("one")).unwrap();
        assert_eq!(write(&path, "mine", Some("one")), Err(FILE_CHANGED.into()));
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");
        fs::write(&path, b"caf\xe9").unwrap();
        let shown = path.to_string_lossy().into_owned();
        let seen = read_open_file(shown.clone()).unwrap().unwrap();
        write(&path, "four", Some(&seen)).unwrap();
        assert_eq!(read_open_file(format!("{shown}.gone")), Ok(None));
        write(&path, "three", None).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "three");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn only_a_chosen_file_can_be_written() {
        let chosen = ChosenFiles::default();
        chosen.add(Path::new("/cases/a.yaml")).unwrap();
        assert!(chosen.check(Path::new("/cases/a.yaml")).is_ok());
        for other in [
            "/cases/b.yaml",
            "/cases",
            "/cases/../cases/a.yaml",
            "a.yaml",
        ] {
            assert!(chosen.check(Path::new(other)).is_err(), "{other}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_and_permissions_stay() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let folder = tempdir().unwrap();
        let (real, link) = (
            folder.path().join("real.yaml"),
            folder.path().join("a.yaml"),
        );
        fs::write(&real, "one").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        symlink(&real, &link).unwrap();
        write(&link, "two", Some("one")).unwrap();
        assert_eq!(fs::read_to_string(&real).unwrap(), "two");
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o640);
        fs::set_permissions(&real, fs::Permissions::from_mode(0o440)).unwrap();
        assert!(write(&real, "three", None).is_err());
        assert_eq!(fs::read_to_string(&real).unwrap(), "two");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    }
}
