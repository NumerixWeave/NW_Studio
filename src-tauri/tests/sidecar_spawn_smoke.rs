//! Sidecar spawn, READY handshake, health check and lifecycle against the
//! hermetic stub `tests/stub_server.py`. Skipped when no Python is on PATH.

use std::path::PathBuf;
use std::time::Duration;

use numerixweave_studio_lib::sidecar::{Sidecar, SidecarError};

fn stub_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("stub_server.py")
}

fn find_python() -> Option<String> {
    for name in ["python3", "python"] {
        if let Ok(out) = std::process::Command::new("which").arg(name).output() {
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !p.is_empty() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Multi-thread runtime: the sidecar spawns background tasks.
fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
}

#[test]
fn spawn_smoke() {
    let Some(python) = find_python() else {
        eprintln!("skipping spawn_smoke: no python on PATH");
        return;
    };
    let stub = stub_path();
    let cwd = std::env::current_dir().expect("cwd");

    rt().block_on(async move {
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            Sidecar::spawn_with_command(&python, &[stub.to_str().expect("utf8 stub path")], &cwd),
        )
        .await
        .expect("spawn must complete within 5 s");

        let sidecar = result.expect("spawn against stub should be Ok");
        assert!(sidecar.port > 0, "expected an OS-assigned port > 0");
        assert_eq!(sidecar.token.len(), 32, "token should be 32 chars");

        let healthy = sidecar.healthcheck().await;
        assert!(healthy, "healthcheck against the stub should return true");

        sidecar.shutdown().await;
    });
}

/// `--echo-token` is per child, so concurrent tests cannot interfere.
#[test]
fn token_mismatch_rejected() {
    let Some(python) = find_python() else {
        eprintln!("skipping token_mismatch_rejected: no python on PATH");
        return;
    };
    let stub = stub_path();
    let cwd = std::env::current_dir().expect("cwd");

    let outcome = rt().block_on(async move {
        tokio::time::timeout(
            Duration::from_secs(5),
            Sidecar::spawn_with_command(
                &python,
                &[
                    stub.to_str().expect("utf8 stub path"),
                    "--echo-token",
                    "this-is-not-the-token-we-sent",
                ],
                &cwd,
            ),
        )
        .await
        .expect("spawn must complete within 5 s")
    });

    match outcome {
        Err(SidecarError::TokenMismatch) => {}
        other => panic!("expected TokenMismatch, got {other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn child_killed_on_drop() {
    let Some(python) = find_python() else {
        eprintln!("skipping child_killed_on_drop: no python on PATH");
        return;
    };
    let stub = stub_path();
    let cwd = std::env::current_dir().expect("cwd");

    let runtime = rt();
    let port = runtime.block_on(async move {
        let sidecar =
            Sidecar::spawn_with_command(&python, &[stub.to_str().expect("utf8 stub path")], &cwd)
                .await
                .expect("spawn against stub should be Ok");

        // The port closing is a /proc-free probe that the child is gone.
        let port = sidecar.port;
        drop(sidecar);
        port
    });

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let addr: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().expect("socket addr");
    let mut still_up = true;
    while std::time::Instant::now() < deadline {
        match std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)) {
            Ok(_) => std::thread::sleep(Duration::from_millis(150)),
            Err(_) => {
                still_up = false;
                break;
            }
        }
    }
    assert!(
        !still_up,
        "child should be reaped on drop (port {port} still accepting after 3 s)"
    );
}

/// ~80 KB of stderr before READY overflows the ~64 KB pipe buffer unless stderr is drained.
#[test]
fn stderr_flood_completes_without_hang() {
    let Some(python) = find_python() else {
        eprintln!("skipping stderr_flood_completes_without_hang: no python on PATH");
        return;
    };
    let stub = stub_path();
    let cwd = std::env::current_dir().expect("cwd");

    rt().block_on(async move {
        let result = tokio::time::timeout(
            Duration::from_secs(10),
            Sidecar::spawn_with_command(
                &python,
                &[
                    stub.to_str().expect("utf8 stub path"),
                    "--stderr-flood",
                    "2000",
                ],
                &cwd,
            ),
        )
        .await
        .expect("spawn must complete within 10 s (stderr drain prevents pipe-buffer deadlock)");

        let sidecar = result.expect("spawn with stderr-flood should succeed");
        assert!(sidecar.port > 0, "expected an OS-assigned port > 0");

        sidecar.shutdown().await;
    });
}

/// The stub prints `stub log line 0..4` after READY.
#[test]
fn ring_buffer_captures_post_ready_chatter() {
    let Some(python) = find_python() else {
        eprintln!("skipping ring_buffer_captures_post_ready_chatter: no python on PATH");
        return;
    };
    let stub = stub_path();
    let cwd = std::env::current_dir().expect("cwd");

    rt().block_on(async move {
        let sidecar = tokio::time::timeout(
            Duration::from_secs(5),
            Sidecar::spawn_with_command(&python, &[stub.to_str().expect("utf8 stub path")], &cwd),
        )
        .await
        .expect("spawn must complete within 5 s")
        .expect("spawn against stub should be Ok");

        let log = sidecar.log();

        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut found = false;
        while std::time::Instant::now() < deadline {
            let snap = log.snapshot();
            let all_present =
                (0..5).all(|i| snap.iter().any(|l| l == &format!("stub log line {i}")));
            if all_present {
                found = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        sidecar.shutdown().await;

        assert!(
            found,
            "ring buffer did not capture all 5 post-READY chatter lines within 3 s"
        );
    });
}

/// Run with `cargo test --test sidecar_spawn_smoke real_server_handshake -- --ignored`.
#[test]
#[ignore = "spawns the real capability service; slow + env-dependent"]
fn real_server_handshake() {
    use numerixweave_studio_lib::workspace::{find_workspace_root, workspace_from_root};
    let cwd = std::env::current_dir().expect("cwd");
    let Some(root) = find_workspace_root(&cwd) else {
        eprintln!("skipping real_server_handshake: not inside a NumerixWeave workspace");
        return;
    };
    let ws = workspace_from_root(root);

    rt().block_on(async move {
        let sidecar = tokio::time::timeout(
            Duration::from_secs(30),
            Sidecar::spawn(&ws.python, &ws.root),
        )
        .await
        .expect("spawn must complete within 30 s")
        .expect("real server spawn should be Ok");
        assert!(sidecar.port > 0);
        assert!(
            sidecar.healthcheck().await,
            "real healthcheck should be 200"
        );
        sidecar.shutdown().await;
    });
}
