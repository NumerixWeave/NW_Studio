//! Programs that Studio starts, together with whatever they start themselves.

use std::path::Path;
use std::time::Duration;
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout, Instant};

/// How long a killed group may take to disappear.
const GONE: Duration = Duration::from_secs(2);

/// Prepend Homebrew and `~/.local/bin` to PATH: a Finder-launched app lacks the shell PATH.
pub(crate) fn augment_path(cmd: &mut Command) {
    let extra = ["/opt/homebrew/bin", "/usr/local/bin"];
    let mut parts: Vec<String> = extra.iter().map(|s| s.to_string()).collect();
    if let Some(home) = std::env::var_os("HOME") {
        parts.push(
            Path::new(&home)
                .join(".local")
                .join("bin")
                .to_string_lossy()
                .into_owned(),
        );
    }
    if let Some(existing) = std::env::var_os("PATH") {
        parts.push(existing.to_string_lossy().into_owned());
    }
    cmd.env("PATH", parts.join(":"));
}

/// What a program takes over from Studio. Keys, tokens and addresses in the environment of Studio are
/// left out on purpose.
const KEPT: [&str; 6] = ["HOME", "USER", "LOGNAME", "LANG", "TMPDIR", "SHELL"];

/// Start the program with a small environment: [`KEPT`], a path, and the variables in `also`.
pub(crate) fn clean_environment(cmd: &mut Command, also: &[&str]) {
    cmd.env_clear();
    for name in KEPT.iter().chain(also) {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    augment_path(cmd);
}

/// Give the program a process group of its own, which [`stop_all`] can end as a whole.
pub(crate) fn own_group(cmd: &mut Command) {
    #[cfg(unix)]
    cmd.process_group(0);
    cmd.kill_on_drop(true);
}

/// End the child and everything below it: ask, wait up to `grace`, then kill. True when nothing
/// is left.
///
/// A program can start others in groups of their own, so the group of the child is not enough.
/// Those are found by their parent, and only while that parent lives: collect before ending.
pub(crate) async fn stop_all(child: &mut Child, grace: Duration) -> bool {
    #[cfg(unix)]
    let left = {
        // 0 and 1 would address Studio's own group and every process of the user.
        let id = child.id().filter(|id| *id > 1).map(|id| id as libc::pid_t);
        let mut below = below(id).await;
        signal(id, &below, libc::SIGTERM);
        let end = Instant::now() + grace;
        while Instant::now() < end {
            // An unreaped child would count as alive.
            let _ = child.try_wait();
            if !any_alive(id, &below) {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
        if any_alive(id, &below) {
            // What was started since the first look.
            for new in self::below(id).await {
                if !below.contains(&new) {
                    below.push(new);
                }
            }
            signal(id, &below, libc::SIGKILL);
        }
        (id, below)
    };
    #[cfg(not(unix))]
    let _ = timeout(grace, child.wait()).await;
    let _ = child.start_kill();
    let _ = timeout(GONE, child.wait()).await;
    #[cfg(unix)]
    {
        let end = Instant::now() + GONE;
        while any_alive(left.0, &left.1) && Instant::now() < end {
            sleep(Duration::from_millis(20)).await;
        }
        !any_alive(left.0, &left.1)
    }
    #[cfg(not(unix))]
    true
}

/// The processes that descend from `root`, without itself.
#[cfg(unix)]
async fn below(root: Option<libc::pid_t>) -> Vec<libc::pid_t> {
    let Some(root) = root else {
        return Vec::new();
    };
    let mut look = Command::new("/bin/ps");
    look.args(["-axo", "pid=,ppid="]).kill_on_drop(true);
    let Ok(Ok(seen)) = timeout(GONE, look.output()).await else {
        return Vec::new();
    };
    let pairs: Vec<(libc::pid_t, libc::pid_t)> = String::from_utf8_lossy(&seen.stdout)
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(str::parse);
            Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
        })
        .collect();
    let mut found = vec![root];
    let mut at = 0;
    while at < found.len() {
        let parent = found[at];
        for (id, of) in &pairs {
            if *of == parent && !found.contains(id) {
                found.push(*id);
            }
        }
        at += 1;
    }
    found.split_off(1)
}

/// Address the group of the child, and each process below it alone.
#[cfg(unix)]
fn signal(group: Option<libc::pid_t>, below: &[libc::pid_t], signal: libc::c_int) {
    let targets = group.map(|id| -id).into_iter().chain(below.iter().copied());
    for target in targets {
        // SAFETY: a process or a group that has gone gives ESRCH, which is ignored.
        unsafe { libc::kill(target, signal) };
    }
}

#[cfg(unix)]
fn any_alive(group: Option<libc::pid_t>, below: &[libc::pid_t]) -> bool {
    group
        .map(|id| -id)
        .into_iter()
        .chain(below.iter().copied())
        // SAFETY: signal 0 only asks whether the target exists.
        .any(|target| unsafe { libc::kill(target, 0) } == 0)
}

/// Programs that a test writes and then starts.
#[cfg(all(test, unix))]
pub(crate) mod written {
    use std::io::Write;
    use std::path::Path;
    use std::process::{Command, Stdio};

    /// Writes a program that may be started at once, in place of an earlier one too.
    ///
    /// Linux starts no program that some process holds open for writing ("Text file busy"). A file that this process
    /// opens is also open in each child that another test forks at that moment, until that child starts its own program.
    /// So a shell opens it here. This process never has it, no child can take it over, and it is closed when the
    /// shell has ended.
    pub(crate) fn program(place: &Path, text: impl AsRef<[u8]>) {
        let mut shell = Command::new("/bin/sh")
            .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(place)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        // The end of the pipe is closed at the end of this line, and `cat` ends then.
        shell
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_ref())
            .unwrap();
        assert!(shell.wait().unwrap().success(), "{}", place.display());
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, BufReader};

    async fn stop(program: &str, script: &str) -> bool {
        let mut cmd = Command::new(program);
        cmd.args(["-c", script]).stdout(Stdio::piped());
        own_group(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let id: libc::pid_t = lines.next_line().await.unwrap().unwrap().parse().unwrap();
        // SAFETY: as above.
        let is_alive = || unsafe { libc::kill(id, 0) } == 0;
        assert!(is_alive());
        stop_all(&mut child, Duration::from_millis(300)).await && !is_alive()
    }

    /// Linux alone refuses a program that is open for writing. Elsewhere this shows only that the programs work.
    #[test]
    fn a_program_that_was_just_written_starts_while_others_fork() {
        use std::process::Command;
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("a program");
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..200 {
                        assert!(Command::new("true").status().unwrap().success());
                    }
                });
            }
            for n in 0..100 {
                written::program(&place, format!("#!/bin/sh\necho {n}\n"));
                let said = Command::new(&place).output().unwrap().stdout;
                assert_eq!(String::from_utf8_lossy(&said).trim(), n.to_string());
            }
        });
    }

    #[tokio::test]
    async fn a_program_that_ignores_the_request_is_ended_with_its_children() {
        assert!(stop("sh", "trap '' TERM; sleep 60 & echo $!; wait; sleep 60").await);
    }

    #[tokio::test]
    async fn a_child_in_a_session_of_its_own_is_ended_too() {
        let script = "import subprocess, time\n\
            child = subprocess.Popen(['sleep', '60'], start_new_session=True)\n\
            print(child.pid, flush=True)\n\
            time.sleep(60)";
        assert!(stop("python3", script).await);
    }
}
