//! Capability-service (sidecar) lifecycle.
//!
//! Runs `<python> -m nw_capabilities serve --port 0` in the
//! workspace, requires a first stdout line `READY <port> <token>`, and sends the token as
//! `X-Auth-Token` on every request. The service binds 127.0.0.1 only.
//! stderr and post-READY stdout are drained on tasks so a full pipe never wedges.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::folders::Readable;
use crate::process::augment_path;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::timeout;

/// Wait for `READY`; the real server needs ~1.5 s (taichi import), more on a cold disk.
const SPAWN_TIMEOUT: Duration = Duration::from_secs(30);

/// Soft cap on the in-memory stdout ring buffer (~10 MB).
const LOG_CAP_BYTES: usize = 10 * 1024 * 1024;

/// Grace after SIGTERM before SIGKILL.
const TERM_GRACE: Duration = Duration::from_secs(5);

/// Protocol major/minor/patch the current shell was built against.
pub const REQUIRED_CAPABILITY_PROTOCOL: &str = "1.0.0";
const REQUIRED_CAPABILITY_PROTOCOL_MAJOR: u64 = 1;

const CAPABILITY_SERVICE_NAME: &str = "NumerixWeave capability service";
const CAPABILITY_MODULE_ARGS: &[&str] = &["-m", "nw_capabilities"];

/// Ties the service and its runs to our end of its stdin pipe. In return, a run survives the
/// loss of its event stream. Services before protocol 1.1 do not know the option.
const EXIT_WITH_CLIENT_ARG: &str = "--exit-on-stdin-eof";

/// Target-aware launch failures surfaced as distinct native-shell states.
#[derive(Debug)]
pub enum BackendLaunchError {
    Sidecar(SidecarError),
    ServiceNotInstalled,
    MissingServerDependencies(Vec<String>),
    IncompatibleProtocol { provided: String, required: String },
    NoProviders,
    BrokenProviders(Vec<String>),
    ProbeFailed(String),
}

impl BackendLaunchError {
    /// Stable event name used by the Tauri setup path.
    pub fn event_name(&self) -> &'static str {
        match self {
            Self::Sidecar(_) => "sidecar://unhealthy",
            Self::ServiceNotInstalled => "sidecar://service-not-installed",
            Self::MissingServerDependencies(_) => "sidecar://missing-server-dependencies",
            Self::IncompatibleProtocol { .. } => "sidecar://incompatible-protocol",
            Self::NoProviders => "sidecar://no-providers",
            Self::BrokenProviders(_) => "sidecar://broken-providers",
            Self::ProbeFailed(_) => "sidecar://probe-failed",
        }
    }
}

impl std::fmt::Display for BackendLaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sidecar(error) => error.fmt(f),
            Self::ServiceNotInstalled => write!(f, "nw-capabilities is not installed"),
            Self::MissingServerDependencies(names) => write!(
                f,
                "nw-capabilities server dependencies are missing: {}",
                names.join(", ")
            ),
            Self::IncompatibleProtocol { provided, required } => write!(
                f,
                "capability protocol {provided} is incompatible with required {required}"
            ),
            Self::NoProviders => write!(f, "no capability providers are installed"),
            Self::BrokenProviders(providers) => write!(
                f,
                "capability provider discovery is degraded: {}",
                providers.join(", ")
            ),
            Self::ProbeFailed(message) => write!(f, "capability preflight failed: {message}"),
        }
    }
}

impl std::error::Error for BackendLaunchError {}

impl From<SidecarError> for BackendLaunchError {
    fn from(value: SidecarError) -> Self {
        Self::Sidecar(value)
    }
}

#[derive(Debug, Deserialize)]
struct ProbeDocument {
    classification: String,
    protocol: ProbeProtocol,
    #[serde(default)]
    missing_server_dependencies: Vec<String>,
    #[serde(default)]
    providers: Vec<ProbeProvider>,
}

