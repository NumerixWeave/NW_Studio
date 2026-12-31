//! Pictures and films of results, drawn by the user's own Blender.
//!
//! NW Blender is a public project of its own. Its script `render_preset.py` runs in Blender without
//! a window, reads a request file, and says on its output how far it is. Studio writes the faces of
//! the results for it into a temporary folder. Blender works in that folder only, and Studio takes
//! each finished file from there to the place that the user has chosen.

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::Manager;
#[cfg(not(feature = "scripted-dialogs"))]
use tauri_plugin_dialog::DialogExt;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{watch, Mutex};
use tokio::time::timeout;

use crate::pictures::{ChosenPlace, Place};
use crate::process::{own_group, stop_all};
use crate::results::{load_settings, save_settings, ResultsSettings, SETTINGS};
use crate::runs::newest_in;
use crate::view::blender_cache::{self, What, Written};
use crate::view::blender_layers::{colours_of, Cutaway, Layers};
use crate::view::deformed::Moving;
use crate::view::open::{Views, Wanted};

const SCRIPT: &str = "render_preset.py";
/// Before the messages of the script, among Blender's own lines.
const PREFIX: &str = "NW_RENDER ";
const STOPPED: &str = "Stopped.";
const STOP_GRACE: Duration = Duration::from_secs(3);
/// The first start after an installation can be slow.
const VERSION_LIMIT: Duration = Duration::from_secs(30);

/// What the window needs to know before it offers a picture.
#[derive(Debug, Serialize)]
pub struct Setup {
    pub blender: Option<String>,
    pub blender_problem: Option<String>,
    pub nw_blender: Option<String>,
    pub nw_blender_problem: Option<String>,
    /// Whether this NW Blender knows light, lines between elements and a scale below the part. An
    /// older one refuses a request that names them.
    pub has_light: bool,
    /// Whether it knows a cut at a coordinate, with a caption and an outline for each step.
    pub has_cutaway: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Progress {
    /// The faces of a step, counted from 1, are written for Blender.
    Reading {
        number: usize,
    },
    Starting,
    Drawing {
        number: usize,
    },
}

/// How the work ended. Pictures that were finished before a problem stay.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Drawn {
    /// Files that are saved.
    pub saved: u32,
    /// Name of the last one.
    pub file: String,
    pub problem: Option<String>,
    /// What the pictures do not show, and why.
    pub notes: Vec<String>,
}

/// What the window asks for.
#[derive(Debug, serde::Deserialize)]
pub struct Asked {
    /// Number of the chosen place.
    pub place: u32,
    /// The step in it does not count.
    pub wanted: Wanted,
    /// Draw the elements beyond two limits instead of the faces. The field of `wanted` does not count
    /// then, but its cut and its eroded elements do.
    #[serde(default)]
    pub cutaway: Option<Cutaway>,
    /// `None` for the shape before the displacement.
    pub shape: Option<Moving>,
    pub steps: Vec<u64>,
    /// Steps in a second of a film; `None` for pictures.
    pub film: Option<u32>,
    /// Lowest and highest number of the colours; `None` for the range over all steps.
    pub colours: Option<[f64; 2]>,
    /// Keys of the request about how it looks. The script checks them.
    pub look: Map<String, Value>,
}

/// Programs and files of one drawing.
struct Job {
    blender: PathBuf,
    nw_blender: PathBuf,
    place: Place,
    pictures: usize,
    film: Option<u32>,
    colours: Option<[f64; 2]>,
    look: Map<String, Value>,
}

/// One drawing at a time.
pub struct Renders {
    working: Mutex<()>,
    stop: watch::Sender<bool>,
    /// The run that is read for the drawing. The window has its own, so that a stop can end the
    /// reading here and leave the window alone.
    views: Views,
    /// Studio is ending, and its window takes no more answers.
    is_over: AtomicBool,
}

impl Default for Renders {
    fn default() -> Self {
        Self {
            working: Mutex::default(),
            stop: watch::Sender::new(false),
            views: Views::default(),
            is_over: AtomicBool::new(false),
        }
    }
}

