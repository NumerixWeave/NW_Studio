//! Work that goes through the steps of a run in the background, one at a time.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::{Mutex, MutexGuard};

use super::series::{Column, Row, Series};
use crate::view::index::{Results, Step};
use crate::view::open::Views;

/// What the window hears while the work goes on.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Progress {
    Start { columns: Vec<Column>, steps: usize },
    Row { row: Row },
}

#[derive(Default)]
pub struct Jobs {
    working: Mutex<()>,
    /// The number of the last work, also of one that still waits for its turn.
    last: AtomicU64,
    /// All work up to this number has to end.
    stopped: AtomicU64,
    /// The run that is read for the work. The window has its own, so that a stop can end the reading
    /// here and leave the picture alone.
    pub(super) views: Views,
    /// How often the searches in single steps were ended. They read the run of the window.
    ended: AtomicU64,
}

/// The turn of a work, until it is dropped.
pub(super) struct Turn<'a> {
    pub(super) number: u64,
    _working: MutexGuard<'a, ()>,
}

impl Jobs {
    /// End the work, also what waits for its turn, and return when it is over.
    pub async fn stop(&self) {
        drop(self.halt(self.last.load(Ordering::SeqCst)).await);
    }

    async fn halt(&self, up_to: u64) -> MutexGuard<'_, ()> {
        // In this order: a run that is opened after the closing is ended by the first look at the mark.
        self.stopped.fetch_max(up_to, Ordering::SeqCst);
        self.views.close();
        self.working.lock().await
    }

    /// The turn of a new work, after the end of those before.
    pub(super) async fn begin(&self) -> Turn<'_> {
        let before = self.last.fetch_add(1, Ordering::SeqCst);
        Turn {
            number: before + 1,
            _working: self.halt(before).await,
        }
    }

    pub(super) fn end_searches(&self) {
        self.ended.fetch_add(1, Ordering::SeqCst);
    }

    /// A search has to end when this number is no longer what it was at its start.
    pub(super) fn searches_ended(&self) -> u64 {
        self.ended.load(Ordering::SeqCst)
    }

    pub(super) fn is_stopped(&self, number: u64) -> bool {
        self.stopped.load(Ordering::SeqCst) >= number
    }
}

/// True when nobody wants the answer any more. Several processors ask it.
pub type Stop<'a> = &'a (dyn Fn() -> bool + Sync);

/// How a computation is told to end, and tells how far it is.
#[derive(Clone, Copy)]
pub struct Job<'a> {
    pub is_stopped: Stop<'a>,
    pub tell: &'a dyn Fn(Progress),
}

/// Why a step has no numbers.
pub enum Problem {
    /// The others can have some all the same.
    Step(String),
    /// Those of the others could not be trusted either, so the work ends without an answer.
    All(String),
}

/// Fills a table step by step. `values` gives a number for each column, or `None` for a step without
/// what it needs. A step that cannot be read stays empty, and a note says so. After a stop the table
/// has the steps that were finished.
pub fn over_steps(
    results: &Results,
    series: Series,
    is_stopped: impl Fn() -> bool,
    tell: impl Fn(Progress),
    mut values: impl FnMut(&Step) -> Result<Option<Vec<f64>>, String>,
) -> Result<Series, String> {
    let steps: Vec<&Step> = results.steps.iter().collect();
    let values = |step: &Step| values(step).map_err(Problem::Step);
    over_some(results, &steps, series, is_stopped, tell, values)
}

/// The same for some of the steps.
pub fn over_some(
    results: &Results,
    steps: &[&Step],
    mut series: Series,
    is_stopped: impl Fn() -> bool,
    tell: impl Fn(Progress),
    mut values: impl FnMut(&Step) -> Result<Option<Vec<f64>>, Problem>,
) -> Result<Series, String> {
    tell(Progress::Start {
        columns: series.columns.clone(),
        steps: steps.len(),
    });
    let (mut without, mut unread) = (0, Vec::new());
    for step in steps.iter().copied() {
        if is_stopped() {
            break;
        }
        let found = match values(step) {
            Ok(found) => found,
            Err(_) if is_stopped() => break,
            Err(Problem::All(problem)) => return Err(problem),
            Err(Problem::Step(problem)) => {
                results.go_on()?;
                unread.push((step.step, problem));
                Some(Vec::new())
            }
        };
        without += usize::from(found.is_none());
        let row = series.row(step.step, step.time, &found.unwrap_or_default());
        tell(Progress::Row { row: row.clone() });
        series.rows.push(row);
    }
    let done = series.rows.len();
    if done < steps.len() {
        if done == 0 {
            return Err("Stopped.".into());
        }
        series.doubt(format!("Stopped after {done} of {} steps.", steps.len()));
    }
    if done > 0 && without + unread.len() == done {
        return Err(match unread.into_iter().next() {
            Some((step, problem)) => format!("No step could be read. Step {step}: {problem}"),
            None => "No step of this run has what this needs.".into(),
        });
    }
    if without > 0 {
        series.doubt(format!(
            "{without} of {done} steps do not have this field and are left out."
        ));
    }
    if let Some((step, problem)) = unread.first() {
        let count = unread.len();
        series.doubt(format!(
            "{count} of {done} steps could not be read and are left out. Step {step}: {problem}"
        ));
    }
    let which = match steps.len() == results.steps.len() {
        true => "saved",
        false => "chosen",
    };
    if let Some(note) = interval(&series.rows, which) {
        series.note(note);
    }
    Ok(series.finish())
}

