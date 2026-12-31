use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tempfile::{tempdir, TempDir};

use super::answers::{self, Job, State};
use super::bundle::{RunWith, Tools};
use super::program::Trouble;
use super::store::Seen;
use super::work::{Clusters, Outcome, Setting, Shown, Source, Take, Wanted};
use crate::process::written;
use crate::results::ClusterProgram;
use crate::runs::{self, Places};

/// Studio with the stand-in program in a folder of its own.
struct Trial {
    root: TempDir,
    clusters: Clusters,
    setting: Setting,
}

const PLENTY: u64 = 1_000_000_000;

impl Trial {
    fn new(behaviour: &str) -> Self {
        let root = tempdir().unwrap();
        for name in ["start", "results", "case"] {
            fs::create_dir(root.path().join(name)).unwrap();
        }
        fs::write(root.path().join("case/run.py"), "print(1)").unwrap();
        fs::write(root.path().join("case/left.tmp"), "not sent").unwrap();
        let program = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand_in_cluster.py");
        let setting = Setting {
            data: root.path().join("data"),
            results: Some(root.path().join("results")),
            chosen: Some(ClusterProgram {
                program,
                arguments: vec![],
                folder: Some(root.path().join("start")),
            }),
            tools: None,
        };
        let trial = Self {
            root,
            clusters: Clusters::default(),
            setting,
        };
        trial.clusters.choose_folder(trial.path("case"));
        trial.behave(behaviour);
        trial
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn behave(&self, words: &str) {
        fs::write(self.path("start/behaviour"), words).unwrap();
    }

    /// Jobs that were really made.
    fn made(&self) -> usize {
        let log = fs::read_to_string(self.path("start/submitted"));
        log.map_or(0, |text| text.lines().count())
    }

    async fn plan(&self) -> Result<Shown, String> {
        self.clusters.plan(&self.setting, wanted()).await
    }

    async fn submit(&self) -> Result<Outcome, String> {
        let shown = self.plan().await.unwrap();
        self.clusters
            .submit(&self.setting, &shown.plan.digest)
            .await
    }

    async fn job(&self) -> Job {
        match self.submit().await.unwrap() {
            Outcome::Submitted { job, .. } => job,
            other => panic!("{other:?}"),
        }
    }

    async fn look(&self, id: &str) -> Seen {
        let looked = self.clusters.look(&self.setting, id).await.unwrap();
        looked
            .seen
            .unwrap_or_else(|| panic!("{:?}", looked.problem))
    }

    async fn fetch(&self, job: &Job) -> Result<String, String> {
        self.clusters
            .fetch(&self.setting, job, PLENTY, false, Take::All)
            .await
    }

    /// Names in the results folder.
    fn results(&self) -> Vec<String> {
        let entries = fs::read_dir(self.path("results")).unwrap();
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    async fn open_key(&self) -> String {
        let jobs = self.clusters.jobs(&self.setting).await.unwrap();
        assert_eq!(jobs.open.len(), 1, "{jobs:?}");
        jobs.open[0].key.clone()
    }
}

fn wanted() -> Wanted {
    Wanted {
        target: "small".into(),
        name: "case-1".into(),
        source: Source::Folder {
            command: vec!["python".into(), "run.py".into()],
            fetch: vec!["out".into()],
        },
        resources: Map::from_iter([
            ("time".into(), json!("00:10:00")),
            ("gpus".into(), json!(0)),
        ]),
    }
}

#[tokio::test]
async fn a_job_goes_from_the_plan_to_a_run_in_the_results_folder() {
    let trial = Trial::new("quick");
    let targets = trial.clusters.targets(&trial.setting).await.unwrap();
    assert_eq!(targets[0].name, "small");
    assert_eq!(targets[1].resources["memory"], "64G");
    let check = trial.clusters.check(&trial.setting, "small").await.unwrap();
    assert!(check.answers);

    let shown = trial.plan().await.unwrap();
    assert!(shown.plan.script.contains("#JOB --time=00:10:00"));
    assert_eq!((shown.plan.files, shown.plan.bytes), (1, 8));
    assert_eq!(shown.held.files, 2, "with the file that is left out");
    assert_eq!(trial.made(), 0);

    let outcome = trial
        .clusters
        .submit(&trial.setting, &shown.plan.digest)
        .await;
    let Ok(Outcome::Submitted { job, repeated }) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!((job.name.as_str(), repeated), ("case-1", false));
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert!(jobs.jobs[0].is_own && !jobs.jobs[0].is_missing && jobs.open.is_empty());
    assert_eq!(jobs.jobs[0].seen.last, None, "listing asks no cluster");

    let seen = trial.look(&job.id).await;
    assert_eq!(seen.last.unwrap().status.state, State::Done);
    let log = trial.clusters.log(&trial.setting, &job.id, false).await;
    assert!(log.unwrap().unwrap().ends_with("step 39\n"));

    let offer = trial.clusters.fetch_offer(&trial.setting, &job.id).await;
    let offer = offer.unwrap();
    assert_eq!(offer.size.unwrap().bytes, 100_017);
    assert!(offer.free.unwrap() > 0 && offer.unfinished.is_none());
    let run = trial.fetch(&job).await.unwrap();
    assert_eq!(
        trial.results(),
        [run.as_str()],
        "no unfinished folder is left"
    );

    let places = Places {
        results: trial.setting.results.clone(),
        ..Default::default()
    };
    let listed = runs::list(&places, None).runs;
    let record = listed[0].record.clone().unwrap();
    assert_eq!(
        (listed[0].run_id.as_str(), listed[0].name.as_str()),
        (run.as_str(), "case-1")
    );
    assert_eq!(
        (record.state.as_deref(), record.exit_code),
        (Some("done"), Some(0))
    );
    assert_eq!(record.options.unwrap()["cluster"], "small");
    let notes = record.notes.unwrap();
    assert!(notes[0].contains("small, job 41"), "{notes:?}");
    assert!(notes[1].contains("were not fetched: 1"), "{notes:?}");

    // Again: a run of its own, and the first stays.
    fs::write(trial.path("results").join(&run).join("out/a.csv"), "mine").unwrap();
    let second = trial.fetch(&job).await.unwrap();
    assert_eq!(second, format!("{run}-2"));
    let first = fs::read_to_string(trial.path("results").join(&run).join("out/a.csv"));
    assert_eq!(first.unwrap(), "mine");
}

#[tokio::test]
async fn without_a_program_there_are_no_clusters() {
    let mut trial = Trial::new("");
    trial.setting.chosen = None;
    assert!(trial.clusters.targets(&trial.setting).await.is_err());
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert!(jobs.jobs.is_empty() && jobs.problem.is_none());
}

#[tokio::test]
async fn only_the_plan_that_was_shown_last_can_be_submitted_and_only_once() {
    async fn trial_submit(trial: &Trial, digest: &str) -> Result<Outcome, String> {
        trial.clusters.submit(&trial.setting, digest).await
    }

    let trial = Trial::new("quick");
    assert!(trial_submit(&trial, &"0".repeat(64)).await.is_err());
    let first = trial.plan().await.unwrap().plan.digest;
    fs::write(trial.path("case/run.py"), "print(2)").unwrap();
    let second = trial.plan().await.unwrap().plan.digest;
    assert_ne!(first, second);
    assert!(trial_submit(&trial, &first).await.is_err());
    assert!(
        trial_submit(&trial, &second).await.is_err(),
        "a wrong digest ends the plan"
    );

    let digest = trial.plan().await.unwrap().plan.digest;
    assert!(trial_submit(&trial, &digest).await.is_ok());
    assert!(trial_submit(&trial, &digest).await.is_err());
    assert_eq!(trial.made(), 1);

    // Another program in the settings than the one that made the plan.
    let mut trial = trial;
    let digest = trial.plan().await.unwrap().plan.digest;
    trial.setting.chosen.as_mut().unwrap().folder = Some(trial.path("case"));
    assert!(trial_submit(&trial, &digest).await.is_err());
    assert_eq!(trial.made(), 1);
}

#[tokio::test]
async fn files_that_change_after_the_plan_are_not_submitted() {
    let trial = Trial::new("quick");
    let digest = trial.plan().await.unwrap().plan.digest;
    fs::write(trial.path("case/run.py"), "print(2)").unwrap();
    let outcome = trial
        .clusters
        .submit(&trial.setting, &digest)
        .await
        .unwrap();
    assert!(matches!(outcome, Outcome::Refused { ref message } if message.contains("Plan again")));
    assert_eq!(trial.made(), 0);
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert!(jobs.open.is_empty() && jobs.sending.is_none());
}

#[tokio::test]
async fn an_answer_that_was_lost_never_makes_a_second_job() {
    let trial = Trial::new("quick lost");
    assert!(matches!(
        trial.submit().await.unwrap(),
        Outcome::Open { .. }
    ));
    assert_eq!(trial.made(), 1);

    // Nothing else is submitted meanwhile, also not by a new Studio.
    let digest = trial.plan().await.unwrap().plan.digest;
    let new = Clusters::default();
    new.choose_folder(trial.path("case"));
    let planned = new.plan(&trial.setting, wanted()).await.unwrap();
    assert!(trial
        .clusters
        .submit(&trial.setting, &digest)
        .await
        .is_err());
    let problem = new.submit(&trial.setting, &planned.plan.digest).await;
    assert!(problem.unwrap_err().contains("not settled"));

    // The settings name another folder by now. The first program has to be asked, because only it
    // knows about the job.
    let key = trial.open_key().await;
    let mut other = trial.setting.clone();
    other.chosen.as_mut().unwrap().folder = Some(trial.path("case"));
    let outcome = new.ask_again(&other, &key).await.unwrap();
    assert!(
        matches!(outcome, Outcome::Submitted { repeated: true, .. }),
        "{outcome:?}"
    );
    assert_eq!(trial.made(), 1);
    assert!(new.ask_again(&trial.setting, &key).await.is_err());
}

#[tokio::test]
async fn a_submission_that_broke_off_goes_on_with_the_same_click() {
    let trial = Trial::new("quick dropped");
    let Outcome::Open { message } = trial.submit().await.unwrap() else {
        panic!()
    };
    assert!(message.contains("connection was closed"));
    let key = trial.open_key().await;
    trial.behave("quick offline");
    let outcome = trial.clusters.ask_again(&trial.setting, &key).await;
    assert!(matches!(outcome, Ok(Outcome::Open { .. })));
    trial.behave("quick");
    let outcome = trial.clusters.ask_again(&trial.setting, &key).await;
    assert!(matches!(
        outcome,
        Ok(Outcome::Submitted {
            repeated: false,
            ..
        })
    ));
    assert_eq!(trial.made(), 1);
}

#[tokio::test]
async fn a_submission_with_an_unknown_end_can_be_asked_about_until_the_job_is_found() {
    let trial = Trial::new("quick spent");
    assert!(matches!(
        trial.submit().await.unwrap(),
        Outcome::Open { .. }
    ));
    let key = trial.open_key().await;
    // The connection is still away.
    let again = trial.clusters.ask_again(&trial.setting, &key).await;
    assert!(matches!(again, Ok(Outcome::Open { .. })), "{again:?}");
    trial.behave("quick found");
    let again = trial.clusters.ask_again(&trial.setting, &key).await;
    assert!(
        matches!(again, Ok(Outcome::Submitted { repeated: true, .. })),
        "{again:?}"
    );
    assert_eq!(trial.made(), 1);
}

#[tokio::test]
async fn a_submission_that_was_set_aside_makes_room_for_another() {
    let trial = Trial::new("quick spent");
    trial.submit().await.unwrap();
    let key = trial.open_key().await;
    trial.clusters.set_aside(&trial.setting, &key).unwrap();
    trial.behave("quick");
    assert!(matches!(
        trial.submit().await.unwrap(),
        Outcome::Submitted { .. }
    ));
}

#[tokio::test]
async fn a_click_that_made_no_job_is_kept_until_it_is_dismissed() {
    let trial = Trial::new("quick");
    let digest = trial.plan().await.unwrap().plan.digest;
    fs::write(trial.path("case/run.py"), "print(2)").unwrap();
    trial
        .clusters
        .submit(&trial.setting, &digest)
        .await
        .unwrap();
    // Also for the next Studio, and without the program.
    let mut setting = trial.setting.clone();
    setting.chosen = None;
    let next = Clusters::default();
    let ended = next.jobs(&setting).await.unwrap().ended;
    assert_eq!((ended.len(), ended[0].name.as_str()), (1, "case-1"));
    assert!(ended[0].message.starts_with("Nothing was submitted."));
    next.dismiss(&setting, &ended[0].key).unwrap();
    assert!(next.jobs(&setting).await.unwrap().ended.is_empty());
}

#[tokio::test]
async fn a_submission_that_goes_on_is_listed() {
    let trial = Trial::new("quick slow");
    let digest = trial.plan().await.unwrap().plan.digest;
    let look = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
        assert_eq!(jobs.sending.unwrap().name, "case-1");
    };
    let (done, ()) = tokio::join!(trial.clusters.submit(&trial.setting, &digest), look);
    done.unwrap();
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert!(jobs.sending.is_none() && jobs.ended.is_empty());
}

#[tokio::test]
async fn jobs_of_another_program_or_folder_are_named() {
    let trial = Trial::new("quick");
    trial.job().await;
    assert_eq!(super::work::own_jobs(&trial.setting), 1);
    let mut other = trial.setting.clone();
    other.chosen.as_mut().unwrap().folder = Some(trial.path("case"));
    let mut without = trial.setting.clone();
    without.chosen = None;
    for setting in [&other, &without] {
        assert_eq!(super::work::own_jobs(setting), 0);
        let jobs = trial.clusters.jobs(setting).await.unwrap();
        assert_eq!(jobs.elsewhere[0].jobs, ["case-1 (small)"]);
        assert!(jobs.elsewhere[0]
            .folder
            .as_ref()
            .unwrap()
            .ends_with("start"));
    }
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert!(jobs.elsewhere.is_empty());
}

#[tokio::test]
async fn slashes_at_the_end_of_a_path_do_not_matter() {
    let trial = Trial::new("quick trims");
    let folder = format!("{}/", trial.path("case").display());
    trial.clusters.choose_folder(folder.into());
    let mut wanted = wanted();
    wanted.source = Source::Folder {
        command: vec!["x".into()],
        fetch: vec!["out/".into()],
    };
    let shown = trial.clusters.plan(&trial.setting, wanted).await.unwrap();
    assert_eq!(shown.plan.fetch, ["out"]);
}

#[tokio::test]
async fn a_file_of_the_desktop_among_the_notes_stops_nothing() {
    let trial = Trial::new("quick");
    fs::create_dir_all(trial.path("data/submissions")).unwrap();
    fs::write(trial.path("data/submissions/.DS_Store"), "x").unwrap();
    assert!(matches!(
        trial.submit().await.unwrap(),
        Outcome::Submitted { .. }
    ));
}

#[tokio::test]
async fn a_note_with_the_early_word_unknown_can_be_asked_about() {
    let trial = Trial::new("quick lost");
    trial.submit().await.unwrap();
    let key = trial.open_key().await;
    let note = trial.path("data/submissions").join(&key).join("note.json");
    let text = fs::read_to_string(&note).unwrap();
    assert!(text.contains(r#""step": "asked""#));
    fs::write(&note, text.replace(r#""asked""#, r#""unknown""#)).unwrap();
    assert_eq!(trial.open_key().await, key);
    let again = trial.clusters.ask_again(&trial.setting, &key).await;
    assert!(matches!(again, Ok(Outcome::Submitted { .. })));
}

#[tokio::test]
async fn jobs_of_a_program_without_a_chosen_folder_name_none() {
    let mut trial = Trial::new("");
    let start = trial.setting.chosen.as_mut().unwrap().folder.take();
    fs::create_dir(trial.path("data")).unwrap();
    fs::write(trial.path("data/behaviour"), "quick").unwrap();
    trial.job().await;
    trial.setting.chosen.as_mut().unwrap().folder = start;
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert_eq!(
        (jobs.elsewhere.len(), jobs.elsewhere[0].folder.as_ref()),
        (1, None)
    );
}

#[tokio::test]
async fn a_job_that_the_cluster_refuses_is_settled_and_can_be_planned_anew() {
    let expected =
        "The cluster refused the job: sbatch: error: Invalid account Batch job submission failed";
    let trial = Trial::new("quick refused");
    let refused = Outcome::Refused {
        message: expected.into(),
    };
    assert_eq!(trial.submit().await.unwrap(), refused);
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert!(jobs.open.is_empty() && jobs.jobs.is_empty());
    assert_eq!(
        jobs.ended[0].message,
        format!("Nothing was submitted. {expected}")
    );
    trial.behave("quick");
    trial.job().await;
    assert_eq!(trial.made(), 1);

    // Also when an earlier attempt broke off.
    trial.behave("quick dropped");
    trial.submit().await.unwrap();
    let key = trial.open_key().await;
    trial.behave("quick refused");
    let again = trial.clusters.ask_again(&trial.setting, &key).await;
    assert_eq!(again.unwrap(), refused);
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert!(jobs.open.is_empty());
}

#[tokio::test]
async fn a_job_without_a_number_is_listed_as_unsure_until_it_is_asked_for_again() {
    let trial = Trial::new("quick unheard");
    let Outcome::Open { message } = trial.submit().await.unwrap() else {
        panic!()
    };
    assert!(message.contains("Asking again is safe"), "{message}");
    assert!(message.ends_with("says: ssh timed out after 60 s"));
    let list = || async { trial.clusters.jobs(&trial.setting).await.unwrap() };
    let jobs = list().await;
    assert!(jobs.jobs[0].job.is_unsure && jobs.jobs[0].job.job_id.is_empty());
    let again = trial.clusters.ask_again(&trial.setting, &jobs.open[0].key);
    assert!(matches!(
        again.await,
        Ok(Outcome::Submitted { repeated: true, .. })
    ));
    let jobs = list().await;
    assert!(!jobs.jobs[0].job.is_unsure && jobs.jobs[0].is_own && jobs.open.is_empty());
    assert_eq!((jobs.jobs.len(), trial.made()), (1, 1));
}

#[tokio::test]
async fn a_job_that_the_program_could_not_note_is_named_and_found_again() {
    let trial = Trial::new("quick full");
    let Outcome::Open { message } = trial.submit().await.unwrap() else {
        panic!()
    };
    assert!(message.contains("The number of the job is 41"), "{message}");
    let key = trial.open_key().await;
    let again = trial.clusters.ask_again(&trial.setting, &key).await;
    assert!(matches!(
        again,
        Ok(Outcome::Submitted { repeated: true, .. })
    ));
    assert_eq!(trial.made(), 1);
}

#[tokio::test]
async fn the_plan_says_what_applies_and_what_is_left_out_when_the_program_tells() {
    let trial = Trial::new("quick");
    let mut wanted = wanted();
    wanted.resources = Map::from_iter([("partition".into(), json!("trial"))]);
    let shown = trial.clusters.plan(&trial.setting, wanted).await.unwrap();
    let applied = shown.plan.resources.unwrap();
    assert_eq!(applied["time"], "00:30:00", "not the usual default");
    assert_eq!(applied["cpus_per_task"], 4);
    let left = shown.plan.left_out.unwrap();
    assert_eq!((left.files, left.names), (1, vec!["left.tmp".to_string()]));

    // Without the optional fields all goes on.
    trial.behave("quick older");
    let targets = trial.clusters.targets(&trial.setting).await.unwrap();
    assert!(targets[0].kinds.is_empty());
    let shown = trial.plan().await.unwrap();
    assert!(shown.plan.resources.is_none() && shown.plan.left_out.is_none());
    let job = trial.job().await;
    let offer = trial.clusters.fetch_offer(&trial.setting, &job.id).await;
    assert!(offer.unwrap().size.unwrap().incomplete.is_empty());
}

#[tokio::test]
async fn an_incomplete_result_is_named_before_the_fetch() {
    let trial = Trial::new("quick partial");
    let job = trial.job().await;
    let offer = trial.clusters.fetch_offer(&trial.setting, &job.id).await;
    assert_eq!(offer.unwrap().size.unwrap().incomplete, ["out"]);
    let problem = trial.fetch(&job).await.unwrap_err();
    assert!(problem.starts_with("Some results are missing"), "{problem}");
}

/// A job whose second result is missing.
async fn job_without_a_report(trial: &Trial) -> Job {
    let mut wanted = wanted();
    let Source::Folder { fetch, .. } = &mut wanted.source else {
        panic!()
    };
    fetch.push("report.csv".into());
    let shown = trial.clusters.plan(&trial.setting, wanted).await.unwrap();
    let submitted = trial.clusters.submit(&trial.setting, &shown.plan.digest);
    match submitted.await.unwrap() {
        Outcome::Submitted { job, .. } => job,
        other => panic!("{other:?}"),
    }
}

async fn take(trial: &Trial, job: &Job, take: Take) -> Result<String, String> {
    let work = trial
        .clusters
        .fetch(&trial.setting, job, PLENTY, false, take);
    work.await
}

#[tokio::test]
async fn what_is_there_of_a_failed_job_becomes_a_run_that_says_what_it_lacks() {
    let trial = Trial::new("failing partial");
    let job = job_without_a_report(&trial).await;
    assert!(take(&trial, &job, Take::All).await.is_err());
    let first = take(&trial, &job, Take::WhatIsThere).await.unwrap();
    assert_eq!(trial.results(), [first.as_str()]);
    let places = Places {
        results: trial.setting.results.clone(),
        ..Default::default()
    };
    let listed = runs::list(&places, None).runs.remove(0);
    assert_eq!(listed.name, "case-1 (incomplete)");
    let record = listed.record.unwrap();
    // Nobody had looked at the job before.
    assert_eq!(
        (record.state.as_deref(), record.exit_code),
        (Some("failed"), Some(3))
    );
    let notes = record.notes.unwrap();
    assert!(
        notes[0].contains("Missing or not whole: report.csv."),
        "{notes:?}"
    );
    let log = runs::log_tail(&places, &first).unwrap();
    assert!(log.contains("step 39") && log.contains("== errors of the job ==\nno error"));

    // When the rest is there, a whole run stands beside it.
    trial.behave("failing");
    let second = take(&trial, &job, Take::WhatIsThere).await.unwrap();
    assert_eq!(trial.results(), [first.clone(), second.clone()]);
    let record = trial.path("results").join(&second).join("studio-run.json");
    assert!(!fs::read_to_string(record).unwrap().contains("incomplete"));
    assert!(!trial
        .path("results")
        .join(&second)
        .join("studio-run.log")
        .exists());
}

#[tokio::test]
async fn an_unfinished_job_gives_a_run_only_when_the_user_agrees() {
    let trial = Trial::new("running partial");
    let job = job_without_a_report(&trial).await;
    let problem = take(&trial, &job, Take::WhatIsThere).await.unwrap_err();
    assert!(problem.contains("not known to have ended"), "{problem}");
    assert!(trial.results().is_empty() && trial.clusters.fetching().is_none());
    let run = take(&trial, &job, Take::WhileItRuns).await.unwrap();
    let record = trial.path("results").join(run).join("studio-run.json");
    let record: Value = serde_json::from_slice(&fs::read(record).unwrap()).unwrap();
    assert!(record["state"].is_null());
    assert!(record["notes"]
        .to_string()
        .contains("the job had not ended"));
}

#[tokio::test]
async fn a_transfer_that_broke_off_is_not_what_is_there() {
    let trial = Trial::new("quick partial short");
    let job = job_without_a_report(&trial).await;
    let problem = take(&trial, &job, Take::WhatIsThere).await.unwrap_err();
    assert!(problem.starts_with("Files are missing"), "{problem}");
    assert!(trial.results().iter().all(|name| name.starts_with('.')));

    // The end of the job is known by now, but the cluster cannot say how much there is.
    trial.behave("quick partial offline");
    let problem = take(&trial, &job, Take::WhatIsThere).await.unwrap_err();
    assert!(problem.contains("did not answer"), "{problem}");

    // Without the command nobody can tell, and the run says that.
    trial.behave("quick partial no-size");
    let run = take(&trial, &job, Take::WhatIsThere).await.unwrap();
    let record = trial.path("results").join(run).join("studio-run.json");
    let record = fs::read_to_string(record).unwrap();
    assert!(record.contains("cannot say how much there was"), "{record}");
}

#[tokio::test]
async fn unfinished_files_are_in_no_run_and_are_named_when_only_a_part_is_taken() {
    fn below_is_whole(run: &Path) -> bool {
        !below(run).iter().any(|name| name.contains("-partial"))
    }

    let trial = Trial::new("quick partial cut");
    let job = job_without_a_report(&trial).await;
    let run = take(&trial, &job, Take::WhatIsThere).await.unwrap();
    let run = trial.path("results").join(run);
    assert!(below_is_whole(&run) && run.join("out/a.csv").is_file());
    let record = fs::read_to_string(run.join("studio-run.json")).unwrap();
    assert!(record.contains("Cut off on the way"), "{record}");
    assert!(
        record.contains(": out/deep/last.bin, out/first.bin, report.csv."),
        "{record}"
    );

    // They do not count as arrived, and the fetch can still go on with them.
    trial.behave("quick partial cut short");
    let problem = take(&trial, &job, Take::WhatIsThere).await.unwrap_err();
    assert!(problem.starts_with("Files are missing"), "{problem}");
    let unfinished = trial.clusters.fetch_offer(&trial.setting, &job.id).await;
    let unfinished = unfinished.unwrap().unfinished.unwrap();
    assert_eq!((unfinished.cut, unfinished.cut_bytes), (3, 15));

    trial.behave("quick cut");
    let whole = take(&trial, &job, Take::All).await.unwrap();
    let whole = trial.path("results").join(whole);
    assert!(below_is_whole(&whole) && whole.join("out/a.csv").is_file());
    let record = fs::read_to_string(whole.join("studio-run.json")).unwrap();
    assert!(!record.contains("Cut off"), "{record}");
}

#[tokio::test]
async fn unfinished_files_beside_the_run_of_a_case_do_not_keep_it_deep_in_its_folder() {
    let trial = trial_with_case("quick cut", "");
    let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
    let digest = plan.await.unwrap().plan.digest;
    let outcome = trial.clusters.submit(&trial.setting, &digest).await;
    let Ok(Outcome::Submitted { job, .. }) = outcome else {
        panic!("{outcome:?}")
    };
    let runs = trial.setting.results.clone().unwrap();
    let run = trial.fetch(&job).await.unwrap();
    assert!(runs.join(&run).join("a.csv").is_file());
    assert_eq!(trial.results(), [run]);
}

/// The job wrote its files like NumerixWeave, in the folder `results` of its run.
async fn fetched_case(put: impl FnOnce(&Path)) -> (Trial, Places, String) {
    let trial = trial_with_case("quick", "");
    put(&trial.path("start/results/results"));
    let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
    let digest = plan.await.unwrap().plan.digest;
    let outcome = trial.clusters.submit(&trial.setting, &digest).await;
    let Ok(Outcome::Submitted { job, .. }) = outcome else {
        panic!("{outcome:?}")
    };
    let run = trial.fetch(&job).await.unwrap();
    let places = Places {
        results: trial.setting.results.clone(),
        ..Default::default()
    };
    (trial, places, run)
}

#[tokio::test]
async fn a_fetched_run_is_read_with_the_regions_and_sets_of_its_solver() {
    fn copy(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap().flatten() {
            let to = to.join(entry.file_name());
            match entry.path().is_dir() {
                true => copy(&entry.path(), &to),
                false => fs::write(to, fs::read(entry.path()).unwrap()).unwrap(),
            }
        }
    }
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/view/tests/solver/beam");
    let (_trial, places, run) = fetched_case(|results| copy(&from, &results.join("bar"))).await;
    let found = runs::details(&places, &run).unwrap();
    assert!(found.has_results && !found.can_index && !found.can_renew);
    let views = crate::view::open::Views::default();
    let opened = views
        .open(runs::results_in(&places, &places.results.as_ref().unwrap().join(&run)).unwrap())
        .unwrap();
    let overview = serde_json::to_value(opened.overview()).unwrap();
    assert_eq!(overview["has_regions"], true);
    let sets = overview["node_sets"].to_string();
    assert!(sets.contains("left") && sets.contains("right"), "{sets}");
    assert_eq!(overview["steps"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn a_fetched_run_without_an_index_is_offered_as_an_older_one() {
    let (_trial, places, run) = fetched_case(|results| {
        let step = results.join("_chunks/step_000000");
        fs::create_dir_all(&step).unwrap();
        let head = r#"{"step": 0, "fields": {"c": {"shape": [2, 1, 1], "dtype": "int8"}}}"#;
        fs::write(step.join("meta.json"), head).unwrap();
        fs::write(step.join("c.bin"), [1, 2]).unwrap();
    })
    .await;
    let found = runs::details(&places, &run).unwrap();
    assert!(!found.has_results && found.can_index);
}

#[tokio::test]
async fn nothing_makes_no_run() {
    let trial = Trial::new("not-started");
    let job = job_without_a_report(&trial).await;
    let problem = take(&trial, &job, Take::WhatIsThere).await.unwrap_err();
    assert!(problem.contains("nothing to make a run of"), "{problem}");
}

#[test]
fn a_later_error_counts_as_no_job_only_when_the_program_looked_for_one() {
    let settled = |code: &str, is_first| {
        let trouble = Trouble::Said {
            code: code.into(),
            message: String::new(),
        };
        super::work::is_surely_no_job(&trouble, is_first)
    };
    for code in ["digest_differs", "send_failed", "refused"] {
        assert!(settled(code, true) && settled(code, false), "{code}");
    }
    for code in ["invalid_request", "bad_settings", "unknown_target"] {
        assert!(settled(code, true) && !settled(code, false), "{code}");
    }
    for code in [
        "cluster_error",
        "local_error",
        "id_used",
        "in_progress",
        "interrupted",
        "answer_lost",
        "not_recorded",
        "submission_unknown",
        "new",
    ] {
        assert!(!settled(code, true) && !settled(code, false), "{code}");
    }
    assert!(!super::work::is_surely_no_job(&Trouble::Stopped, true));
}

#[tokio::test]
async fn a_note_that_cannot_be_read_stops_every_submission() {
    let trial = Trial::new("quick");
    let folder = trial.path("data/submissions/x");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("note.json"), "{").unwrap();
    let digest = trial.plan().await.unwrap().plan.digest;
    assert!(trial
        .clusters
        .submit(&trial.setting, &digest)
        .await
        .is_err());
    assert_eq!(trial.made(), 0);
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert!(jobs.problem.unwrap().contains("note.json"));
}

#[tokio::test]
async fn answers_that_do_not_fit_are_no_plan() {
    for (words, expected) in [
        ("other", "another request"),
        ("bad-digest", "digest"),
        ("hidden", "cannot be shown"),
        ("noise", "some warning"),
        ("version", "version 1"),
        ("huge", "too long"),
    ] {
        let trial = Trial::new(words);
        let problem = trial.plan().await.unwrap_err();
        assert!(problem.contains(expected), "{words}: {problem}");
        assert!(trial.clusters.submit(&trial.setting, "--id").await.is_err());
    }
}

#[tokio::test]
async fn an_answer_about_something_else_is_not_used() {
    let trial = Trial::new("quick");
    let digest = trial.plan().await.unwrap().plan.digest;
    trial.behave("quick other");
    let outcome = trial.clusters.submit(&trial.setting, &digest).await;
    assert!(
        matches!(outcome, Ok(Outcome::Open { ref message }) if message.contains("another cluster")),
        "{outcome:?}"
    );
    trial.behave("quick");
    let key = trial.open_key().await;
    trial
        .clusters
        .ask_again(&trial.setting, &key)
        .await
        .unwrap();
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    let id = &jobs.jobs[0].job.id;
    trial.behave("quick other");
    let looked = trial.clusters.look(&trial.setting, id).await.unwrap();
    assert!(looked.seen.is_none() && !looked.is_silent);
    let unknown = trial
        .clusters
        .look(&trial.setting, "unknown")
        .await
        .unwrap();
    assert!(unknown.problem.is_some() && !unknown.is_silent);
    assert!(trial.clusters.log(&trial.setting, id, false).await.is_err());
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert_eq!(jobs.jobs[0].seen.last, None);
}

#[tokio::test]
async fn a_failure_that_is_called_a_success_is_no_answer() {
    let trial = Trial::new("quick");
    let job = trial.job().await;
    trial.behave("offline liar");
    let problem = trial.clusters.cancel(&trial.setting, &job.id).await;
    assert!(problem.unwrap_err().contains("different things"));
}

#[tokio::test]
async fn the_last_look_stays_when_the_cluster_does_not_answer() {
    let trial = Trial::new("running");
    let job = trial.job().await;
    let seen = trial.look(&job.id).await;
    assert_eq!(seen.last.as_ref().unwrap().status.state, State::Running);
    trial.behave("offline");
    let looked = trial.clusters.look(&trial.setting, &job.id).await.unwrap();
    assert!(looked.problem.unwrap().contains("No route to host") && looked.is_silent);
    let kept = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert_eq!(kept.jobs[0].seen, seen);

    trial.behave("forgotten");
    let seen = trial.look(&job.id).await;
    assert_eq!(seen.last.unwrap().status.state, State::Unknown);
    assert_eq!(seen.before.unwrap().status.state, State::Running);
    trial.behave("failing");
    trial.look(&job.id).await;
    trial.behave("forgotten");
    let seen = trial.look(&job.id).await;
    let last = seen.last.unwrap().status;
    assert_eq!((last.state, last.exit_code), (State::Failed, Some(3)));
}

#[tokio::test]
async fn a_cancelled_job_says_so_at_the_next_look() {
    let trial = Trial::new("running");
    let job = trial.job().await;
    trial
        .clusters
        .cancel(&trial.setting, &job.id)
        .await
        .unwrap();
    let seen = trial.look(&job.id).await;
    assert_eq!(seen.last.unwrap().status.state, State::Cancelled);
    for id in ["--help", "../x", "a b", ""] {
        assert!(trial.clusters.cancel(&trial.setting, id).await.is_err());
    }
}

#[tokio::test]
async fn names_and_logs_cannot_act_on_the_screen() {
    let trial = Trial::new("quick");
    let job = trial.job().await;
    trial.behave("quick signs");
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert_eq!((jobs.jobs.len(), jobs.left_out), (1, 4));
    assert_eq!(jobs.jobs[0].job.name, "\u{fffd}[2Jcase\u{fffd}\u{fffd}");
    let log = trial.clusters.log(&trial.setting, &job.id, false).await;
    let log = log.unwrap().unwrap();
    assert_eq!(log, "red\u{fffd}]0;title\u{fffd} 10 %\n20 %\nend\u{fffd}\n");
}

#[tokio::test]
async fn a_program_that_hangs_is_ended_with_studio_and_the_job_is_asked_for_later() {
    let trial = Trial::new("hang");
    let digest = trial.plan().await.unwrap().plan.digest;
    let begun = Instant::now();
    let submit = trial.clusters.submit(&trial.setting, &digest);
    let close = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        trial.clusters.close_within(Duration::from_secs(10)).await;
    };
    let (outcome, ()) = tokio::join!(submit, close);
    assert!(matches!(outcome, Ok(Outcome::Open { .. })), "{outcome:?}");
    assert!(begun.elapsed() < Duration::from_secs(8));
    trial.behave("quick");
    let next = Clusters::default();
    let key = trial.open_key().await;
    let outcome = next.ask_again(&trial.setting, &key).await.unwrap();
    assert!(matches!(outcome, Outcome::Submitted { .. }));
    assert_eq!(trial.made(), 1);
}

#[tokio::test]
async fn a_stopped_fetch_is_no_run_and_goes_on() {
    let trial = Trial::new("quick");
    let job = trial.job().await;
    trial.behave("quick slow");
    let stop = async {
        // Until the first of the files is there.
        while trial.clusters.fetching().is_none_or(|news| news.bytes == 0) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(trial.fetch(&job).await.unwrap_err().contains("already"));
        trial.clusters.stop_fetching().await;
    };
    let (stopped, ()) = tokio::join!(trial.fetch(&job), stop);
    assert_eq!(stopped.unwrap_err(), "Stopped.");
    assert_eq!(trial.clusters.fetching(), None);
    let places = Places {
        results: trial.setting.results.clone(),
        ..Default::default()
    };
    assert!(runs::list(&places, None).runs.is_empty());
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert!(jobs.jobs[0].unfinished);

    trial.behave("quick");
    let offer = trial.clusters.fetch_offer(&trial.setting, &job.id).await;
    assert!(offer.unwrap().unfinished.unwrap().bytes > 0);
    let run = trial.fetch(&job).await.unwrap();
    assert_eq!(trial.results(), [run]);
}

#[tokio::test]
async fn a_fetch_that_cannot_go_on_starts_again_beside_it() {
    let trial = Trial::new("quick short");
    let job = trial.job().await;
    let problem = trial.fetch(&job).await.unwrap_err();
    assert!(problem.starts_with("Files are missing"), "{problem}");
    let hidden = format!(".nw-fetch-{}", job.id);
    fs::write(trial.path("results").join(&hidden).join("mine"), "x").unwrap();
    trial.behave("quick");
    let problem = trial.fetch(&job).await.unwrap_err();
    assert!(problem.contains("Start again in a new folder"), "{problem}");
    let run = trial
        .clusters
        .fetch(&trial.setting, &job, PLENTY, true, Take::All)
        .await;
    assert_eq!(trial.results(), [hidden, run.unwrap()]);
}

#[tokio::test]
async fn results_that_lead_out_or_never_end_are_not_taken_in() {
    for (words, most, expected) in [
        ("links", PLENTY, "links or special files"),
        ("elsewhere", PLENTY, "another folder"),
        ("endless", 3_000_000, "More arrived"),
        ("", 10, "More arrived"),
    ] {
        let trial = Trial::new(&format!("quick {words}"));
        let job = trial.job().await;
        let fetched = trial
            .clusters
            .fetch(&trial.setting, &job, most, false, Take::All)
            .await;
        assert!(fetched.unwrap_err().contains(expected), "{words}");
        let hidden = trial.results();
        assert!(
            hidden.iter().all(|name| name.starts_with('.')),
            "{hidden:?}"
        );
    }
}

#[tokio::test]
async fn a_link_in_the_place_of_the_folder_is_not_followed() {
    let trial = Trial::new("quick");
    let job = trial.job().await;
    let hidden = trial.path("results").join(format!(".nw-fetch-{}", job.id));
    std::os::unix::fs::symlink(trial.path("case"), &hidden).unwrap();
    let run = trial.fetch(&job).await.unwrap();
    assert!(trial.path("results").join(run).join("out/a.csv").is_file());
    assert_eq!(fs::read_dir(trial.path("case")).unwrap().count(), 2);
}

#[tokio::test]
async fn a_program_without_the_command_size_is_no_problem() {
    let trial = Trial::new("quick no-size");
    let job = trial.job().await;
    let offer = trial.clusters.fetch_offer(&trial.setting, &job.id).await;
    let offer = offer.unwrap();
    assert!(offer.size.is_none() && offer.problem.is_none());
    trial.behave("quick offline");
    let offer = trial.clusters.fetch_offer(&trial.setting, &job.id).await;
    assert!(offer.unwrap().problem.is_some());
}

#[tokio::test]
async fn a_run_that_is_fetched_too_early_says_so() {
    let trial = Trial::new("running");
    let job = trial.job().await;
    trial.look(&job.id).await;
    let run = trial.fetch(&job).await.unwrap();
    let record = fs::read(trial.path("results").join(run).join("studio-run.json")).unwrap();
    let record: Value = serde_json::from_slice(&record).unwrap();
    assert_eq!(record["state"], Value::Null);
    assert!(record["notes"][1].as_str().unwrap().contains("incomplete"));
}

#[test]
fn a_path_that_leaves_the_folder_is_not_asked_for() {
    for path in ["../x", ".note", "/etc", "a/../b", "", ".", "a//b", "a\\b"] {
        let mut wanted = wanted();
        wanted.source = Source::Folder {
            command: vec!["x".into()],
            fetch: vec![path.into()],
        };
        assert!(super::work::check_wanted(&wanted).is_err(), "{path}");
    }
}

/// A trial with NumerixWeave on this computer, as another stand-in, and a case to pack.
fn trial_with_case(behaviour: &str, packer: &str) -> Trial {
    let mut trial = Trial::new(behaviour);
    let program = trial.path("numerixweave-capabilities");
    let stand_in = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand_in_packer.py");
    written::program(&program, fs::read(stand_in).unwrap());
    fs::create_dir(trial.path("mine")).unwrap();
    fs::write(trial.path("mine/beam.yaml"), "name: beam").unwrap();
    fs::write(trial.path("mine/packer"), packer).unwrap();
    trial.setting.tools = Some(Tools {
        program,
        readable: vec![],
    });
    trial
}

fn wanted_case(trial: &Trial) -> Wanted {
    Wanted {
        source: Source::Case {
            path: trial.path("mine/beam.yaml"),
            program: "/opt/nw/bin/numerixweave-capabilities".into(),
            options: RunWith {
                backend: "cuda".into(),
                processes: Some(2),
            },
        },
        ..wanted()
    }
}

/// Everything below a folder, by name.
fn below(folder: &Path) -> Vec<String> {
    let mut found = vec![];
    let mut pending = vec![folder.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(next).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(folder).unwrap().display().to_string();
            match path.is_dir() {
                true => pending.push(path),
                false => found.push(name),
            }
        }
    }
    found.sort();
    found
}

#[tokio::test]
async fn a_case_is_packed_and_its_approval_is_written_only_at_the_click() {
    let trial = trial_with_case("quick dropped", "");
    assert_eq!(trial.clusters.case_problem(&trial.setting).await, None);
    let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
    let shown = plan.await.unwrap();
    let folder = PathBuf::from(&shown.folder);
    assert!(folder.starts_with(trial.path("data")));
    let files = [
        "bundle/bundle.json",
        "bundle/case.yaml",
        "bundle/experiment.lock.json",
        "bundle/inputs/1/mesh.inp",
    ];
    assert_eq!(below(&folder), files, "no approval before the click");
    assert_eq!(shown.plan.files, 4);
    assert_eq!(shown.plan.fetch, ["bundle/runs"]);
    let words = "/opt/nw/bin/numerixweave-capabilities run-bundle bundle --approval approval.json";
    assert_eq!(shown.command.join(" "), words);
    let packed = shown.packed.unwrap();
    assert_eq!(
        (packed.title.as_str(), packed.version.as_str()),
        ("Bär", "1.2")
    );
    assert_eq!(packed.warnings, ["The mesh is coarse."]);
    assert_eq!(packed.differences.len(), 1);
    assert!(packed.lock.contains("/mine/frozen/beam-"));

    // The connection breaks off, and the next attempt has the same approval.
    let digest = &shown.plan.digest;
    let outcome = trial.clusters.submit(&trial.setting, digest).await;
    assert!(matches!(outcome, Ok(Outcome::Open { .. })), "{outcome:?}");
    let written = fs::read(folder.join("approval.json")).unwrap();
    let key = trial.open_key().await;
    let outcome = trial.clusters.ask_again(&trial.setting, &key).await;
    let Ok(Outcome::Submitted { job, .. }) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(trial.made(), 1);
    assert!(!folder.exists());
    let sent = fs::read(trial.path("start/approval-of-last-job.json")).unwrap();
    assert_eq!(sent, written);
    let approval: Value = serde_json::from_slice(&sent).unwrap();
    let approved = approval["approved_at"].as_str().unwrap();
    assert!(approved.starts_with("20") && approved.ends_with('Z'));
    let expected = json!({
        "format": "numerixweave-run-approval", "version": 1, "id": key,
        "bundle_digest": packed.digest, "run_options": {"backend": "cuda", "processes": 2},
        "approved_at": approved, "client": approval["client"],
    });
    assert_eq!(approval, expected);

    // The run lies deep in the bundle, and becomes a run like any other.
    let run = trial.fetch(&job).await.unwrap();
    assert_eq!(trial.results(), [run.as_str()], "nothing is left beside it");
    let files = ["a.csv", "deep/b.bin", "started-1.json", "studio-run.json"];
    assert_eq!(below(&trial.path("results").join(&run)), files);
    let record = fs::read_to_string(trial.path("results").join(run).join("studio-run.json"));
    assert!(record.unwrap().contains(&packed.digest));
}

#[tokio::test]
async fn a_case_that_was_not_started_says_that_there_may_be_no_results() {
    let trial = trial_with_case("quick", "");
    let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
    let digest = plan.await.unwrap().plan.digest;
    let outcome = trial.clusters.submit(&trial.setting, &digest).await;
    let Ok(Outcome::Submitted { job, .. }) = outcome else {
        panic!("{outcome:?}");
    };
    trial.behave("not-started");
    trial.look(&job.id).await;
    let problem = trial.fetch(&job).await.unwrap_err();
    assert!(
        problem.contains("started nothing, so there may be no results"),
        "{problem}"
    );
    assert!(problem.contains("Some results are missing."), "{problem}");
}

#[tokio::test]
async fn the_path_of_numerixweave_is_remembered_for_its_cluster() {
    let trial = trial_with_case("quick", "");
    let known = || async {
        let targets = trial.clusters.targets(&trial.setting).await.unwrap();
        targets
            .into_iter()
            .map(|t| t.nw_program)
            .collect::<Vec<_>>()
    };
    let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
    let digest = plan.await.unwrap().plan.digest;
    assert_eq!(known().await, [None, None]);
    trial
        .clusters
        .submit(&trial.setting, &digest)
        .await
        .unwrap();
    let path = Some("/opt/nw/bin/numerixweave-capabilities".to_string());
    assert_eq!(known().await, [path, None]);
    let mut other = trial.setting.clone();
    other.chosen.as_mut().unwrap().folder = Some(trial.path("case"));
    let targets = trial.clusters.targets(&other).await.unwrap();
    assert_eq!(
        targets[0].nw_program, None,
        "another program has other clusters"
    );
}

/// Names of folders for plans in the folder of Studio.
fn left(trial: &Trial) -> Vec<String> {
    let entries = fs::read_dir(trial.path("data/plans")).unwrap().flatten();
    let names = entries.map(|entry| entry.file_name().into_string().unwrap());
    let mut names: Vec<_> = names
        .filter(|name| name.starts_with("case-") || name.starts_with("plan-"))
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn the_copy_of_a_packed_case_goes_with_studio() {
    let trial = trial_with_case("quick", "");
    let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
    plan.await.unwrap();
    assert_eq!(left(&trial).len(), 1);
    trial.clusters.close_within(Duration::from_secs(1)).await;
    assert!(left(&trial).is_empty());
}

#[tokio::test]
async fn copies_that_stayed_behind_are_removed_unless_a_submission_needs_them() {
    let trial = trial_with_case("quick dropped", "");
    let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
    let digest = plan.await.unwrap().plan.digest;
    trial
        .clusters
        .submit(&trial.setting, &digest)
        .await
        .unwrap();
    let needed = left(&trial);
    assert_eq!(needed.len(), 1);
    let data = trial.path("data");
    let plans = data.join("plans");
    fs::create_dir_all(plans.join("case-old/bundle")).unwrap();
    fs::create_dir(plans.join("plan-old")).unwrap();
    std::os::unix::fs::symlink(trial.path("mine"), plans.join("case-link")).unwrap();
    // Without a chosen folder the cluster program works here, and may name its own things like this.
    fs::create_dir(data.join("case-1-20261230")).unwrap();
    fs::write(data.join("case-1-20261230/job.json"), "{}").unwrap();

    // A note that cannot be read may name any of them.
    let broken = data.join("submissions/x");
    fs::create_dir(&broken).unwrap();
    fs::write(broken.join("note.json"), "{").unwrap();
    let next = Clusters::default();
    assert!(next.clean_up(&trial.setting).is_err());
    assert_eq!(left(&trial).len(), 4);
    fs::remove_dir_all(broken).unwrap();

    next.clean_up(&trial.setting).unwrap();
    let mut expected = vec!["case-link".to_string(), needed[0].clone()];
    expected.sort();
    assert_eq!(left(&trial), expected);
    assert!(trial.path("mine/beam.yaml").is_file());
    assert!(data.join("case-1-20261230/job.json").is_file());

    // Nor is anything removed when the folder itself is a link.
    let mut linked = trial.setting.clone();
    linked.data = trial.path("linked");
    std::os::unix::fs::symlink(trial.path("mine"), &linked.data).unwrap();
    fs::create_dir_all(trial.path("mine/plans/case-mine")).unwrap();
    next.clean_up(&linked).unwrap();
    assert!(trial.path("mine/plans/case-mine").is_dir());
}

#[tokio::test]
async fn a_packed_case_that_changed_is_not_approved() {
    let trial = trial_with_case("quick", "");
    let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
    let shown = plan.await.unwrap();
    let folder = PathBuf::from(&shown.folder);
    fs::write(folder.join("bundle/inputs/1/mesh.inp"), "*NODE!").unwrap();
    let digest = &shown.plan.digest;
    let problem = trial.clusters.submit(&trial.setting, digest).await;
    assert!(problem.unwrap_err().contains("Something changed"));
    assert!(!folder.exists(), "the folder goes with its plan");
    assert_eq!(trial.made(), 0);
    let jobs = trial.clusters.jobs(&trial.setting).await.unwrap();
    assert!(jobs.open.is_empty());
}

#[tokio::test]
async fn a_case_that_cannot_be_packed_says_why() {
    for (words, expected) in [
        ("not-ready", "The mesh is missing."),
        ("refuses", "absolute path"),
        ("problem", "case.yaml has changed"),
        ("forged", "does not belong to its files"),
        ("other", "not the one that NumerixWeave names"),
    ] {
        let trial = trial_with_case("", words);
        let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
        let problem = plan.await.unwrap_err();
        assert!(problem.contains(expected), "{words}: {problem}");
        assert!(!problem.contains("small"), "only what stops it");
        assert!(left(&trial).is_empty(), "{words}");
    }
}

#[tokio::test]
async fn an_older_numerixweave_or_none_is_named_as_the_reason() {
    let mut trial = trial_with_case("", "");
    fs::write(trial.path("old"), "").unwrap();
    let problem = trial.clusters.case_problem(&trial.setting).await;
    assert!(problem.unwrap().contains("cannot pack a case"));
    trial.setting.tools.as_mut().unwrap().program = trial.path("gone");
    let problem = trial.clusters.case_problem(&trial.setting).await;
    assert!(problem.unwrap().contains("no NumerixWeave"));
    trial.setting.tools = None;
    assert!(trial.clusters.case_problem(&trial.setting).await.is_some());
    let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
    assert!(plan.await.is_err());
}

#[tokio::test]
async fn a_packed_case_is_sent_whole_or_not_at_all() {
    let trial = trial_with_case("", "");
    // The stand-in leaves these out.
    let packer = fs::read_to_string(trial.path("numerixweave-capabilities")).unwrap();
    let packer = packer.replace("mesh.inp", "mesh.tmp");
    written::program(&trial.path("numerixweave-capabilities"), packer);
    let plan = trial.clusters.plan(&trial.setting, wanted_case(&trial));
    let problem = plan.await.unwrap_err();
    assert!(problem.contains("leaves out *.tmp"), "{problem}");
}

#[tokio::test]
async fn the_options_of_an_approval_name_what_the_case_runs_on() {
    let check = |backend: &str, processes| {
        let backend = backend.into();
        RunWith { backend, processes }.check()
    };
    assert!(check("cpu", None).is_ok() && check("cuda", Some(64)).is_ok());
    assert!(check("", None).is_err() && check("cpu\n", None).is_err());
    assert!(check("cpu", Some(0)).is_err() && check("cpu", Some(65)).is_err());
    for program in [
        "",
        "-x",
        "A=1",
        "a\nb",
        "~/nw/bin/x",
        "$HOME/x",
        "/a/$USER/x",
    ] {
        assert!(super::bundle::command(program).is_err(), "{program}");
    }
}

#[test]
fn a_path_that_only_a_shell_reads_asks_for_the_full_one() {
    for path in ["~/x", "$HOME/x"] {
        let problem = super::bundle::command(path).unwrap_err();
        assert!(problem.contains("full path"), "{problem}");
    }
}

#[test]
fn an_exit_code_is_explained_for_a_case_only() {
    assert!(super::bundle::about_exit(78).unwrap().contains("nothing"));
    assert!(super::bundle::about_exit(1).is_none());
}

/// An agent reaches only what `agent/table.rs` names, and nothing there leads to a cluster or an
/// approval.
#[test]
fn the_side_of_the_agent_knows_no_cluster() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent");
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("crate::cluster"), "{}", path.display());
    }
}

#[test]
fn answers_are_read_as_the_document_describes_them() {
    let read = |value: Value| value.as_object().unwrap().clone();
    let target = json!({"name": "gpu", "kind": "slurm", "default": true, "partitions": ["a", "b"],
        "resources": {"partition": "a", "account": null, "time": "04:00:00", "gpus": 1}});
    let mut target = target;
    target["resource_kinds"] =
        json!({"account": "text", "gpus": "number", "time": "colour", "unknown": "text"});
    let found = answers::targets(&read(json!({"targets": [target]}))).unwrap();
    assert_eq!(
        Value::Object(found[0].kinds.clone()),
        json!({"account": "text", "gpus": "number"})
    );
    assert!(found[0].is_default && found[0].resources["account"].is_null());
    assert!(answers::targets(&read(json!({"targets": [target, target]}))).is_err());
    for bad in [
        json!({"name": "-x", "resources": {}}),
        json!({"name": "x", "resources": {"a": [1]}}),
        json!({"name": "x\ny", "resources": {}}),
        json!({"name": "x", "resources": {"time": "1\n#JOB"}}),
    ] {
        assert!(
            answers::targets(&read(json!({"targets": [bad]}))).is_err(),
            "{bad}"
        );
    }
    let status = read(
        json!({"id": "a", "job_id": "1", "state": "failed", "scheduler_state": "TIMEOUT",
        "exit_code": null, "started_at": "2026-09-22T09:01:00+00:00", "ended_at": null}),
    );
    let found = answers::status(&status, "a").unwrap();
    assert_eq!(
        (found.state, found.word.as_deref()),
        (State::Failed, Some("TIMEOUT"))
    );
    let new = read(json!({"id": "a", "state": "paused"}));
    assert_eq!(answers::status(&new, "a").unwrap().state, State::Unknown);
    let long = "x".repeat(1_500_000);
    let log = answers::log(&read(json!({"id": "a", "exists": true, "text": long})), "a");
    assert!(log.unwrap().unwrap().len() < 1_000_100);
}

/// As the window sends it.
#[test]
fn what_the_window_sends_is_read() {
    let sent = json!({"target": "small", "name": "a", "resources": {"time": "1", "memory": null, "gpus": 0},
        "source": {"kind": "folder", "command": ["x"], "fetch": []}});
    let read: Wanted = serde_json::from_value(sent).unwrap();
    assert!(super::work::check_wanted(&read).is_ok());
    let case = json!({"target": "small", "name": "a", "resources": {}, "source": {"kind": "case", "path": "/c", "program": "p", "options": {"backend": "cpu", "processes": null}}});
    let read: Wanted = serde_json::from_value(case).unwrap();
    assert!(matches!(read.source, Source::Case { .. }));
}