impl Renders {
    /// End the drawing, and return when Blender and the temporary folder are gone.
    pub async fn stop(&self) {
        // In this order: a run that is opened after the closing is ended by the first look at `stop`.
        self.stop.send_replace(true);
        self.views.close();
        let _gone = self.working.lock().await;
        self.stop.send_replace(false);
    }

    /// The same for the end of Studio, which must not wait for ever for a drive that does not
    /// answer.
    pub async fn stop_within(&self, limit: Duration) {
        self.is_over.store(true, Ordering::Relaxed);
        let _ = timeout(limit, self.stop()).await;
    }

    /// `make_cache` writes the faces into a folder.
    async fn run<F>(
        &self,
        job: Job,
        make_cache: impl FnOnce(PathBuf) -> F,
        tell: impl Fn(Progress),
    ) -> Result<Drawn, String>
    where
        F: Future<Output = Result<Written, String>>,
    {
        let _working = (self.working.try_lock())
            .map_err(|_| "Blender is already drawing. Wait for it, or stop it.")?;
        // Removed at the end of this function, whatever happens.
        let folder = tempfile::Builder::new()
            .prefix("nw-studio-blender-")
            .tempdir()
            .map_err(|e| format!("There is no temporary folder for Blender: {e}"))?;
        let cache = folder.path().join("cache");
        std::fs::create_dir(&cache).map_err(|e| e.to_string())?;
        let written = make_cache(cache).await;
        // Gives the memory back.
        self.views.close();
        let written = written.map_err(|problem| match *self.stop.borrow() {
            true => STOPPED.into(),
            false => problem,
        })?;
        let mut drawn = Drawn {
            notes: written.notes.clone(),
            ..Drawn::default()
        };
        let done = draw(
            &job,
            folder.path(),
            &written,
            self.stop.subscribe(),
            &tell,
            &mut drawn,
        );
        drawn.problem = done.await.err();
        Ok(drawn)
    }
}

/// The request file of the script. What the window sends cannot name a file or a folder.
fn request(job: &Job, folder: &Path, written: &Written) -> Value {
    let mut request = job.look.clone();
    // The camera of the window goes with the part.
    for end in ["position", "target"] {
        let place = request
            .get_mut("camera")
            .and_then(|camera| camera.get_mut(end));
        let numbers = place.and_then(Value::as_array_mut).into_iter().flatten();
        for (axis, number) in numbers.enumerate().take(3) {
            if let Some(x) = number.as_f64() {
                *number = json!(written.place(axis, x));
            }
        }
    }
    let mut own = json!({
        "schema_version": 1,
        "cache": folder.join("cache"),
        "output": folder.join("out"),
        "first": 1,
        "last": job.pictures,
        "video": job.film.is_some(),
        "fps": job.film,
    });
    if let Some(range) = written.range {
        own["scalar_range"] = json!(job.colours.unwrap_or(range.map(f64::from)));
    }
    if let Some(cut) = &written.cut {
        own["cut"] = cut.clone();
    }
    if let Value::Object(own) = own {
        request.extend(own);
    }
    Value::Object(request)
}