/// The steps with these numbers in the order of the run, or all.
pub fn chosen<'a>(results: &'a Results, numbers: Option<&[u64]>) -> Result<Vec<&'a Step>, String> {
    let Some(numbers) = numbers else {
        return Ok(results.steps.iter().collect());
    };
    if numbers.is_empty() {
        return Err("No step is chosen.".into());
    }
    let is_unknown = |number: &&u64| !results.steps.iter().any(|step| step.step == **number);
    if let Some(number) = numbers.iter().find(is_unknown) {
        return Err(format!("This run has no step {number}."));
    }
    let is_chosen = |step: &&Step| numbers.contains(&step.step);
    Ok(results.steps.iter().filter(is_chosen).collect())
}

/// Steps by name; of many only the first.
pub fn listed(steps: &[u64]) -> String {
    const MOST: usize = 10;
    let names: Vec<_> = steps.iter().take(MOST).map(u64::to_string).collect();
    let word = if steps.len() == 1 { "step" } else { "steps" };
    let more = match steps.len().saturating_sub(MOST) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!("{word} {}{more}", names.join(", "))
}

/// The steps that have all of some fields, in files that are complete; the others are named in the
/// table. For work that needs its neighbour steps too, or fields with names that one has to hear.
pub fn complete(
    results: &Results,
    steps: &[&Step],
    fields: &[&str],
    series: &mut Series,
) -> Result<Vec<u64>, String> {
    let mut lacking: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    let (mut complete, mut unread) = (Vec::new(), Vec::new());
    for step in steps {
        let mut found = Vec::new();
        for name in fields {
            match step.fields.get(*name) {
                Some(field) => found.push(&field.values),
                None => lacking.entry(name).or_default().push(step.step),
            }
        }
        if found.len() < fields.len() {
            continue;
        }
        let eroded = results.erosion(step.step)?.map(|(field, _)| &field.values);
        match (found.into_iter().chain(eroded)).try_for_each(|array| results.check(array)) {
            Ok(()) => complete.push(step.step),
            Err(problem) => unread.push((step.step, problem)),
        }
    }
    let mut problems: Vec<String> = Vec::new();
    for (name, steps) in &lacking {
        problems.push(format!(
            "There are no numbers for the steps without the field {name:?}: {}.",
            listed(steps)
        ));
    }
    if let Some((step, problem)) = unread.first() {
        let all: Vec<u64> = unread.iter().map(|(step, _)| *step).collect();
        problems.push(format!(
            "There are no numbers for {}, which cannot be read. Step {step}: {problem}",
            listed(&all)
        ));
    }
    if complete.is_empty() {
        return Err(format!(
            "None of the chosen steps has all that is needed. {}",
            problems.join(" ")
        ));
    }
    problems.into_iter().for_each(|text| series.doubt(text));
    Ok(complete)
}

/// Only these steps are seen, which a smooth curve would hide.
fn interval(rows: &[Row], which: &str) -> Option<String> {
    let times: Vec<f64> = rows.iter().filter_map(|row| row.time).collect();
    let ways = times.windows(2).map(|two| two[1] - two[0]);
    let (least, most) = ways.fold((f64::MAX, 0.0_f64), |(least, most), way| {
        (least.min(way), most.max(way))
    });
    let short = |x: f64| {
        let text = format!("{x:.3e}").parse::<f64>().unwrap_or(x);
        format!("{text:?}")
    };
    let apart = match times.len() {
        0 | 1 => return None,
        _ if most - least <= 1e-3 * most => format!("{} apart in time", short(most)),
        _ => format!("{} to {} apart in time", short(least), short(most)),
    };
    Some(format!(
        "Only the {} {which} steps are seen, {apart}. A shorter peak is missed.",
        rows.len()
    ))
}