#[derive(Debug, Deserialize)]
struct ProbeProtocol {
    provided: ProtocolVersion,
    required: ProtocolVersion,
}

#[derive(Debug, Deserialize)]
struct ProbeProvider {
    app_id: String,
    classification: String,
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
struct ProtocolVersion {
    major: u64,
    minor: u64,
    patch: u64,
}

impl std::fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl ProtocolVersion {
    fn exits_with_client(&self) -> bool {
        self.major == REQUIRED_CAPABILITY_PROTOCOL_MAJOR && self.minor >= 1
    }

    /// Whether the service takes a list of folders that it may read.
    fn reads_folders(&self) -> bool {
        self.major == REQUIRED_CAPABILITY_PROTOCOL_MAJOR && self.minor >= 4
    }
}

/// What the preflight probe says about a usable environment.
struct Preflight {
    providers: Vec<String>,
    protocol: ProtocolVersion,
}

#[derive(Debug, Deserialize)]
struct CapabilityHealth {
    status: String,
    service: String,
    protocol_version: ProtocolVersion,
}

/// Errors while spawning the sidecar or parsing its handshake.
#[derive(Debug)]
pub enum SidecarError {
    /// The child process could not be spawned.
    Spawn(std::io::Error),
    /// The child exited or closed stdout before printing a `READY` line.
    NoReady,
    /// The first stdout line did not match `^READY (\d+) (\S+)$`.
    BadReady(String),
    /// No `READY` within [`SPAWN_TIMEOUT`].
    Timeout,
    Io(std::io::Error),
}

impl std::fmt::Display for SidecarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SidecarError::Spawn(e) => write!(f, "failed to spawn sidecar: {e}"),
            SidecarError::NoReady => {
                write!(f, "sidecar closed stdout before printing a READY line")
            }
            SidecarError::BadReady(line) => {
                write!(f, "first stdout line was not a valid READY line: {line:?}")
            }
            SidecarError::Timeout => write!(f, "timed out waiting for the sidecar READY line"),
            SidecarError::Io(e) => write!(f, "I/O error reading sidecar handshake: {e}"),
        }
    }
}

impl std::error::Error for SidecarError {}

/// Byte-capped ring of post-READY stdout lines; oldest lines are evicted first.
#[derive(Debug, Clone, Default)]
pub struct LogBuffer {
    inner: Arc<Mutex<LogInner>>,
}

#[derive(Debug, Default)]
struct LogInner {
    lines: std::collections::VecDeque<String>,
    bytes: usize,
}

impl LogBuffer {
    fn new() -> Self {
        Self::default()
    }

    fn push(&self, line: String) {
        let mut g = self.inner.lock().expect("log buffer mutex poisoned");
        g.bytes += line.len() + 1; // +1 for the implicit newline
        g.lines.push_back(line);
        while g.bytes > LOG_CAP_BYTES {
            match g.lines.pop_front() {
                Some(old) => g.bytes = g.bytes.saturating_sub(old.len() + 1),
                None => break,
            }
        }
    }

    /// Snapshot the buffered lines (newest last).
    pub fn snapshot(&self) -> Vec<String> {
        let g = self.inner.lock().expect("log buffer mutex poisoned");
        g.lines.iter().cloned().collect()
    }
}

/// What the webview needs to reach the sidecar; returned by `get_backend`.
#[derive(Debug, Clone, Serialize)]
pub struct BackendInfo {
    pub port: u16,
    pub token: String,
    pub providers: Vec<String>,
}

/// A running capability service and its handshake info.
///
/// A dropped `Sidecar` is SIGKILLed (`kill_on_drop`); prefer [`Sidecar::shutdown`]
/// so the server's atexit reaper runs.
#[derive(Debug)]
pub struct Sidecar {
    pub port: u16,
    pub token: String,
    providers: Vec<String>,
    child: Child,
    log: LogBuffer,
}

