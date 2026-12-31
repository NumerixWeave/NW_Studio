use super::*;
use crate::process::written;
use crate::view::blender_cache::{write_folder, What};
use crate::view::blender_layers::Beyond;
use std::fs;
use std::sync::Mutex as Lock;
use std::time::Instant;
use tempfile::{tempdir, TempDir};

/// A shell script in the place of Blender. It starts in the temporary folder, and its last argument
/// is the request.
fn stand_in(folder: &Path, script: &str) -> PathBuf {
    let program = folder.join("blender");
    let text = format!("#!/bin/sh\nfor request; do :; done\n{script}\n");
    written::program(&program, text);
    program
}

/// A part of 4 x 0 x 0 around x = 10.
fn written() -> Written {
    Written {
        range: Some([1.0, 2.5]),
        middle: [10.0, 0.0, 0.0],
        size: 2.0,
        cut: None,
        notes: vec!["No element has it.".into()],
    }
}

struct Trial {
    own: TempDir,
    results: TempDir,
    renders: Renders,
    told: Lock<Vec<Progress>>,
    temporary: Lock<PathBuf>,
}

impl Trial {
    fn new() -> Self {
        Self {
            own: tempdir().unwrap(),
            results: tempdir().unwrap(),
            renders: Renders::default(),
            told: Lock::default(),
            temporary: Lock::default(),
        }
    }

    fn series(&self) -> Place {
        Place::Folder {
            path: self.results.path().into(),
            name: "p".into(),
        }
    }

    fn job(&self, script: &str, place: Place, film: Option<u32>) -> Job {
        Job {
            blender: stand_in(self.own.path(), script),
            nw_blender: self.own.path().join("nw"),
            place,
            pictures: 2,
            film,
            colours: None,
            look: Map::from_iter([
                ("cache".into(), "/etc".into()),
                ("title".into(), "T".into()),
                (
                    "camera".into(),
                    json!({"position": [12, -4, 0], "target": [10, 0, 0], "up": [0, 0, 1]}),
                ),
            ]),
        }
    }

    async fn run(&self, job: Job) -> Result<Drawn, String> {
        let make_cache = |folder: PathBuf| async move {
            *self.temporary.lock().unwrap() = folder.parent().unwrap().into();
            Ok(written())
        };
        let tell = |news| self.told.lock().unwrap().push(news);
        self.renders.run(job, make_cache, tell).await
    }

    fn has_gone(&self) -> bool {
        let folder = self.temporary.lock().unwrap().clone();
        folder != PathBuf::new() && !folder.exists()
    }

