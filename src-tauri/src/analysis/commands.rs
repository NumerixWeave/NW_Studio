//! What the window asks about the analyses of a run.

use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use tauri::ipc::{Channel, Response};
use tauri::Manager;
#[cfg(not(feature = "scripted-dialogs"))]
use tauri_plugin_dialog::DialogExt;

use super::compare;
use super::crack_tables::{cracks_in, in_step, Found};
use super::cracks;
use super::curves::{self, Asked};
use super::follow::{follow, Followed, Following};
use super::job::{Job, Jobs, Progress, Stop};
use super::mesh_error;
use super::paths::GoOn;
use super::question::{self, Facts, Question};
use super::selection::{Kind, Selection};
use super::series::Series;
use super::toughness;
use super::values::alive;
use crate::pictures::{ChosenPlace, Place};
use crate::view::field::own;
use crate::view::index::Shape;
use crate::view::open::{with_run_in, with_two_runs, Opened, Views, Wanted, MAX_TRIANGLES};
use crate::view::surface::Cut;

fn views_of_window(app: &tauri::AppHandle) -> &Views {
    app.state::<Views>().inner()
}

fn views_of_job(app: &tauri::AppHandle) -> &Views {
    &app.state::<Jobs>().inner().views
}

/// What the picture shows, which is where a selection is to be seen.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Seen {
    pub step: u64,
    pub cut: Option<Cut>,
    pub without_eroded: bool,
    /// Axis and place of a layer of a grid.
    pub layer: Option<(usize, usize)>,
}

/// How many are selected, and how many of these the run has taken out by this step, in 32 bits each;
/// then a byte for each corner of the drawn faces, or for each cell of the layer: 1 where it is
/// selected.
pub(super) fn selected(
    run: &Opened,
    selection: &Selection,
    seen: &Seen,
) -> Result<Vec<u8>, String> {
    let found = run.selected(selection)?;
    let marks = &found.marks;
    let gone = match alive(&run.results, seen.step, selection.of)? {
        Some(alive) => (marks.iter().zip(&alive))
            .filter(|(is_in, alive)| **is_in && !**alive)
            .count(),
        None => 0,
    };
    let mut bytes = Vec::new();
    bytes.extend((found.count() as u32).to_le_bytes());
    bytes.extend((gone as u32).to_le_bytes());
    match &run.results.shape {
        Shape::Grid(grid) => {
            let [_, ny, nz] = grid.shape;
            let (axis, place) = seen.layer.ok_or("A grid is shown in layers.")?;
            let (columns, rows) = grid.layer(axis, place)?;
            for row in 0..rows {
                for column in 0..columns {
                    let [x, y, z] = [
                        [place, column, row],
                        [column, place, row],
                        [column, row, place],
                    ][axis];
                    bytes.push(u8::from(marks[(x * ny + y) * nz + z]));
                }
            }
        }
        Shape::Mesh(_) => {
            let (surface, _) = run.faces(seen.cut, seen.without_eroded.then_some(seen.step))?;
            for (corners, owner) in surface.corners.iter().zip(&surface.owner) {
                bytes.extend(match selection.of {
                    Kind::Elements => [u8::from(marks[*owner as usize]); 4],
                    Kind::Nodes => own(corners).map(|node| u8::from(marks[node as usize])),
                });
            }
        }
    }
    Ok(bytes)
}

#[tauri::command]
pub async fn analysis_select(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    selection: Selection,
    seen: Seen,
) -> Result<Response, String> {
    let bytes = with_run_in(views_of_window, app, run_id, Some(version), move |run| {
        selected(run, &selection, &seen)
    });
    bytes.await.map(Response::new)
}

/// Bytes that a curve would read, about, so that the window can ask before a long work.
#[tauri::command]
pub async fn analysis_size(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    asked: Asked,
) -> Result<u64, String> {
    with_run_in(views_of_window, app, run_id, Some(version), move |run| {
        curves::size(run, &asked)
    })
    .await
}

/// One curve at a time: a new one ends the one before.
#[tauri::command]
pub async fn analysis_curve(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Jobs>,
    run_id: String,
    version: String,
    asked: Asked,
    progress: Channel<Progress>,
) -> Result<Series, String> {
    in_background(app, &jobs, run_id, version, move |run, is_stopped| {
        let tell = |news| {
            let _ = progress.send(news);
        };
        curves::curve(run, &asked, is_stopped, tell)
    })
    .await
}