impl Sidecar {
    /// Spawn the capability service using the selected workspace Python.
    ///
    /// Results go to `run_root`; without it the service removes them when it stops. Cases and
    /// their files are read from the `readable` folders, when the service knows such a list, and
    /// from the folder where it starts.
    pub async fn spawn(
        python: &Path,
        workspace: &Path,
        run_root: Option<&Path>,
        readable: Option<&Readable>,
    ) -> Result<Self, BackendLaunchError> {
        Self::spawn_capability_with_command(
            python.as_os_str(),
            CAPABILITY_MODULE_ARGS,
            workspace,
            run_root,
            readable,
        )
        .await
    }

    /// Probe then launch `program base_args`; tests pass a stub script as `base_args`.
    pub async fn spawn_capability_with_command<S: AsRef<OsStr>>(
        program: S,
        base_args: &[&str],
        workspace: &Path,
        run_root: Option<&Path>,
        readable: Option<&Readable>,
    ) -> Result<Self, BackendLaunchError> {
        let preflight = capability_preflight(program.as_ref(), base_args, workspace).await?;
        let mut launch_args: Vec<&OsStr> = base_args.iter().map(OsStr::new).collect();
        launch_args.push(OsStr::new("serve"));
        if let Some(folder) = run_root {
            launch_args.push(OsStr::new("--run-root"));
            launch_args.push(folder.as_os_str());
        }
        let readable =
            readable.filter(|list| preflight.protocol.reads_folders() && !list.folders.is_empty());
        if let Some(list) = readable {
            for folder in &list.folders {
                launch_args.push(OsStr::new("--allowed-root"));
                launch_args.push(folder.as_os_str());
            }
        }
        if preflight.protocol.exits_with_client() {
            launch_args.push(OsStr::new(EXIT_WITH_CLIENT_ARG));
        }
        let start_in = readable.map_or(workspace, |list| &list.start_in);
        let mut sidecar = Self::spawn_with_command(program.as_ref(), &launch_args, start_in)
            .await
            .map_err(BackendLaunchError::from)?;
        sidecar.providers = preflight.providers;
        Ok(sidecar)
    }

    /// Spawn `program base_args --port 0` in `workspace` and
    /// complete the READY handshake.
    pub async fn spawn_with_command<S: AsRef<OsStr>, A: AsRef<OsStr>>(
        program: S,
        base_args: &[A],
        workspace: &Path,
    ) -> Result<Self, SidecarError> {
        let mut cmd = Command::new(program);
        cmd.args(base_args)
            .arg("--port")
            .arg("0")
            .current_dir(workspace)
            // Stays open in `child` for as long as the service may run, see EXIT_WITH_CLIENT_ARG.
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        // The taichi banner must not precede READY on stdout.
        cmd.env("ENABLE_TAICHI_HEADER_PRINT", "False");

        augment_path(&mut cmd);

        let mut child = cmd.spawn().map_err(SidecarError::Spawn)?;

        let stdout = child.stdout.take().expect("stdout was piped");
        let stderr = child.stderr.take().expect("stderr was piped");

        // Drain and discard stderr so a full pipe never blocks the server.
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr).lines();
            while let Ok(Some(_line)) = reader.next_line().await {}
        });

        let mut stdout_reader = BufReader::new(stdout).lines();
        let ready = match timeout(SPAWN_TIMEOUT, read_ready(&mut stdout_reader)).await {
            Ok(r) => r?,
            Err(_elapsed) => return Err(SidecarError::Timeout),
        };

        // The service makes the token. On its command line every program could read it.
        let (port, token) = ready;

        let log = LogBuffer::new();
        let log_for_task = log.clone();
        tokio::spawn(async move {
            while let Ok(Some(line)) = stdout_reader.next_line().await {
                log_for_task.push(line);
            }
        });

        Ok(Self {
            port,
            token,
            providers: Vec::new(),
            child,
            log,
        })
    }

    /// Backend descriptor for the webview.
    pub fn backend_info(&self) -> BackendInfo {
        BackendInfo {
            port: self.port,
            token: self.token.clone(),
            providers: self.providers.clone(),
        }
    }

    /// Handle to the buffered stdout log.
    pub fn log(&self) -> LogBuffer {
        self.log.clone()
    }

    /// `true` when `GET /api/healthz` returns 2xx.
    pub async fn healthcheck(&self) -> bool {
        healthcheck_at(self.port, &self.token).await
    }

    /// SIGTERM, wait up to [`TERM_GRACE`], then SIGKILL.
    ///
    /// Runs are owned by per-run POSIX owner pipes or Windows Job Objects, so
    /// killing this child also reaps every run tree without PID enumeration.
    pub async fn shutdown(self) {
        self.shutdown_with_grace(TERM_GRACE).await;
    }

    async fn shutdown_with_grace(mut self, grace: Duration) {
        // An exited child's PID may be recycled: never signal it.
        match self.child.try_wait() {
            Ok(Some(_)) => {
                return;
            }
            Ok(None) => {}
            Err(_) => {}
        }

        let Some(pid) = self.child.id() else {
            return;
        };

        send_sigterm(pid);

        match timeout(grace, self.child.wait()).await {
            Ok(_) => {}
            Err(_elapsed) => {
                let _ = self.child.start_kill();
                let _ = self.child.wait().await;
            }
        }
    }
}

