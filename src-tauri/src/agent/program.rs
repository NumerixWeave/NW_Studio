//! What the installed agent programs have in common: finding them, starting them, and passing on
//! what they say.

use serde_json::Value;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Output, Stdio};
use std::time::Duration;
use tokio::io::{BufReader, Lines};
use tokio::process::{ChildStdout, Command};
use tokio::time::{timeout, Instant};

use super::conversation::{Said, Turn};
use crate::process::clean_environment;

/// How long a program may take to end a stopped answer.
pub(super) const STOP_LIMIT: Duration = Duration::from_secs(5);
pub(super) const STOP_GRACE: Duration = Duration::from_secs(3);
/// Also the time that the list of agents can wait for an answer.
const LOOK_LIMIT: Duration = Duration::from_secs(8);
/// The window hears at this pace that a program is thinking.
const SIGN: Duration = Duration::from_secs(5);

/// How to start a program.
#[derive(Debug, Clone)]
pub struct Program {
    pub path: PathBuf,
    /// The arguments before those of Studio.
    pub arguments: Vec<OsString>,
}

impl Program {
    /// The program with this name, where installers put it or on the path.
    pub(super) fn installed(name: &str) -> Option<Self> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let own = home.map(|home| home.join(".local/bin"));
        let usual = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
        let path = std::env::var_os("PATH").unwrap_or_default();
        own.into_iter()
            .chain(usual)
            .chain(std::env::split_paths(&path))
            .map(|folder| folder.join(name))
            .find(|file| file.is_absolute() && file.is_file())
            .map(|path| Self {
                path,
                arguments: vec![],
            })
    }

    /// `settings` names the variable with the folder of the program's own settings and sign-in. With
    /// a key or an address from the environment it would use another account than that one.
    pub(super) fn command(&self, settings: &str) -> Command {
        let mut command = Command::new(&self.path);
        command.args(&self.arguments);
        clean_environment(&mut command, &[settings]);
        command
    }
}

/// The output of a program that answers one question; none when it did not run or took too long.
pub(super) async fn ask(mut command: Command, arguments: &[&str]) -> Option<Output> {
    command
        .args(arguments)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    timeout(LOOK_LIMIT, command.output()).await.ok()?.ok()
}

pub(super) fn is_new_enough(version: &str, oldest: [u64; 3]) -> bool {
    let parts = version.trim().split('.');
    let numbers: Vec<u64> = parts.map_while(|part| part.parse().ok()).collect();
    numbers.len() == oldest.len() && numbers.as_slice() >= oldest.as_slice()
}

/// The next line that is JSON; none when the program has ended.
pub(super) async fn next(output: &mut Lines<BufReader<ChildStdout>>) -> Option<Value> {
    loop {
        let line = output.next_line().await.ok()??;
        if let Ok(event) = serde_json::from_str(&line) {
            return Some(event);
        }
    }
}

/// Passes on what an agent says in one turn.
#[derive(Default)]
pub(super) struct Voice {
    pub spoke: bool,
    is_new: bool,
    sign: Option<Instant>,
}

impl Voice {
    /// The next text begins a new paragraph.
    pub fn begin_part(&mut self) {
        self.is_new = true;
    }

    pub fn say(&mut self, turn: &Turn<'_>, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.is_new && self.spoke {
            (turn.say)(Said::Text("\n\n".into()));
        }
        self.is_new = false;
        self.spoke = true;
        (turn.say)(Said::Text(text.into()));
    }

    /// A sign of life without words. Thoughts are not shown or kept.
    pub fn think(&mut self, turn: &Turn<'_>) {
        if self.sign.is_none_or(|last| last.elapsed() >= SIGN) {
            self.sign = Some(Instant::now());
            (turn.say)(Said::Thinking);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_versions_from_the_oldest_tried_one_on_are_used() {
        let is_good = |version| is_new_enough(version, [2, 1, 358]);
        for good in ["2.1.358", "2.1.400", "2.2.0", "3.0.0"] {
            assert!(is_good(good), "{good}");
        }
        for bad in ["2.1.357", "2.0.999", "1.9.900", "", "2.1", "new"] {
            assert!(!is_good(bad), "{bad}");
        }
    }
}