/// Work on the copy of the run that is there for it, after the end of the work before.
async fn in_background<T: Send + 'static>(
    app: tauri::AppHandle,
    jobs: &Jobs,
    run_id: String,
    version: String,
    work: impl FnOnce(&Opened, Stop) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let turn = jobs.begin().await;
    let number = turn.number;
    let handle = app.clone();
    let done = with_run_in(views_of_job, app, run_id, Some(version), move |run| {
        let jobs = handle.state::<Jobs>();
        let is_stopped = || jobs.is_stopped(number);
        // A stop before the run was opened could not end the reading.
        if is_stopped() {
            return Err("Stopped.".into());
        }
        work(run, &is_stopped)
    });
    let done = done.await;
    // Gives the memory back.
    jobs.views.close();
    done.map_err(|problem| match jobs.is_stopped(number) {
        true => "Stopped.".into(),
        false => problem,
    })
}

/// Work on the run of the window that ends when the window no longer waits for it.
async fn search<T: Send + 'static>(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    work: impl FnOnce(&Opened, GoOn) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let handle = app.clone();
    let ended = app.state::<Jobs>().searches_ended();
    with_run_in(views_of_window, app, run_id, Some(version), move |run| {
        let jobs = handle.state::<Jobs>();
        work(run, &|| match jobs.searches_ended() == ended {
            true => run.results.go_on(),
            false => Err("Stopped.".into()),
        })
    })
    .await
}

pub(super) fn cracks_of(
    run: &Opened,
    asked: cracks::Asked,
    step: u64,
    go_on: GoOn,
) -> Result<Found, String> {
    go_on()?;
    let mut found = in_step(&run.results, &*run.solid()?, &asked, step, go_on)?;
    let faces = std::mem::take(&mut found.faces);
    *run.cracks.lock().unwrap_or_else(PoisonError::into_inner) = Some((asked, step, faces));
    Ok(found)
}

/// The cracks of one step, with the definition of each number.
#[tauri::command]
pub async fn analysis_cracks(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    asked: cracks::Asked,
    step: u64,
) -> Result<Found, String> {
    let work = move |run: &Opened, go_on: GoOn| cracks_of(run, asked, step, go_on);
    search(app, run_id, version, work).await
}

/// The faces around the cracks of a step, each with the place of its crack in the list and its number.
fn faces_of(
    run: &Opened,
    asked: &cracks::Asked,
    step: u64,
    go_on: GoOn,
) -> Result<Vec<(u32, u32)>, String> {
    let known = match &*run.cracks.lock().unwrap_or_else(PoisonError::into_inner) {
        Some((of, at, faces)) if of == asked && *at == step => Some(faces.clone()),
        _ => None,
    };
    let faces = match known {
        Some(faces) => faces,
        None => {
            cracks_in(&run.results, &*run.solid()?, asked, step, go_on)?
                .0
                .faces
        }
    };
    if faces.len() > MAX_TRIANGLES / 2 {
        return Err(format!(
            "These cracks have {} faces, too many to be drawn.",
            faces.len()
        ));
    }
    Ok(faces)
}

/// The number of faces around the cracks of a step; for each the place of its crack in the list, in 32
/// bits; then x, y and z of its four corners. A triangle has its last one twice.
pub(super) fn crack_faces(
    run: &Opened,
    asked: &cracks::Asked,
    step: u64,
    go_on: GoOn,
) -> Result<Vec<u8>, String> {
    let faces = faces_of(run, asked, step, go_on)?;
    let solid = run.solid()?;
    let mut bytes = Vec::with_capacity(4 + 52 * faces.len());
    bytes.extend((faces.len() as u32).to_le_bytes());
    for (crack, _) in &faces {
        bytes.extend(crack.to_le_bytes());
    }
    for x in faces
        .iter()
        .flat_map(|(_, face)| solid.face(*face))
        .flatten()
    {
        bytes.extend((x as f32).to_le_bytes());
    }
    Ok(bytes)
}

/// The nodes at the corners of the same faces.
pub(crate) fn crack_corners(
    run: &Opened,
    asked: &cracks::Asked,
    step: u64,
) -> Result<Vec<[u32; 4]>, String> {
    let faces = faces_of(run, asked, step, &|| run.results.go_on())?;
    let solid = run.solid()?;
    Ok((faces.iter().map(|(_, face)| solid.face_nodes(*face))).collect())
}

#[tauri::command]
pub async fn analysis_crack_faces(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    asked: cracks::Asked,
    step: u64,
) -> Result<Response, String> {
    let work = move |run: &Opened, go_on: GoOn| crack_faces(run, &asked, step, go_on);
    search(app, run_id, version, work).await.map(Response::new)
}

/// Ends the searches for the cracks of single steps, which fail then. Curves go on.
#[tauri::command]
pub fn analysis_stop_cracks(jobs: tauri::State<'_, Jobs>) {
    jobs.end_searches();
}