async fn capability_preflight(
    program: &OsStr,
    base_args: &[&str],
    workspace: &Path,
) -> Result<Preflight, BackendLaunchError> {
    let mut command = Command::new(program);
    command
        .args(base_args)
        .args([
            "probe",
            "--json",
            "--required-protocol",
            REQUIRED_CAPABILITY_PROTOCOL,
        ])
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    augment_path(&mut command);

    let output = match timeout(SPAWN_TIMEOUT, command.output()).await {
        Ok(result) => {
            result.map_err(|error| BackendLaunchError::Sidecar(SidecarError::Spawn(error)))?
        }
        Err(_) => {
            return Err(BackendLaunchError::ProbeFailed(
                "timed out waiting for probe JSON".to_string(),
            ));
        }
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    if stdout.trim().is_empty() {
        if stderr.contains("No module named nw_capabilities")
            || stderr.contains("No module named 'nw_capabilities'")
        {
            return Err(BackendLaunchError::ServiceNotInstalled);
        }
        let detail = stderr.trim();
        return Err(BackendLaunchError::ProbeFailed(if detail.is_empty() {
            format!("probe exited with {} and emitted no JSON", output.status)
        } else {
            detail.to_string()
        }));
    }

    let probe: ProbeDocument = serde_json::from_str(stdout.trim()).map_err(|error| {
        BackendLaunchError::ProbeFailed(format!("invalid JSON document: {error}"))
    })?;
    match probe.classification.as_str() {
        "ready" if output.status.success() => {
            let mut providers = probe
                .providers
                .into_iter()
                .filter(|provider| provider.classification == "available")
                .map(|provider| provider.app_id)
                .collect::<Vec<_>>();
            providers.sort();
            providers.dedup();
            Ok(Preflight {
                providers,
                protocol: probe.protocol.provided,
            })
        }
        "ready" => Err(BackendLaunchError::ProbeFailed(format!(
            "ready probe exited with {}",
            output.status
        ))),
        "missing_server_dependency" => Err(BackendLaunchError::MissingServerDependencies(
            probe.missing_server_dependencies,
        )),
        "incompatible_protocol" => Err(BackendLaunchError::IncompatibleProtocol {
            provided: probe.protocol.provided.to_string(),
            required: probe.protocol.required.to_string(),
        }),
        "no_providers" => Err(BackendLaunchError::NoProviders),
        "broken_providers" => Err(BackendLaunchError::BrokenProviders(
            probe
                .providers
                .into_iter()
                .filter(|provider| provider.classification != "available")
                .map(|provider| format!("{} ({})", provider.app_id, provider.classification))
                .collect(),
        )),
        classification => Err(BackendLaunchError::ProbeFailed(format!(
            "unknown classification {classification:?}"
        ))),
    }
}

/// Read the READY line; blank lines before it are skipped, anything else is an error.
async fn read_ready<R>(reader: &mut tokio::io::Lines<R>) -> Result<(u16, String), SidecarError>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    loop {
        match reader.next_line().await {
            Ok(Some(line)) => {
                if let Some((port, token)) = parse_ready(&line) {
                    return Ok((port, token));
                }
                if !line.trim().is_empty() {
                    return Err(SidecarError::BadReady(line));
                }
            }
            Ok(None) => return Err(SidecarError::NoReady),
            Err(e) => return Err(SidecarError::Io(e)),
        }
    }
}

