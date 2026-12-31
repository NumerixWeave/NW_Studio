//! Pictures, films and tables of results, as files where the user wants them.
//!
//! As with documents, the dialogs run here. The window gets a number for the place that the user
//! has chosen, and never names a file or folder itself.

use serde::Serialize;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::ipc::{InvokeBody, Request};
#[cfg(not(feature = "scripted-dialogs"))]
use tauri_plugin_dialog::DialogExt;

const NOT_CHOSEN: &str = "Studio saves pictures only where you have chosen.";
const NO_PNG: &str = "This is not a whole PNG picture. Nothing was saved.";
const MAX_NAME: usize = 80;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Place {
    /// `may_replace` when the file was there and the dialog has asked about it.
    File { path: PathBuf, may_replace: bool },
    /// For pictures `name_0001.png`, `name_0002.png` and so on.
    Folder { path: PathBuf, name: String },
}

impl Place {
    /// Write a picture, film or table and give back the name of its file. `number` counts the pictures of a
    /// series.
    pub(crate) fn write(&self, number: u32, bytes: &[u8]) -> Result<String, String> {
        let (path, may_replace) = match self {
            Self::File { path, may_replace } => (path.clone(), *may_replace),
            Self::Folder { path, name } => (path.join(format!("{name}_{number:04}.png")), false),
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        match crate::documents::write_whole(&path, bytes, may_replace) {
            Ok(()) => Ok(name.into_owned()),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => Err(taken(&name)),
            Err(err) => Err(format!("\"{name}\" was not saved: {err}")),
        }
    }
}

/// The place that was chosen last, and its number.
#[derive(Default)]
pub struct ChosenPlace(Mutex<(u32, Option<Place>)>);

#[derive(Debug, Serialize)]
pub struct Chosen {
    pub id: u32,
    /// Of the file or folder, without the folders above it.
    pub name: String,
}

impl ChosenPlace {
    fn lock(&self) -> MutexGuard<'_, (u32, Option<Place>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, place: Place) -> Chosen {
        let (Place::File { path, .. } | Place::Folder { path, .. }) = &place;
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy().into_owned();
        let mut chosen = self.lock();
        *chosen = (chosen.0.wrapping_add(1), Some(place));
        Chosen { id: chosen.0, name }
    }

    /// Hand the place over to somebody who writes there while the user may choose another one.
    pub(crate) fn take(&self, id: u32) -> Result<Place, String> {
        let mut chosen = self.lock();
        let place = match chosen.0 == id {
            true => chosen.1.take(),
            false => None,
        };
        place.ok_or_else(|| NOT_CHOSEN.into())
    }

    /// Write a picture and give back the name of its file. A file is chosen for one picture only.
    fn save(&self, id: u32, number: u32, bytes: &[u8]) -> Result<String, String> {
        if !is_png(bytes) {
            return Err(NO_PNG.into());
        }
        let place = {
            let mut chosen = self.lock();
            match &chosen.1 {
                Some(Place::File { .. }) if chosen.0 == id => chosen.1.take(),
                Some(place) if chosen.0 == id => Some(place.clone()),
                _ => None,
            }
        };
        place.ok_or(NOT_CHOSEN)?.write(number, bytes)
    }
}

fn taken(name: &str) -> String {
    format!("There is already a file \"{name}\". It was not changed.")
}

/// The parts of a PNG from its first to its last byte, so that a cut-off picture is refused. The
/// colours in it are not checked.
fn is_png(bytes: &[u8]) -> bool {
    let Some(mut rest) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    let mut kinds: Vec<&[u8]> = Vec::new();
    while let Some((length, after)) = rest.split_first_chunk::<4>() {
        let length = u32::from_be_bytes(*length) as usize;
        // The kind, the content and a checksum.
        let (Some(kind), Some(next)) = (after.get(..4), after.get(length.saturating_add(8)..))
        else {
            return false;
        };
        if kinds.is_empty() && (kind != b"IHDR" || length != 13) {
            return false;
        }
        kinds.push(kind);
        rest = next;
        if kind == b"IEND" {
            break;
        }
    }
    rest.is_empty() && kinds.contains(&b"IDAT".as_slice()) && kinds.last() == Some(&&b"IEND"[..])
}

/// Names come from the index of a run, so only letters, digits, `-` and `_` are kept.
fn plain(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' => c,
            _ => '_',
        })
        .take(MAX_NAME)
        .collect();
    match kept.trim_matches('_') {
        "" => "picture".into(),
        kept => kept.into(),
    }
}