/// The cracks of all steps. Like a curve, it ends the work before.
#[tauri::command]
pub async fn analysis_follow_cracks(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Jobs>,
    run_id: String,
    version: String,
    asked: Following,
    progress: Channel<Progress>,
) -> Result<Followed, String> {
    in_background(app, &jobs, run_id, version, move |run, is_stopped| {
        let tell = |news| {
            let _ = progress.send(news);
        };
        follow(&run.results, &*run.solid()?, &asked, is_stopped, tell)
    })
    .await
}

/// What a question about forces, energies or a sharp crack lacks, before it is asked.
#[tauri::command]
pub async fn analysis_facts(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    question: Question,
) -> Result<Facts, String> {
    with_run_in(views_of_window, app, run_id, Some(version), move |run| {
        question::facts(run, &question)
    })
    .await
}

/// Bytes that a question would read, about.
#[tauri::command]
pub async fn analysis_question_size(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    question: Question,
) -> Result<u64, String> {
    with_run_in(views_of_window, app, run_id, Some(version), move |run| {
        question::size(run, &question)
    })
    .await
}

/// Forces, energies or J over the steps. Like a curve, it ends the work before.
#[tauri::command]
pub async fn analysis_question(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Jobs>,
    run_id: String,
    version: String,
    question: Question,
    progress: Channel<Progress>,
) -> Result<Series, String> {
    in_background(app, &jobs, run_id, version, move |run, is_stopped| {
        let tell = |news| {
            let _ = progress.send(news);
        };
        let job = Job {
            is_stopped,
            tell: &tell,
        };
        question::answer(run, &question, &job)
    })
    .await
}

/// The runs of a comparison: the one on the screen, and the other one.
fn both(
    run_id: String,
    version: String,
    other_id: String,
    other_version: String,
) -> [(String, String); 2] {
    [(run_id, version), (other_id, other_version)]
}

/// What the user can say about the two runs of a comparison, because they do not name it.
#[tauri::command]
pub async fn compare_facts(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    other_id: String,
    other_version: String,
    asked: compare::Asked,
) -> Result<compare::Facts, String> {
    let runs = both(run_id, version, other_id, other_version);
    let work = move |run: &Opened, other: &Opened| Ok(compare::facts(run, other, &asked));
    with_two_runs(views_of_window, app, runs, work).await
}

/// The difference to another run in one step: which steps go together, a summary and the largest ones.
#[tauri::command]
pub async fn compare_step(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    other_id: String,
    other_version: String,
    asked: compare::Asked,
    step: u64,
) -> Result<compare::Found, String> {
    let runs = both(run_id, version, other_id, other_version);
    let work = move |run: &Opened, other: &Opened| compare::step(run, other, &asked, step);
    with_two_runs(views_of_window, app, runs, work).await
}

/// The same for the picture, see [`compare::numbers`].
#[tauri::command]
pub async fn compare_numbers(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    other_id: String,
    other_version: String,
    asked: compare::Asked,
    wanted: Wanted,
) -> Result<Response, String> {
    let runs = both(run_id, version, other_id, other_version);
    let work = move |run: &Opened, other: &Opened| compare::numbers(run, other, &asked, &wanted);
    let bytes = with_two_runs(views_of_window, app, runs, work).await?;
    Ok(Response::new(bytes))
}

/// The numbers of both runs at a node, an element or a cell; at a node one for each region there.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn compare_at(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    other_id: String,
    other_version: String,
    asked: compare::Asked,
    step: u64,
    place: Vec<usize>,
) -> Result<Vec<compare::BothAt>, String> {
    let runs = both(run_id, version, other_id, other_version);
    let work = move |run: &Opened, other: &Opened| compare::at(run, other, &asked, step, &place);
    with_two_runs(views_of_window, app, runs, work).await
}

/// Bytes that a comparison over all steps would read, about.
#[tauri::command]
pub async fn compare_size(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    other_id: String,
    other_version: String,
    asked: compare::Asked,
) -> Result<u64, String> {
    let runs = both(run_id, version, other_id, other_version);
    let work = move |run: &Opened, other: &Opened| compare::size(run, other, &asked);
    with_two_runs(views_of_window, app, runs, work).await
}

/// The difference over all steps or, with `of`, a curve of the other run alone. Like a curve, it ends
/// the work before.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn compare_series(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Jobs>,
    run_id: String,
    version: String,
    other_id: String,
    other_version: String,
    asked: compare::Asked,
    of: Option<curves::Of>,
    progress: Channel<Progress>,
) -> Result<Series, String> {
    let turn = jobs.begin().await;
    let number = turn.number;
    let handle = app.clone();
    let runs = both(run_id, version, other_id, other_version);
    let done = with_two_runs(views_of_job, app, runs, move |run, other| {
        let jobs = handle.state::<Jobs>();
        let is_stopped = || jobs.is_stopped(number);
        if is_stopped() {
            return Err("Stopped.".into());
        }
        let tell = |news| {
            let _ = progress.send(news);
        };
        match of {
            Some(of) => compare::curve(run, other, &asked, &of, is_stopped, tell),
            None => compare::series(run, other, &asked, is_stopped, tell),
        }
    })
    .await;
    // Gives the memory back.
    jobs.views.close();
    done.map_err(|problem| match jobs.is_stopped(number) {
        true => "Stopped.".into(),
        false => problem,
    })
}