/// Parse `READY <port> <token>` → `(port, token)`. Returns `None` if no match.
fn parse_ready(line: &str) -> Option<(u16, String)> {
    let rest = line.strip_prefix("READY ")?;
    let mut parts = rest.split_whitespace();
    let port_str = parts.next()?;
    let token = parts.next()?;
    // Trailing fields are rejected, as in `^READY (\d+) (\S+)$`.
    if parts.next().is_some() {
        return None;
    }
    let port: u16 = port_str.parse().ok()?;
    Some((port, token.to_string()))
}

/// `true` when `GET /api/healthz` on `port` returns 2xx.
pub async fn healthcheck_at(port: u16, token: &str) -> bool {
    let url = format!("http://127.0.0.1:{port}/api/healthz");
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    match client.get(&url).header("X-Auth-Token", token).send().await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

/// Capability health probe that pins service identity and protocol major.
pub async fn capability_healthcheck_at(port: u16, token: &str) -> bool {
    let url = format!("http://127.0.0.1:{port}/api/healthz");
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
    {
        Ok(client) => client,
        Err(_) => return false,
    };
    let response = match client.get(&url).header("X-Auth-Token", token).send().await {
        Ok(response) if response.status().is_success() => response,
        _ => return false,
    };
    let body = match response.bytes().await {
        Ok(body) => body,
        Err(_) => return false,
    };
    let health: CapabilityHealth = match serde_json::from_slice(&body) {
        Ok(health) => health,
        Err(_) => return false,
    };
    health.status == "ok"
        && health.service == CAPABILITY_SERVICE_NAME
        && health.protocol_version.major == REQUIRED_CAPABILITY_PROTOCOL_MAJOR
}

/// SIGTERM on Unix; a no-op elsewhere, where the grace timeout escalates to SIGKILL.
#[cfg(unix)]
fn send_sigterm(pid: u32) {
    // SAFETY: kill() with SIGTERM is well-defined; ESRCH for a dead child is ignored.
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
}

#[cfg(not(unix))]
fn send_sigterm(_pid: u32) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn find_python() -> Option<String> {
        for name in ["python3", "python"] {
            let output = std::process::Command::new("which")
                .arg(name)
                .output()
                .ok()?;
            if output.status.success() {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path.is_empty() {
                    return Some(path);
                }
            }
        }
        None
    }

    #[cfg(unix)]
    fn pid_exists(pid: u32) -> bool {
        // SAFETY: signal 0 performs existence/permission validation only.
        let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
        result == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }

    #[cfg(unix)]
    async fn wait_for_pid_file(path: &Path) -> (u32, u32) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        loop {
            if let Ok(contents) = std::fs::read_to_string(path) {
                let mut fields = contents.split_whitespace();
                if let (Some(pid), Some(group)) = (fields.next(), fields.next()) {
                    return (
                        pid.parse().expect("owned process pid"),
                        group.parse().expect("owned process group"),
                    );
                }
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "owned process did not publish its PID"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[cfg(unix)]
    async fn wait_for_pid_exit(pid: u32) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while tokio::time::Instant::now() < deadline {
            if !pid_exists(pid) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("owned process {pid} survived sidecar escalation");
    }

    /// `shutdown()` on an exited child returns without waiting out [`TERM_GRACE`].
    #[tokio::test]
    async fn shutdown_on_already_exited_child_returns_immediately() {
        #[cfg(unix)]
        let (prog, args): (&str, &[&str]) = ("true", &[]);
        #[cfg(not(unix))]
        let (prog, args): (&str, &[&str]) = ("cmd", &["/c", "exit", "0"]);

        let mut child = Command::new(prog)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .expect("spawn trivial child");

        child.wait().await.expect("wait for trivial child");

        let sidecar = Sidecar {
            port: 0,
            token: "test".to_string(),
            providers: Vec::new(),
            child,
            log: LogBuffer::new(),
        };

        tokio::time::timeout(std::time::Duration::from_secs(2), sidecar.shutdown())
            .await
            .expect("shutdown on an already-exited child must not block");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn forced_shutdown_reaps_separately_grouped_owned_run() {
        let Some(python) = find_python() else {
            eprintln!("skipping hostile shutdown test: no python on PATH");
            return;
        };
        let workspace = tempfile::TempDir::new().expect("temporary workspace");
        let owned_pid_path = workspace.path().join("owned-run.pid");
        let stub = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("stub_hostile_owned_sidecar.py");
        let stub = stub.to_str().expect("UTF-8 stub path");
        let owned_pid_path_text = owned_pid_path.to_str().expect("UTF-8 pid path");
        let sidecar = Sidecar::spawn_with_command(
            &python,
            &[stub, "--owned-pid-file", owned_pid_path_text],
            workspace.path(),
        )
        .await
        .expect("hostile sidecar launch");
        let parent_pid = sidecar.child.id().expect("running sidecar PID");
        let (owned_pid, owned_group) = wait_for_pid_file(&owned_pid_path).await;

        // The run sits in its own process group, as in production supervision.
        // SAFETY: getpgid only queries the still-live child handle.
        let parent_group = unsafe { libc::getpgid(parent_pid as libc::pid_t) };
        assert!(parent_group > 1);
        assert_eq!(owned_group, unsafe {
            libc::getpgid(owned_pid as libc::pid_t) as u32
        });
        assert_ne!(owned_group, parent_group as u32);

        // Freeze the parent so only the SIGKILL path can reap the run.
        // SAFETY: the PID belongs to the live child held by Sidecar.
        unsafe {
            libc::kill(parent_pid as libc::pid_t, libc::SIGSTOP);
        }
        tokio::time::timeout(
            Duration::from_secs(3),
            sidecar.shutdown_with_grace(Duration::from_millis(100)),
        )
        .await
        .expect("forced sidecar shutdown completed");
        wait_for_pid_exit(owned_pid).await;
    }

    #[test]
    fn parse_ready_happy_path() {
        assert_eq!(
            parse_ready("READY 51734 a1b2c3"),
            Some((51734, "a1b2c3".to_string()))
        );
    }

    #[test]
    fn parse_ready_rejects_non_ready() {
        assert_eq!(parse_ready("hello world"), None);
        assert_eq!(parse_ready("READY notaport tok"), None);
        assert_eq!(parse_ready("READY 123"), None);
        assert_eq!(parse_ready("READY 123 tok extra"), None);
    }

    #[test]
    fn log_buffer_evicts_over_cap() {
        let buf = LogBuffer::new();
        let line = "x".repeat(1024);
        for _ in 0..(LOG_CAP_BYTES / 1025 + 100) {
            buf.push(line.clone());
        }
        let total: usize = buf.snapshot().iter().map(|l| l.len() + 1).sum();
        assert!(total <= LOG_CAP_BYTES, "ring buffer exceeded cap: {total}");
    }
}
