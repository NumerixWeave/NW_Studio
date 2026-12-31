//! Jobs on the clusters of the user.
//!
//! Studio knows no scheduler and no cluster. It starts a program that the user has chosen in the
//! settings, and reads its answers. `docs/cluster-runner.md` describes the commands of such a program.
//! Its answers are not trusted: they are checked against what was asked, and no path in them is used.
//!
//! - `program.rs` starts the program for one command, with limits, and reads the JSON answer.
//! - `answers.rs` has the types of the answers and their checks.
//! - `store.rs` keeps the notes on submissions, and the last known state of each job.
//! - `bundle.rs` packs a case of NumerixWeave so that it can be sent, and writes the approval of its run.
//! - `folder.rs` looks at a folder before it is sent and after it was fetched.
//! - `work.rs` plans, submits, looks and fetches. `commands.rs` has the commands of the window.
//!
//! A job is submitted only after a click in the window on the plan that is shown. An agent has no way
//! to these commands: what it can ask for is the closed table in `agent/table.rs`.

mod answers;
mod bundle;
pub mod commands;
mod folder;
mod program;
mod store;
pub mod work;

pub use bundle::Tools;

#[cfg(all(test, unix))]
mod tests;