    fn files(&self) -> Vec<String> {
        let entries = fs::read_dir(self.results.path()).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Wait until the stand-in has written a file beside itself.
    async fn written(&self, name: &str) -> String {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            match fs::read_to_string(self.own.path().join(name)) {
                Ok(text) if text.ends_with('\n') => return text,
                _ if Instant::now() > end => panic!("{name} was not written"),
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    }
}

const PICTURES: &str = r#"
own=$(dirname "$0"); cp "$request" "$own/request"; echo "$@" > "$own/arguments"; mkdir out
printf 'Fra:1 \377 noise\n\nNW_RENDER {"event": "started", "pictures": 2}\n'
for n in 1 2; do
  echo "picture $n" > out/frame-00000$n.png
  printf '\nNW_RENDER {"event": "picture", "index": %s, "frame": %s}\n' $n $n
done
echo 'NW_RENDER {"event": "done", "pictures": 2, "output": "elsewhere"}'"#;

#[tokio::test]
async fn pictures_go_to_the_chosen_folder_and_the_temporary_one_goes() {
    let trial = Trial::new();
    let drawn = trial.run(trial.job(PICTURES, trial.series(), None)).await;
    let expected = Drawn {
        saved: 2,
        file: "p_0002.png".into(),
        problem: None,
        notes: vec!["No element has it.".into()],
    };
    assert_eq!(drawn, Ok(expected));
    assert_eq!(trial.files(), ["p_0001.png", "p_0002.png"]);
    assert!(trial.has_gone());
    let told = trial.told.lock().unwrap().clone();
    let drawing = |number| Progress::Drawing { number };
    assert_eq!(told, [Progress::Starting, drawing(1), drawing(2)]);
    let arguments = trial.written("arguments").await;
    assert!(arguments.starts_with("-b --factory-startup --python-exit-code 1 --python "));
    let request: Value =
        serde_json::from_str(&{ fs::read_to_string(trial.own.path().join("request")).unwrap() })
            .unwrap();
    // The window cannot name the folders.
    assert!(request["cache"].as_str().unwrap().ends_with("/cache"));
    assert_eq!(request["title"], "T");
    assert_eq!(request["scalar_range"], json!([1.0, 2.5]));
    // The camera is moved and scaled as the part is.
    assert_eq!(
        request["camera"],
        json!({"position": [1.0, -2.0, 0.0], "target": [0.0, 0.0, 0.0], "up": [0, 0, 1]})
    );
    assert_eq!(
        (&request["first"], &request["last"]),
        (&json!(1), &json!(2))
    );
}

#[tokio::test]
async fn a_film_replaces_only_a_file_that_the_dialog_asked_about() {
    let trial = Trial::new();
    let path = trial.results.path().join("a.mp4");
    fs::write(&path, "old").unwrap();
    let film = r#"mkdir out; echo film > out/animation.mp4; echo 'NW_RENDER {"event": "done"}'"#;
    for (may_replace, content) in [(false, "old"), (true, "film\n")] {
        let place = Place::File {
            path: path.clone(),
            may_replace,
        };
        let drawn = trial.run(trial.job(film, place, Some(5))).await.unwrap();
        assert_eq!(drawn.problem.is_none(), may_replace);
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
    }
    assert_eq!(trial.files(), ["a.mp4"]);
}

#[tokio::test]
async fn an_error_says_why_and_keeps_what_is_finished() {
    let trial = Trial::new();
    let one = r#"mkdir out; echo one > out/frame-000001.png
        echo 'NW_RENDER {"event": "picture", "index": 1}'"#;
    let said = format!(
        "{one}; echo 'NW_RENDER {{\"event\": \"error\", \"message\": \"No GPU\"}}'; exit 1"
    );
    let drawn = trial
        .run(trial.job(&said, trial.series(), None))
        .await
        .unwrap();
    assert_eq!(
        (drawn.saved, drawn.problem),
        (1, Some("Blender: No GPU".into()))
    );
    assert_eq!(trial.files(), ["p_0001.png"]);
    assert!(trial.has_gone());
    for (script, reason) in [
        (
            "echo 'bad library' >&2; exit 3",
            "Blender ended too early: bad library",
        ),
        ("exit 0", "Blender ended too early."),
    ] {
        let drawn = trial
            .run(trial.job(script, trial.series(), None))
            .await
            .unwrap();
        assert_eq!(drawn.problem.as_deref(), Some(reason));
        assert!(trial.has_gone());
    }
    let mut job = trial.job("", trial.series(), None);
    job.blender = trial.own.path().join("gone");
    let drawn = trial.run(job).await.unwrap();
    assert!(drawn.problem.unwrap().contains("could not be started"));
    assert!(trial.has_gone());
}

#[tokio::test]
async fn a_stop_ends_blender_with_its_children_and_the_next_drawing_can_start() {
    let trial = Trial::new();
    let long = r#"trap '' TERM; sleep 60 & echo $! > "$(dirname "$0")/child"; wait; sleep 60"#;
    let work = trial.run(trial.job(long, trial.series(), None));
    let stop = async {
        let child: libc::pid_t = trial.written("child").await.trim().parse().unwrap();
        let second = trial.run(trial.job(long, trial.series(), None)).await;
        assert!(second.unwrap_err().contains("already drawing"));
        trial.renders.stop().await;
        assert!(trial.has_gone());
        // SAFETY: signal 0 only asks whether the process is there.
        assert_ne!(unsafe { libc::kill(child, 0) }, 0);
    };
    let (drawn, ()) = tokio::join!(work, stop);
    assert_eq!(drawn.unwrap().problem.as_deref(), Some(STOPPED));
    let drawn = trial.run(trial.job(PICTURES, trial.series(), None)).await;
    assert_eq!(drawn.unwrap().saved, 2);
}

#[tokio::test]
async fn faces_that_cannot_be_written_start_no_blender() {
    let trial = Trial::new();
    let job = trial.job("", trial.series(), None);
    let temporary = &trial.temporary;
    let make_cache = |folder: PathBuf| async move {
        fs::write(folder.join("half"), "x").unwrap();
        *temporary.lock().unwrap() = folder.parent().unwrap().into();
        Err("The results were closed.".into())
    };
    let done = trial
        .renders
        .run(job, make_cache, |_| panic!("started"))
        .await;
    assert_eq!(done, Err("The results were closed.".into()));
    assert!(trial.has_gone());
}

fn faces(wanted: Value) -> What {
    What::Faces {
        wanted: serde_json::from_value(wanted).unwrap(),
        with_edges: true,
    }
}

/// One tetrahedron with a number at each node.
fn small_run() -> TempDir {
    let run = tempdir().unwrap();
    let save = |name: &str, numbers: &[f32]| {
        let bytes: Vec<u8> = numbers.iter().flat_map(|x| x.to_le_bytes()).collect();
        fs::write(run.path().join(name), bytes).unwrap();
    };
    save("points", &[0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.]);
    save("heat", &[1., 2., 3., 4.]);
    let cells: Vec<u8> = (0..4_i32).flat_map(i32::to_le_bytes).collect();
    fs::write(run.path().join("cells"), cells).unwrap();
    let index = json!({
        "format": "numerixweave.view", "version": 1,
        "mesh": {
            "points": {"file": "points", "dtype": "float32", "shape": [4, 3]},
            "cells": [{"file": "cells", "dtype": "int32", "shape": [1, 4], "vtk_type": 10}],
        },
        "steps": [{"step": 0, "fields": {
            "heat": {"file": "heat", "dtype": "float32", "shape": [4, 1], "at": "node"},
        }}],
    });
    fs::write(run.path().join("view.json"), index.to_string()).unwrap();
    run
}

#[tokio::test]
async fn a_stop_ends_the_reading_within_a_step() {
    let trial = Trial::new();
    let run = small_run();
    let wanted = faces(json!({
        "step": 0, "field": "heat", "reduce": {"component": 0}, "layer": null,
    }));
    let renders: &'static Renders = Box::leak(Box::default());
    let (begun, mut news) = watch::channel(false);
    // Nothing here looks at the stop between two steps, so only the reading itself can end it.
    let make_cache = |cache: PathBuf| async move {
        let work = move || {
            write_folder(
                &renders.views,
                run.path(),
                &wanted,
                &[0; 5000],
                &cache,
                |index| {
                    begun.send_replace(index > 0);
                    Ok(())
                },
            )
        };
        tokio::task::spawn_blocking(work).await.unwrap()
    };
    let stop = async {
        news.wait_for(|has_begun| *has_begun).await.unwrap();
        renders.stop().await;
    };
    let work = renders.run(trial.job("", trial.series(), None), make_cache, |_| ());
    let (done, ()) = tokio::join!(work, stop);
    assert_eq!(done, Err(STOPPED.into()));
}

#[tokio::test]
async fn the_end_of_studio_does_not_wait_for_ever() {
    let trial = Trial::new();
    let (finish, mut may_finish) = watch::channel(false);
    let make_cache = |_| async move {
        may_finish.wait_for(|may| *may).await.unwrap();
        Ok(written())
    };
    let job = trial.job("", trial.series(), None);
    let work = trial.renders.run(job, make_cache, |_| ());
    let end = async {
        let end = trial.renders.stop_within(Duration::from_millis(50));
        timeout(Duration::from_secs(10), end).await.unwrap();
        finish.send_replace(true);
    };
    let (drawn, ()) = tokio::join!(work, end);
    assert_eq!(drawn.unwrap().problem.as_deref(), Some(STOPPED));
}

#[tokio::test]
async fn what_is_missing_is_named() {
    let folder = tempdir().unwrap();
    let check = || check_nw_blender(folder.path());
    assert!(check().unwrap_err().contains("is not the folder"));
    fs::create_dir(folder.path().join("numerixweave_viz")).unwrap();
    assert!(check().unwrap_err().contains("too old"));
    fs::write(folder.path().join(SCRIPT), "").unwrap();
    assert_eq!(check(), Ok(()));
    let gone = check_nw_blender(&folder.path().join("gone"));
    assert!(gone.unwrap_err().contains("is not there"));
    assert!(find_nw_blender(&ResultsSettings::default()).is_err());

    let program = stand_in(folder.path(), "echo Blender 5.3.0");
    assert_eq!(check_blender(&program).await, Ok(()));
    let settings = ResultsSettings {
        blender: Some(program.clone()),
        ..ResultsSettings::default()
    };
    assert_eq!(find_blender(&settings, folder.path()), Ok(program));
    let other = stand_in(folder.path(), "echo Paint 1.0");
    assert!(check_blender(&other).await.is_err());
    let app = program_of("/Applications/Blender.app".into());
    assert!(app.ends_with("Blender.app/Contents/MacOS/Blender"));
}

#[test]
fn the_window_is_understood() {
    let asked: Asked = serde_json::from_value(json!({
        "place": 4, "steps": [0, 5], "film": null, "colours": [0.5, 9],
        "wanted": {"step": 5, "field": "stress", "reduce": "mises", "layer": null,
            "cut": {"axis": 0, "at": 0.5, "above": false}, "without_eroded": true, "recovered": true},
        "shape": {"field": "u", "factor": 50},
        "look": {"preset": "overview", "width": 100},
    }))
    .unwrap();
    assert_eq!((asked.colours, asked.film), (Some([0.5, 9.0]), None));
    assert_eq!(asked.look["preset"], "overview");
    assert_eq!(asked.shape.map(|shape| shape.factor), Some(50.0));
    assert!(asked.cutaway.is_none());
    let limits: [Beyond; 2] = serde_json::from_value(json!([
        {"field": "stress", "reduce": "mises", "is_above": true, "limit": 300},
        {"field": "u", "reduce": {"component": 0}, "is_above": false, "limit": -0.5},
    ]))
    .unwrap();
    assert_eq!((limits[0].limit, limits[1].is_above), (300.0, false));
    let told = serde_json::to_value(Progress::Reading { number: 1 }).unwrap();
    assert_eq!(told, json!({"stage": "reading", "number": 1}));
}

#[test]
fn a_choice_keeps_the_other_settings() {
    let folder = tempdir().unwrap();
    let file = folder.path().join("settings.toml");
    fs::write(&file, "warn_above_gb = 7.0\n").unwrap();
    change(&file, |settings| settings.nw_blender = Some("/nw".into())).unwrap();
    let settings = load_settings(&file).unwrap();
    assert_eq!(
        (settings.warn_above_gb, settings.nw_blender),
        (7.0, Some("/nw".into()))
    );
}

#[test]
fn a_request_for_layers_has_a_cut_and_no_range() {
    let trial = Trial::new();
    let job = trial.job("", trial.series(), None);
    let of = |written: &Written| request(&job, trial.own.path(), written);
    assert!(of(&written()).get("cut").is_none());
    let cut = json!({"axis": "x", "at": 0.5, "keep": "above"});
    let request = of(&Written {
        range: None,
        cut: Some(cut.clone()),
        ..written()
    });
    assert_eq!(request["cut"], cut);
    assert!(request.get("scalar_range").is_none());
}

#[test]
fn only_an_nw_blender_that_knows_the_cut_gets_a_cutaway() {
    let folder = tempdir().unwrap();
    let settings = ResultsSettings {
        nw_blender: Some(folder.path().into()),
        ..ResultsSettings::default()
    };
    for (script, light, cutaway) in [
        ("", false, false),
        ("line_width", true, false),
        ("line_width class LayerCut:", true, true),
    ] {
        fs::write(folder.path().join(SCRIPT), script).unwrap();
        let found = setup(&settings, folder.path());
        assert_eq!((found.has_light, found.has_cutaway), (light, cutaway));
    }
}

/// Needs Blender, with the same names as [`a_real_blender_draws_stress`]. `NW_CUTAWAY` is a question as
/// the window sends it, without the place: cutaway, wanted, steps, film and look.
#[tokio::test]
#[ignore = "needs Blender and a run"]
async fn a_real_blender_draws_a_cutaway() {
    let path = |name: &str| PathBuf::from(std::env::var_os(name).expect(name));
    let asked = std::env::var("NW_CUTAWAY").expect("NW_CUTAWAY");
    let mut asked: Value = serde_json::from_str(&asked).unwrap();
    asked["place"] = 0.into();
    let asked: Asked = serde_json::from_value(asked).unwrap();
    let place = match asked.film {
        None => Place::Folder {
            path: path("NW_PICTURES"),
            name: "cutaway".into(),
        },
        Some(_) => Place::File {
            path: path("NW_PICTURES").join("cutaway.mp4"),
            may_replace: false,
        },
    };
    let palette = asked.look.get("palette").and_then(Value::as_str);
    let layers = Layers {
        cutaway: asked.cutaway.unwrap(),
        cut: asked.wanted.cut,
        without_eroded: asked.wanted.without_eroded,
    };
    let what = What::Layers(layers, colours_of(palette));
    let steps = asked.steps;
    let job = Job {
        blender: path("NW_BLENDER"),
        nw_blender: path("NW_BLENDER_FOLDER"),
        place,
        pictures: steps.len(),
        film: asked.film,
        colours: None,
        look: asked.look,
    };
    let start = Instant::now();
    let make_cache = |cache: PathBuf| async move {
        let run = path("NW_VIEW_RUN");
        write_folder(&Views::default(), &run, &what, &steps, &cache, |_| Ok(()))
    };
    let tell = |news| println!("  {:.1?} {news:?}", start.elapsed());
    let drawn = Renders::default().run(job, make_cache, tell).await.unwrap();
    println!("{:.1?}, {drawn:?}", start.elapsed());
    assert_eq!(drawn.problem, None);
}

/// Needs Blender. `NW_VIEW_RUN` is an output folder with `view.json`, `NW_BLENDER` the program,
/// `NW_BLENDER_FOLDER` the folder of NW Blender, and `NW_PICTURES` an empty folder for the pictures.
/// `NW_BLENDER_LOOK` may name a JSON file with keys of the request, for example a camera.
#[tokio::test]
#[ignore = "needs Blender and a run"]
async fn a_real_blender_draws_stress() {
    let path = |name: &str| PathBuf::from(std::env::var_os(name).expect(name));
    let run = path("NW_VIEW_RUN");
    let index: Value = serde_json::from_slice(&fs::read(run.join("view.json")).unwrap()).unwrap();
    let steps: Vec<u64> = (index["steps"].as_array().unwrap().iter())
        .map(|step| step["step"].as_u64().unwrap())
        .collect();
    let look = std::env::var_os("NW_BLENDER_LOOK").map_or_else(
        || json!({"preset": "overview", "width": 960, "height": 720}),
        |file| serde_json::from_slice(&fs::read(file).unwrap()).unwrap(),
    );
    let all = &steps[..];
    let renders = Renders::default();
    for (kind, recovered) in [("raw", false), ("recovered", true)] {
        for (name, steps, film) in [
            ("one", &all[all.len().min(2) - 1..][..1], None),
            ("all", all, None),
            ("film", all, Some(2)),
        ] {
            let folder = path("NW_PICTURES");
            let name = format!("{kind}_{name}");
            let mut look = look.as_object().unwrap().clone();
            let title = format!("Stress, equivalent (von Mises), {kind}, eroded elements left out");
            look.insert("title".into(), title.into());
            let job = Job {
                blender: path("NW_BLENDER"),
                nw_blender: path("NW_BLENDER_FOLDER"),
                place: match film {
                    None => Place::Folder {
                        path: folder,
                        name: name.clone(),
                    },
                    Some(_) => Place::File {
                        path: folder.join(format!("{name}.mp4")),
                        may_replace: false,
                    },
                },
                pictures: steps.len(),
                film,
                colours: None,
                look,
            };
            let wanted = faces(json!({
                "step": 0, "field": "stress", "reduce": "mises", "layer": null,
                "without_eroded": true, "recovered": recovered,
            }));
            let start = Instant::now();
            let make_cache = |cache: PathBuf| async move {
                let run = path("NW_VIEW_RUN");
                let written =
                    write_folder(&Views::default(), &run, &wanted, steps, &cache, |_| Ok(()));
                println!("  cache: {:.3?}, {written:?}", start.elapsed());
                written
            };
            let tell = |news| println!("  {:.1?} {news:?}", start.elapsed());
            let drawn = renders.run(job, make_cache, tell).await.unwrap();
            println!("{name}: {:.1?}, {drawn:?}", start.elapsed());
            assert_eq!(drawn.problem, None);
        }
    }
    let stopped = Job {
        blender: path("NW_BLENDER"),
        nw_blender: path("NW_BLENDER_FOLDER"),
        place: Place::Folder {
            path: path("NW_PICTURES"),
            name: "stopped".into(),
        },
        pictures: all.len(),
        film: None,
        colours: None,
        look: look.as_object().unwrap().clone(),
    };
    let wanted = faces(json!({
        "step": 0, "field": "stress", "reduce": "mises", "layer": null,
    }));
    let make_cache = |cache: PathBuf| async move {
        let run = path("NW_VIEW_RUN");
        write_folder(&Views::default(), &run, &wanted, all, &cache, |_| Ok(()))
    };
    let end_it = |news| {
        if news == (Progress::Drawing { number: 2 }) {
            renders.stop.send_replace(true);
        }
    };
    let start = Instant::now();
    let drawn = renders.run(stopped, make_cache, end_it).await.unwrap();
    println!("stopped: {:.1?}, {drawn:?}", start.elapsed());
    assert_eq!((drawn.saved, drawn.problem.as_deref()), (1, Some(STOPPED)));
}
