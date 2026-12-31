//! Capability-service preflight classification, launch, health and restart,
//! against `tests/stub_capability_service.py`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use numerixweave_studio_lib::folders::Readable;
use numerixweave_studio_lib::sidecar::{capability_healthcheck_at, BackendLaunchError, Sidecar};
use tempfile::TempDir;

fn stub_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("stub_capability_service.py")
}

fn find_python() -> Option<String> {
    for name in ["python3", "python"] {
        if let Ok(output) = std::process::Command::new("which").arg(name).output() {
            if output.status.success() {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path.is_empty() {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
}

fn wait_for_port_to_close(port: u16) {
    let address = format!("127.0.0.1:{port}").parse().expect("socket address");
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if std::net::TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("sidecar port {port} remained open after shutdown");
}

async fn preflight_error(
    python: &str,
    workspace: &Path,
    extra_args: &[&str],
) -> BackendLaunchError {
    let stub = stub_path();
    let stub_text = stub.to_str().expect("UTF-8 stub path");
    let mut args = vec![stub_text];
    args.extend_from_slice(extra_args);
    Sidecar::spawn_capability_with_command(python, &args, workspace, None, None)
        .await
        .expect_err("non-ready preflight must reject launch")
}

#[test]
fn capability_preflight_classifies_native_failure_states() {
    let Some(python) = find_python() else {
        eprintln!("skipping capability preflight test: no python on PATH");
        return;
    };
    let workspace = TempDir::new().expect("temporary workspace");

    runtime().block_on(async {
        assert!(matches!(
            preflight_error(&python, workspace.path(), &["--simulate-missing-service"]).await,
            BackendLaunchError::ServiceNotInstalled
        ));

        match preflight_error(
            &python,
            workspace.path(),
            &["--classification", "missing_server_dependency"],
        )
        .await
        {
            BackendLaunchError::MissingServerDependencies(names) => {
                assert_eq!(names, ["fastapi", "uvicorn"]);
            }
            other => panic!("expected missing server dependencies, got {other:?}"),
        }

        match preflight_error(
            &python,
            workspace.path(),
            &["--classification", "incompatible_protocol"],
        )
        .await
        {
            BackendLaunchError::IncompatibleProtocol { provided, required } => {
                assert_eq!(provided, "2.0.0");
                assert_eq!(required, "1.0.0");
            }
            other => panic!("expected incompatible protocol, got {other:?}"),
        }

        assert!(matches!(
            preflight_error(
                &python,
                workspace.path(),
                &["--classification", "no_providers"]
            )
            .await,
            BackendLaunchError::NoProviders
        ));

        match preflight_error(
            &python,
            workspace.path(),
            &["--classification", "broken_providers"],
        )
        .await
        {
            BackendLaunchError::BrokenProviders(providers) => {
                assert_eq!(providers, ["mockapp (broken)"]);
            }
            other => panic!("expected broken providers, got {other:?}"),
        }
    });
}

#[test]
fn capability_spawn_preserves_ready_token_auth_health_and_shutdown() {
    let Some(python) = find_python() else {
        eprintln!("skipping capability spawn test: no python on PATH");
        return;
    };
    let workspace = TempDir::new().expect("temporary workspace");
    let stub = stub_path();
    let stub_text = stub.to_str().expect("UTF-8 stub path");

    let port = runtime().block_on(async {
        let sidecar = Sidecar::spawn_capability_with_command(
            &python,
            &[stub_text],
            workspace.path(),
            None,
            None,
        )
        .await
        .expect("capability launch");
        assert!(sidecar.port > 0);
        assert_eq!(sidecar.token.len(), 32);
        assert_eq!(sidecar.backend_info().providers, ["mockapp"]);
        assert!(capability_healthcheck_at(sidecar.port, &sidecar.token).await);

        let client = reqwest::Client::new();
        let system_url = format!("http://127.0.0.1:{}/api/system", sidecar.port);
        assert_eq!(
            client.get(&system_url).send().await.unwrap().status(),
            reqwest::StatusCode::UNAUTHORIZED
        );
        assert!(client
            .get(&system_url)
            .header("X-Auth-Token", &sidecar.token)
            .send()
            .await
            .unwrap()
            .status()
            .is_success());

        let port = sidecar.port;
        sidecar.shutdown().await;
        port
    });
    wait_for_port_to_close(port);
}

#[test]
fn real_packaged_probe_reports_three_providers_and_idle_restart_is_clean() {
    let Ok(workspace_text) = std::env::var("NUMERIXWEAVE_PACKAGED_WORKSPACE") else {
        eprintln!("skipping real packaged probe: NUMERIXWEAVE_PACKAGED_WORKSPACE is unset");
        return;
    };
    let workspace = PathBuf::from(workspace_text);
    let python = workspace.join(".venv").join("bin").join("python");
    assert!(
        python.is_file(),
        "packaged workspace has no synchronized .venv Python"
    );

    let first_port = runtime().block_on(async {
        let sidecar = Sidecar::spawn(&python, &workspace, None, None)
            .await
            .expect("real capability launch");
        let info = sidecar.backend_info();
        assert_eq!(info.providers, ["tifem", "tifft", "tipf"]);
        assert!(capability_healthcheck_at(info.port, &info.token).await);
        let port = info.port;
        sidecar.shutdown().await;
        port
    });
    wait_for_port_to_close(first_port);

    let second_port = runtime().block_on(async {
        let sidecar = Sidecar::spawn(&python, &workspace, None, None)
            .await
            .expect("real capability restart");
        let info = sidecar.backend_info();
        assert_eq!(info.providers, ["tifem", "tifft", "tipf"]);
        assert!(capability_healthcheck_at(info.port, &info.token).await);
        let port = info.port;
        sidecar.shutdown().await;
        port
    });
    wait_for_port_to_close(second_port);
}

#[test]
fn capability_health_rejects_wrong_protocol_version() {
    let Some(python) = find_python() else {
        eprintln!("skipping capability version test: no python on PATH");
        return;
    };
    let workspace = TempDir::new().expect("temporary workspace");
    let stub = stub_path();
    let stub_text = stub.to_str().expect("UTF-8 stub path");

    runtime().block_on(async {
        let sidecar = Sidecar::spawn_capability_with_command(
            &python,
            &[stub_text, "--health-major", "2"],
            workspace.path(),
            None,
            None,
        )
        .await
        .expect("capability launch");
        assert!(
            !capability_healthcheck_at(sidecar.port, &sidecar.token).await,
            "protocol-incompatible health payload must not be accepted"
        );
        sidecar.shutdown().await;
    });
}

#[test]
fn capability_health_accepts_compatible_minor_version() {
    let Some(python) = find_python() else {
        eprintln!("skipping capability compatible-minor test: no python on PATH");
        return;
    };
    let workspace = TempDir::new().expect("temporary workspace");
    let stub = stub_path();
    let stub_text = stub.to_str().expect("UTF-8 stub path");

    runtime().block_on(async {
        let sidecar = Sidecar::spawn_capability_with_command(
            &python,
            &[stub_text, "--health-minor", "1"],
            workspace.path(),
            None,
            None,
        )
        .await
        .expect("capability launch");
        assert!(
            capability_healthcheck_at(sidecar.port, &sidecar.token).await,
            "protocol 1.1.0 must be accepted by a protocol-1 shell"
        );
        sidecar.shutdown().await;
    });
}

/// The stub refuses the option at protocol 1.0, so the other tests show that it is not sent there.
#[test]
fn a_service_of_protocol_1_1_gets_the_results_folder_and_lives_as_long_as_its_stdin() {
    let Some(python) = find_python() else {
        eprintln!("skipping stdin test: no python on PATH");
        return;
    };
    let workspace = TempDir::new().expect("temporary workspace");
    let stub = stub_path();
    let stub_text = stub.to_str().expect("UTF-8 stub path");
    let ended = workspace.path().join("stdin-eof");
    let results = workspace.path().join("my results");

    let port = runtime().block_on(async {
        let sidecar = Sidecar::spawn_capability_with_command(
            &python,
            &[stub_text, "--probe-minor", "1", "--health-minor", "1"],
            workspace.path(),
            Some(&results),
            None,
        )
        .await
        .expect("capability launch");
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(
            capability_healthcheck_at(sidecar.port, &sidecar.token).await,
            "the service must keep running while the shell holds its stdin"
        );
        assert!(!ended.exists(), "stdin must stay open");
        assert_eq!(
            std::fs::read_to_string(workspace.path().join("run-root")).expect("run root"),
            results.to_str().expect("UTF-8 path")
        );
        let port = sidecar.port;
        sidecar.shutdown().await;
        port
    });
    wait_for_port_to_close(port);
}

#[test]
fn capability_restart_is_clean_without_orphans() {
    let Some(python) = find_python() else {
        eprintln!("skipping rollback test: no python on PATH");
        return;
    };
    let workspace = TempDir::new().expect("temporary workspace");
    let stub = stub_path();
    let stub_text = stub.to_str().expect("UTF-8 stub path");

    let (first_port, second_port) = runtime().block_on(async {
        let first = Sidecar::spawn_capability_with_command(
            &python,
            &[stub_text],
            workspace.path(),
            None,
            None,
        )
        .await
        .expect("capability launch");
        let first_port = first.port;
        first.shutdown().await;

        let second = Sidecar::spawn_capability_with_command(
            &python,
            &[stub_text],
            workspace.path(),
            None,
            None,
        )
        .await
        .expect("capability restart");
        assert!(capability_healthcheck_at(second.port, &second.token).await);
        let second_port = second.port;
        second.shutdown().await;
        (first_port, second_port)
    });

    wait_for_port_to_close(first_port);
    wait_for_port_to_close(second_port);
}

/// The stub refuses the option before protocol 1.4, as the real service does.
#[test]
fn a_service_of_protocol_1_4_gets_the_readable_folders_and_an_older_one_does_not() {
    let Some(python) = find_python() else {
        eprintln!("skipping readable folders test: no python on PATH");
        return;
    };
    let stub = stub_path();
    let stub_text = stub.to_str().expect("UTF-8 stub path");
    let folders = [PathBuf::from("/people/me"), PathBuf::from("/my cases")];
    runtime().block_on(async {
        for (minor, expected) in [("3", None), ("4", Some("/people/me\n/my cases"))] {
            let workspace = TempDir::new().expect("temporary workspace");
            let start_in = workspace.path().join("env");
            std::fs::create_dir(&start_in).expect("environment folder");
            let readable = Readable {
                folders: folders.to_vec(),
                start_in,
            };
            let sidecar = Sidecar::spawn_capability_with_command(
                &python,
                &[stub_text, "--probe-minor", minor, "--health-minor", minor],
                workspace.path(),
                None,
                Some(&readable),
            )
            .await
            .expect("capability launch");
            let seen = std::fs::read_to_string(readable.start_in.join("allowed-roots")).ok();
            assert!(!workspace.path().join("allowed-roots").exists());
            assert_eq!(seen.as_deref(), expected, "protocol 1.{minor}");
            sidecar.shutdown().await;
        }
    });
}
