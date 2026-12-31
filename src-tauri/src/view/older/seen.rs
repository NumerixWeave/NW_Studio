//! What the files of a run looked like when Studio made its index.
//!
//! An index that Studio keeps apart is found by the path of its run. Another run can lie there later,
//! and its stresses would get the names of the first. So such an index has the lengths and times of
//! files that a run writes once. A second note, of what changes when a run goes on, saves a look at
//! every field each time a run is selected.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::*;

/// The length and the time of files, by their names in the run; `None` for one that is not there.
pub type Prints = BTreeMap<String, Option<String>>;

/// While this is the same, a new index would say the same.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// Another version of Studio may write something else.
    studio: String,
    /// The sum of the names in the folders of the output and of its steps.
    names: String,
    files: Prints,
}

fn print(run: &Path, name: &str) -> Option<String> {
    let found = open_inside(run, name)?.metadata().ok()?;
    let since = found.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{}-{}", found.len(), since.as_nanos()))
}

fn prints(run: &Path, names: impl IntoIterator<Item = String>) -> Prints {
    let with_print = |name: String| (name.clone(), print(run, &name));
    names.into_iter().map(with_print).collect()
}

/// These files are as they were.
pub fn is_same(run: &Path, known: &Prints) -> bool {
    known.is_empty()
        || run
            .canonicalize()
            .is_ok_and(|run| known.iter().all(|(name, was)| print(&run, name) == *was))
}

fn names_in(run: &Path, folder: &str) -> Vec<String> {
    let entries = std::fs::read_dir(run.join(folder)).into_iter().flatten();
    let names = entries.flatten().take(MOST_STEPS);
    let mut names: Vec<String> = names
        .filter_map(|entry| entry.file_name().into_string().ok())
        // The index itself and its drafts.
        .filter(|name| name != INDEX && !name.starts_with('.'))
        .collect();
    names.sort_unstable();
    names
}

/// The files of a run that it writes once.
pub(super) fn of_run(run: &Path, output: &Output) -> Prints {
    let mut names = configs(&output.path);
    match output.kind {
        Kind::Mesh => {
            names.extend(["X0.bin", "conn.bin", "types.bin"].map(|name| joined(&output.path, name)))
        }
        kind => names.extend(first_and_last(run, output, kind).into_iter().take(1)),
    }
    prints(run, names)
}

/// The heads of the first and the last step of a grid.
fn first_and_last(run: &Path, output: &Output, kind: Kind) -> Vec<String> {
    let (folder, start) = kind.steps();
    let folder = joined(&output.path, folder);
    let folder = folder.trim_end_matches('/');
    let mut names = names_in(run, folder);
    names.retain(|name| has_number(name, start));
    let ends = [names.first(), names.last()].into_iter().flatten();
    ends.map(|name| joined(folder, &format!("{name}/meta.json")))
        .collect()
}

impl Seen {
    pub(super) fn of(run: &Path, output: &Output) -> Self {
        let mut names = names_in(run, &output.path);
        let config = config_of(run, &output.path);
        let mut files = configs(&output.path);
        files.extend(mesh_places(&config));
        files.extend([MANIFEST, DUMPS].map(|name| joined(&output.path, name)));
        let lists = names.iter().filter(|name| name.ends_with(".pvd"));
        files.extend(lists.take(10).map(|name| joined(&output.path, name)));
        if output.kind != Kind::Mesh {
            files.extend(first_and_last(run, output, output.kind));
            names.push(String::new());
            names.extend(names_in(run, &joined(&output.path, CHUNKS)));
        }
        Self {
            studio: env!("CARGO_PKG_VERSION").into(),
            names: sum_of(&names.join("/")),
            files: prints(run, files),
        }
    }
}