async fn draw(
    job: &Job,
    folder: &Path,
    written: &Written,
    mut stop: watch::Receiver<bool>,
    tell: &impl Fn(Progress),
    drawn: &mut Drawn,
) -> Result<(), String> {
    let file = folder.join("request.json");
    std::fs::write(&file, request(job, folder, written).to_string()).map_err(|e| e.to_string())?;
    let errors = folder.join("errors.txt");
    let error_file = std::fs::File::create(&errors).map_err(|e| e.to_string())?;
    let mut command = Command::new(&job.blender);
    command
        .args(["-b", "--factory-startup", "--python-exit-code", "1"])
        .arg("--python")
        .arg(job.nw_blender.join(SCRIPT))
        .arg("--")
        .arg(&file)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(error_file);
    // A killed Blender leaves its own temporary files behind, which then go with the folder.
    for name in ["TMPDIR", "TEMP", "TMP"] {
        command.env(name, folder);
    }
    own_group(&mut command);
    tell(Progress::Starting);
    let mut child = command
        .spawn()
        .map_err(|e| format!("Blender could not be started: {e}"))?;
    let output = child.stdout.take().ok_or("Blender has no output.")?;
    let work = async {
        let mut output = BufReader::new(output);
        let mut line = Vec::new();
        let mut problem = None;
        // Blender prints names of files in any encoding, so a line need not be text.
        while output
            .read_until(b'\n', &mut line)
            .await
            .is_ok_and(|n| n > 0)
        {
            let text = String::from_utf8_lossy(&line);
            let event = text.strip_prefix(PREFIX).map(serde_json::from_str::<Value>);
            if let Some(Ok(event)) = event {
                let number = event["index"].as_u64().unwrap_or(0) as usize;
                match event["event"].as_str() {
                    Some("started") => tell(Progress::Drawing { number: 1 }),
                    Some("picture") => {
                        if job.film.is_none() {
                            take(job, folder, number, drawn)?;
                        }
                        if number < job.pictures {
                            tell(Progress::Drawing { number: number + 1 });
                        }
                    }
                    Some("done") if job.film.is_some() => take(job, folder, 1, drawn)?,
                    Some("error") => problem = event["message"].as_str().map(String::from),
                    _ => {}
                }
            }
            line.clear();
        }
        let status = child.wait().await.map_err(|e| e.to_string())?;
        let expected = if job.film.is_some() { 1 } else { job.pictures };
        match problem {
            Some(problem) => Err(format!("Blender: {problem}")),
            None if status.success() && drawn.saved as usize == expected => Ok(()),
            None => Err(match last_line(&errors) {
                Some(line) => format!("Blender ended too early: {line}"),
                None => "Blender ended too early.".into(),
            }),
        }
    };
    let done = tokio::select! {
        biased;
        _ = stop.wait_for(|is_stopped| *is_stopped) => Err(STOPPED.into()),
        done = work => done,
    };
    // Also after an error of Studio itself, for example when the disk is full.
    if done.is_err() {
        stop_all(&mut child, STOP_GRACE).await;
    }
    done
}

/// Bring a finished file to the place that the user has chosen.
fn take(job: &Job, folder: &Path, number: usize, drawn: &mut Drawn) -> Result<(), String> {
    let name = match job.film {
        Some(_) => "animation.mp4".into(),
        None => format!("frame-{number:06}.png"),
    };
    let file = folder.join("out").join(name);
    let bytes = std::fs::read(&file).map_err(|e| format!("Blender left no picture: {e}"))?;
    drawn.file = job.place.write(number as u32, &bytes)?;
    drawn.saved += 1;
    let _ = std::fs::remove_file(file);
    Ok(())
}

fn last_line(file: &Path) -> Option<String> {
    let text = std::fs::read(file).ok()?;
    let text = String::from_utf8_lossy(&text);
    let line = text.lines().rev().find(|line| !line.trim().is_empty())?;
    Some(line.trim().chars().take(300).collect())
}

/// Blender where its installers put it, or on the path.
fn installed(home: &Path) -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH").unwrap_or_default();
    let mut found: Vec<PathBuf> = std::env::split_paths(&on_path)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(format!("blender{}", std::env::consts::EXE_SUFFIX)))
        .collect();
    if cfg!(target_os = "macos") {
        for programs in [PathBuf::from("/Applications"), home.join("Applications")] {
            let newest = newest_in(&programs, "Blender", ".app");
            // The one without a version in its name is the one that is kept up to date.
            found.extend([programs.join("Blender.app")].into_iter().chain(newest));
        }
    } else if cfg!(windows) {
        let programs = PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_default());
        let newest = newest_in(&programs.join("Blender Foundation"), "Blender", "");
        found.extend(newest.map(|folder| folder.join("blender.exe")));
    } else {
        found.extend(
            ["/usr/bin", "/usr/local/bin", "/snap/bin"].map(|f| Path::new(f).join("blender")),
        );
        let newest = newest_in(Path::new("/opt"), "blender", "");
        found.extend(newest.map(|folder| folder.join("blender")));
    }
    found
        .into_iter()
        .map(program_of)
        .find(|file| file.is_file())
}