/// Some systems do not add the ending. The dialog has not asked about the name with it, so that
/// file must be new.
fn file_place(path: PathBuf, ending: &str) -> Result<Place, String> {
    if (path.extension()).is_some_and(|own| own.eq_ignore_ascii_case(ending)) {
        let may_replace = path.exists();
        return Ok(Place::File { path, may_replace });
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{ending}"));
    let path = path.with_file_name(&name);
    if path.symlink_metadata().is_ok() {
        return Err(taken(&name.to_string_lossy()));
    }
    Ok(Place::File {
        path,
        may_replace: false,
    })
}

/// A name that no numbered picture in the folder has yet: `name`, `name_2`, `name_3` and so on.
fn folder_place(path: PathBuf, name: &str) -> Result<Place, String> {
    let entries = std::fs::read_dir(&path).map_err(|err| err.to_string())?;
    let there: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase())
        .collect();
    let is_taken = |name: &str| {
        let start = format!("{}_", name.to_ascii_lowercase());
        there.iter().any(|file| {
            (file.strip_prefix(&start))
                .and_then(|rest| rest.strip_suffix(".png"))
                .is_some_and(|number| number.bytes().all(|b| b.is_ascii_digit()))
        })
    };
    let mut free = name.to_string();
    let mut n = 2;
    while is_taken(&free) {
        free = format!("{name}_{n}");
        n += 1;
    }
    Ok(Place::Folder { path, name: free })
}

#[cfg(not(feature = "scripted-dialogs"))]
fn ask(app: &tauri::AppHandle, name: &str, ending: Option<&str>) -> Option<PathBuf> {
    let dialog = app.dialog().file();
    let picked = match ending {
        Some(ending) => dialog
            .add_filter(ending.to_uppercase(), &[ending])
            .set_file_name(format!("{name}.{ending}"))
            .blocking_save_file(),
        None => dialog.blocking_pick_folder(),
    };
    picked.and_then(|path| path.into_path().ok())
}

#[cfg(feature = "scripted-dialogs")]
fn ask(_app: &tauri::AppHandle, _name: &str, _ending: Option<&str>) -> Option<PathBuf> {
    crate::documents::scripted_answer()
}