/// The error of the mesh in one step: how large it is, where, and what one has to know about it.
#[tauri::command]
pub async fn mesh_error_step(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    asked: Value,
    step: u64,
) -> Result<mesh_error::Found, String> {
    let (asked, text) = read_asked(asked)?;
    let work = move |run: &Opened| mesh_error::step(run, &asked, &text, step);
    with_run_in(views_of_window, app, run_id, Some(version), work).await
}

/// The same for the picture.
#[tauri::command]
pub async fn mesh_error_numbers(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    asked: Value,
    shown: mesh_error::Shown,
    wanted: Wanted,
) -> Result<Response, String> {
    let (asked, text) = read_asked(asked)?;
    let work = move |run: &Opened| mesh_error::numbers(run, &asked, &text, shown, &wanted);
    let bytes = with_run_in(views_of_window, app, run_id, Some(version), work).await?;
    Ok(Response::new(bytes))
}

/// The norm of the error of an element, and by what it should be finer.
#[tauri::command]
pub async fn mesh_error_at(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    asked: Value,
    step: u64,
    element: usize,
) -> Result<[Option<f32>; 2], String> {
    let (asked, text) = read_asked(asked)?;
    let work = move |run: &Opened| mesh_error::at(run, &asked, &text, step, element);
    with_run_in(views_of_window, app, run_id, Some(version), work).await
}

/// With its text, which tells one question from another.
fn read_asked(asked: Value) -> Result<(mesh_error::Asked, String), String> {
    let text = asked.to_string();
    let asked = serde_json::from_value(asked).map_err(|e| e.to_string())?;
    Ok((asked, text))
}

/// Returns when the work has ended.
#[tauri::command]
pub async fn analysis_stop(jobs: tauri::State<'_, Jobs>) -> Result<(), String> {
    jobs.stop().await;
    Ok(())
}

#[tauri::command(async)]
pub fn analysis_against(
    y: Series,
    y_column: usize,
    x: Series,
    x_column: usize,
) -> Result<Series, String> {
    Series::against(&y, y_column, &x, x_column)
}

/// JIc from tables that are there, after the J of a test when it needs one.
#[tauri::command(async)]
pub fn analysis_toughness(question: toughness::Question) -> Result<Vec<Series>, String> {
    toughness::answer(&question)
}

/// Write a table to the place that the user has chosen, and give back the name of the file.
#[tauri::command(async)]
pub fn save_table(
    chosen: tauri::State<'_, ChosenPlace>,
    place: u32,
    series: Series,
) -> Result<String, String> {
    match chosen.take(place)? {
        file @ Place::File { .. } => file.write(1, series.csv().as_bytes()),
        Place::Folder { .. } => Err("A table needs a file.".into()),
    }
}

/// Enough for a million rows. A longer file is not a measured curve.
const MAX_TABLE: u64 = 64 << 20;

pub(super) fn read_table(path: &Path) -> Result<Series, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let failed = |e: std::io::Error| format!("\"{name}\" cannot be read: {e}");
    let file = std::fs::File::open(path).map_err(failed)?;
    let mut bytes = Vec::new();
    file.take(MAX_TABLE + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    if bytes.len() as u64 > MAX_TABLE {
        return Err(format!("\"{name}\" is too long for a curve."));
    }
    // Names in another encoding lose some letters, but the numbers stay.
    Series::from_csv(&name, &String::from_utf8_lossy(&bytes))
}

#[cfg(not(feature = "scripted-dialogs"))]
fn ask(app: &tauri::AppHandle) -> Option<PathBuf> {
    let dialog = app
        .dialog()
        .file()
        .add_filter("CSV", &["csv", "txt", "dat"]);
    dialog.blocking_pick_file()?.into_path().ok()
}

#[cfg(feature = "scripted-dialogs")]
fn ask(_app: &tauri::AppHandle) -> Option<PathBuf> {
    crate::documents::scripted_answer()
}

/// Ask for a file with curves from elsewhere, and read it; `None` when the user gives up.
#[tauri::command]
pub async fn open_table(app: tauri::AppHandle) -> Result<Option<Series>, String> {
    // The dialog blocks its thread until the user has answered.
    let read = move || ask(&app).map(|path| read_table(&path)).transpose();
    tauri::async_runtime::spawn_blocking(read)
        .await
        .map_err(|e| e.to_string())?
}