/// On macOS the program lies inside of what the user sees as one file.
fn program_of(path: PathBuf) -> PathBuf {
    match path.extension().is_some_and(|ending| ending == "app") {
        true => path.join("Contents/MacOS/Blender"),
        false => path,
    }
}

fn find_blender(settings: &ResultsSettings, home: &Path) -> Result<PathBuf, String> {
    let chosen = settings.blender.clone().filter(|file| file.is_file());
    chosen.or_else(|| installed(home)).ok_or_else(|| {
        "Blender was not found on this computer. Install it, or choose the program.".into()
    })
}

fn find_nw_blender(settings: &ResultsSettings) -> Result<PathBuf, String> {
    let folder = settings.nw_blender.clone().ok_or(
        "Studio also needs NW Blender, a free project that prepares the pictures in Blender. \
         Download it and choose its folder.",
    )?;
    check_nw_blender(&folder).map(|()| folder)
}

fn check_nw_blender(folder: &Path) -> Result<(), String> {
    let shown = folder.display();
    if folder.join(SCRIPT).is_file() {
        Ok(())
    } else if folder.join("numerixweave_viz").is_dir() {
        Err(format!(
            "The NW Blender in {shown} is too old: it has no {SCRIPT}. Download a newer one."
        ))
    } else if folder.is_dir() {
        Err(format!(
            "{shown} is not the folder of NW Blender: it has no {SCRIPT}."
        ))
    } else {
        Err(format!("The folder of NW Blender, {shown}, is not there."))
    }
}

/// Another program would only fail later, with a message that nobody understands.
async fn check_blender(program: &Path) -> Result<(), String> {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let answer = timeout(VERSION_LIMIT, command.output()).await;
    match answer {
        Ok(Ok(answer)) if answer.stdout.starts_with(b"Blender ") => Ok(()),
        _ => Err(format!("{} is not Blender.", program.display())),
    }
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

fn setup(settings: &ResultsSettings, home: &Path) -> Setup {
    let split = |found: Result<PathBuf, String>| match found {
        Ok(path) => (Some(path.to_string_lossy().into_owned()), None),
        Err(problem) => (None, Some(problem)),
    };
    let (blender, blender_problem) = split(find_blender(settings, home));
    let nw_blender = find_nw_blender(settings);
    let script = (nw_blender.as_ref().ok())
        .and_then(|folder| std::fs::read_to_string(folder.join(SCRIPT)).ok());
    let knows = |word: &str| script.as_ref().is_some_and(|script| script.contains(word));
    let (nw_blender, nw_blender_problem) = split(nw_blender);
    Setup {
        blender,
        blender_problem,
        nw_blender,
        nw_blender_problem,
        has_light: knows("line_width"),
        has_cutaway: knows("LayerCut"),
    }
}

pub(crate) fn change(file: &Path, act: impl FnOnce(&mut ResultsSettings)) -> Result<(), String> {
    let _one_at_a_time = SETTINGS.lock().map_err(|_| "state poisoned".to_string())?;
    let mut settings = load_settings(file)?;
    act(&mut settings);
    save_settings(file, &settings)
}

#[cfg(not(feature = "scripted-dialogs"))]
pub(crate) fn ask(app: &tauri::AppHandle, is_folder: bool) -> Option<PathBuf> {
    let dialog = app.dialog().file();
    let picked = match is_folder {
        true => dialog.blocking_pick_folder(),
        false => dialog.blocking_pick_file(),
    };
    picked.and_then(|path| path.into_path().ok())
}

#[cfg(feature = "scripted-dialogs")]
pub(crate) fn ask(_app: &tauri::AppHandle, _is_folder: bool) -> Option<PathBuf> {
    crate::documents::scripted_answer()
}

/// The dialog blocks its thread until the user has answered.
async fn picked(app: &tauri::AppHandle, is_folder: bool) -> Result<Option<PathBuf>, String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || ask(&app, is_folder))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn blender_setup(app: tauri::AppHandle) -> Result<Setup, String> {
    let places = places(&app)?;
    Ok(setup(&load_settings(&places.settings)?, &places.home))
}