/// Ask for a file with this ending, or without one for the folder of a series.
async fn choose(
    app: tauri::AppHandle,
    chosen: tauri::State<'_, ChosenPlace>,
    name: String,
    ending: Option<&'static str>,
) -> Result<Option<Chosen>, String> {
    let name = plain(&name);
    // The dialog blocks its thread until the user has answered.
    let place = tauri::async_runtime::spawn_blocking(move || {
        let picked = ask(&app, &name, ending);
        picked
            .map(|path| match ending {
                None => folder_place(path, &name),
                Some(ending) => file_place(path, ending),
            })
            .transpose()
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(place.map(|place| chosen.set(place)))
}

/// Ask for the file of one picture; `None` when the user gives up.
#[tauri::command]
pub async fn pick_picture_file(
    app: tauri::AppHandle,
    chosen: tauri::State<'_, ChosenPlace>,
    name: String,
) -> Result<Option<Chosen>, String> {
    choose(app, chosen, name, Some("png")).await
}

/// Ask for the file of a film.
#[tauri::command]
pub async fn pick_film_file(
    app: tauri::AppHandle,
    chosen: tauri::State<'_, ChosenPlace>,
    name: String,
) -> Result<Option<Chosen>, String> {
    choose(app, chosen, name, Some("mp4")).await
}

/// Ask for the file of a table.
#[tauri::command]
pub async fn pick_table_file(
    app: tauri::AppHandle,
    chosen: tauri::State<'_, ChosenPlace>,
    name: String,
) -> Result<Option<Chosen>, String> {
    choose(app, chosen, name, Some("csv")).await
}

/// Ask for the folder of a series.
#[tauri::command]
pub async fn pick_picture_folder(
    app: tauri::AppHandle,
    chosen: tauri::State<'_, ChosenPlace>,
    name: String,
) -> Result<Option<Chosen>, String> {
    choose(app, chosen, name, None).await
}

/// The body of the request is the PNG. Its headers `picture-place` and `picture-number` say where
/// it goes.
#[tauri::command(async)]
pub fn save_picture(
    request: Request<'_>,
    chosen: tauri::State<'_, ChosenPlace>,
) -> Result<String, String> {
    let header = |name: &str| -> Result<u32, String> {
        let text = request.headers().get(name).and_then(|x| x.to_str().ok());
        text.and_then(|text| text.parse().ok())
            .ok_or_else(|| format!("The header {name} is missing."))
    };
    let (id, number) = (header("picture-place")?, header("picture-number")?);
    match request.body() {
        InvokeBody::Raw(bytes) => chosen.save(id, number, bytes),
        // Windows that cannot send bytes send a list of numbers.
        InvokeBody::Json(list) => {
            let bytes: Vec<u8> = serde::Deserialize::deserialize(list).map_err(|_| NO_PNG)?;
            chosen.save(id, number, &bytes)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    fn png(content: &[u8]) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, content) in [(b"IHDR", &[1; 13][..]), (b"IDAT", content), (b"IEND", &[])] {
            bytes.extend((content.len() as u32).to_be_bytes());
            bytes.extend(kind);
            bytes.extend(content);
            bytes.extend([0; 4]);
        }
        bytes
    }

    fn files(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn only_a_whole_png_is_written() {
        let folder = tempdir().unwrap();
        let path = folder.path().join("a.png");
        fs::write(&path, "old").unwrap();
        let whole = png(b"colours");
        let mut longer = whole.clone();
        longer.push(0);
        let without_colours = [&whole[..33], &whole[whole.len() - 12..]].concat();
        let chosen = ChosenPlace::default();
        let id = chosen.set(file_place(path.clone(), "png").unwrap()).id;
        for bytes in [
            &b""[..],
            b"<svg/>",
            &whole[..8],
            &whole[..whole.len() - 1],
            &whole[..whole.len() - 12],
            &longer,
            &without_colours,
        ] {
            assert_eq!(chosen.save(id, 1, bytes), Err(NO_PNG.into()));
        }
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(chosen.save(id, 1, &whole), Ok("a.png".into()));
        assert_eq!(fs::read(&path).unwrap(), whole);
        assert_eq!(files(folder.path()), ["a.png"]);
    }

    #[test]
    fn a_picture_goes_only_to_the_place_chosen_last_and_a_file_is_written_once() {
        let folder = tempdir().unwrap();
        let chosen = ChosenPlace::default();
        assert_eq!(chosen.save(0, 1, &png(b"")), Err(NOT_CHOSEN.into()));
        let first = chosen.set(file_place(folder.path().join("a.png"), "png").unwrap());
        let second = chosen.set(file_place(folder.path().join("b.png"), "png").unwrap());
        assert_eq!(second.name, "b.png");
        assert_eq!(chosen.save(first.id, 1, &png(b"")), Err(NOT_CHOSEN.into()));
        chosen.save(second.id, 1, &png(b"")).unwrap();
        assert_eq!(chosen.save(second.id, 1, &png(b"")), Err(NOT_CHOSEN.into()));
        assert_eq!(files(folder.path()), ["b.png"]);
        let third = chosen.set(file_place(folder.path().join("c.png"), "png").unwrap());
        assert!(chosen.take(second.id).is_err());
        chosen.take(third.id).unwrap().write(1, b"film").unwrap();
        assert!(chosen.take(third.id).is_err());
    }

    #[test]
    fn a_file_that_the_dialog_did_not_ask_about_is_left_alone() {
        let folder = tempdir().unwrap();
        let path = folder.path().join("a.png");
        let chosen = ChosenPlace::default();
        let id = chosen.set(file_place(path.clone(), "png").unwrap()).id;
        // Another program is faster.
        fs::write(&path, "theirs").unwrap();
        assert!(chosen
            .save(id, 1, &png(b""))
            .unwrap_err()
            .contains("already"));
        // Without the ending, the dialog has asked about another name.
        assert!(file_place(folder.path().join("a"), "png").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"theirs");
        assert_eq!(files(folder.path()), ["a.png"]);
        let other = file_place(folder.path().join("b.1"), "png").unwrap();
        assert_eq!(chosen.set(other).name, "b.1.png");
        let film = file_place(folder.path().join("a.png"), "mp4").unwrap();
        assert_eq!(chosen.set(film).name, "a.png.mp4");
    }

    #[test]
    fn a_series_takes_a_free_name_and_replaces_nothing() {
        let folder = tempdir().unwrap();
        for name in ["Stress_0007.PNG", "stress_2_0001.png", "stress_3_old.png"] {
            fs::write(folder.path().join(name), "old").unwrap();
        }
        let place = folder_place(folder.path().into(), "stress").unwrap();
        let chosen = ChosenPlace::default();
        let id = chosen.set(place).id;
        for number in [1, 2, 12345] {
            chosen.save(id, number, &png(b"")).unwrap();
        }
        assert!(chosen.save(id, 2, &png(b"new")).is_err());
        assert_eq!(
            fs::read(folder.path().join("stress_3_0002.png")).unwrap(),
            png(b"")
        );
        let mut expected = vec!["Stress_0007.PNG", "stress_2_0001.png"];
        expected.extend([
            "stress_3_0001.png",
            "stress_3_0002.png",
            "stress_3_12345.png",
        ]);
        expected.push("stress_3_old.png");
        assert_eq!(files(folder.path()), expected);
    }

    #[test]
    fn a_proposed_name_cannot_lead_to_another_folder() {
        assert_eq!(plain("../../a b/ü.stress"), "a_b___stress");
        assert_eq!(plain("/.."), "picture");
        assert_eq!(plain(&"x".repeat(500)).len(), MAX_NAME);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_takes_no_files_keeps_the_old_picture_whole() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempdir().unwrap();
        let path = folder.path().join("a.png");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(folder.path(), fs::Permissions::from_mode(0o555)).unwrap();
        let chosen = ChosenPlace::default();
        let id = chosen.set(file_place(path.clone(), "png").unwrap()).id;
        let done = chosen.save(id, 1, &png(b""));
        fs::set_permissions(folder.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(done.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }
}