/// Ask for the program, and keep it when it is Blender.
#[tauri::command]
pub async fn pick_blender(app: tauri::AppHandle) -> Result<Setup, String> {
    if let Some(path) = picked(&app, false).await? {
        let program = program_of(path);
        check_blender(&program).await?;
        change(&places(&app)?.settings, |settings| {
            settings.blender = Some(program)
        })?;
    }
    blender_setup(app)
}

/// Ask for the folder of NW Blender, and keep it when the script is there.
#[tauri::command]
pub async fn pick_nw_blender(app: tauri::AppHandle) -> Result<Setup, String> {
    if let Some(folder) = picked(&app, true).await? {
        check_nw_blender(&folder)?;
        change(&places(&app)?.settings, |settings| {
            settings.nw_blender = Some(folder)
        })?;
    }
    blender_setup(app)
}

fn own_views(app: &tauri::AppHandle) -> &Views {
    &app.state::<Renders>().inner().views
}

/// Draw what the window shows, and return when it is done, stopped or failed.
#[tauri::command]
pub async fn blender_draw(
    app: tauri::AppHandle,
    renders: tauri::State<'_, Renders>,
    chosen: tauri::State<'_, ChosenPlace>,
    run_id: String,
    version: String,
    asked: Asked,
    progress: Channel<Progress>,
) -> Result<Drawn, String> {
    let places = places(&app)?;
    let settings = load_settings(&places.settings)?;
    let place = chosen.take(asked.place)?;
    let is_series = asked.film.is_none() && asked.steps.len() > 1;
    if is_series != matches!(place, Place::Folder { .. }) {
        return Err("Several pictures need a folder, and one file needs a name.".into());
    }
    let job = Job {
        blender: find_blender(&settings, &places.home)?,
        nw_blender: find_nw_blender(&settings)?,
        place,
        pictures: asked.steps.len(),
        film: asked.film,
        colours: asked.colours,
        look: asked.look,
    };
    let (stop, news) = (renders.stop.subscribe(), progress.clone());
    let before_step = move |index| {
        let _ = news.send(Progress::Reading { number: index + 1 });
        match *stop.borrow() {
            true => Err(STOPPED.into()),
            false => Ok(()),
        }
    };
    let what = match asked.cutaway {
        Some(cutaway) => {
            let palette = job.look.get("palette").and_then(Value::as_str);
            let layers = Layers {
                cutaway,
                cut: asked.wanted.cut,
                without_eroded: asked.wanted.without_eroded,
            };
            What::Layers(layers, colours_of(palette))
        }
        None => What::Faces {
            wanted: asked.wanted,
            with_edges: job.look.contains_key("line_width"),
        },
    };
    let make_cache = |folder| {
        let what = (what, asked.shape, asked.steps);
        blender_cache::write_for(own_views, app, (run_id, version), what, folder, before_step)
    };
    let tell = |news| {
        let _ = progress.send(news);
    };
    let done = renders.run(job, make_cache, tell).await;
    if renders.is_over.load(Ordering::Relaxed) {
        // An answer waits for the thread of the window, which waits for the end of the programs
        // that Studio has started. Both would wait for ever.
        std::future::pending::<()>().await;
    }
    done
}

#[tauri::command]
pub async fn blender_stop(renders: tauri::State<'_, Renders>) -> Result<(), String> {
    renders.stop().await;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests;
