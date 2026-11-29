//! NumerixWeave Studio — Tauri 2 application shell.
//!
//! `run()` registers plugins (single-instance first, so a second launch reaches
//! the running instance before any window or service work), resolves the
//! workspace, spawns the capability service, polls its health, and shuts it
//! down gracefully on exit.

pub mod commands;
pub mod menu;
pub mod sidecar;
pub mod telemetry;
pub mod workspace;

use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{Emitter, Manager};

use sidecar::Sidecar;

/// Health-check cadence and the consecutive failures before the webview is told.
const HEALTH_INTERVAL: Duration = Duration::from_secs(2);
const HEALTH_FAIL_THRESHOLD: u32 = 3;

/// Events the webview listens for.
const EV_NEEDS_PICKER: &str = "workspace://needs-picker";
const EV_MISSING_PYTHON: &str = "workspace://missing-python";
const EV_UNHEALTHY: &str = "sidecar://unhealthy";

/// Application-wide managed state.
///
/// The sidecar is `None` until a workspace is resolved and verified, so
/// `get_backend` can report "not ready" instead of panicking.
#[derive(Default)]
pub struct AppState {
    pub sidecar: Mutex<Option<Sidecar>>,
    health_generation: AtomicU64,
}

impl AppState {
    /// Invalidate earlier health loops; returns the generation for the next backend.
    pub(crate) fn invalidate_health_loops(&self) -> u64 {
        self.health_generation.fetch_add(1, Ordering::SeqCst) + 1
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // single-instance must be registered first (Tauri 2).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_backend,
            commands::restart_backend,
            commands::read_text_file,
            commands::write_text_file,
            commands::validate_native_file_filters_cmd,
            commands::resolve_contained_path,
            telemetry::gui_telemetry_status,
            telemetry::record_gui_telemetry,
            workspace::ensure_workspace_ready,
            workspace::select_workspace,
            workspace::select_python,
        ])
        .setup(|app| {
            let menu = menu::build_menu(app.handle())?;
            app.set_menu(menu)?;
            app.on_menu_event(|app, event| {
                menu::on_menu_event(app, event.id().as_ref());
            });

            // Off the main thread so window creation is never blocked.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                setup_backend(handle).await;
            });

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } = event {
            // SIGTERM → 5 s → SIGKILL; block so the child is reaped before exit.
            let state = app_handle.state::<AppState>();
            let sidecar = state.sidecar.lock().ok().and_then(|mut g| g.take());
            if let Some(sc) = sidecar {
                tauri::async_runtime::block_on(async move {
                    sc.shutdown().await;
                });
            }
        }
    });
}

/// Discover the workspace, spawn the sidecar and start the health loop; any
/// non-ready outcome is reported to the webview as an event.
pub(crate) async fn setup_backend(handle: tauri::AppHandle) {
    let app_data_dir = match handle.path().app_data_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("[setup] cannot resolve app_data_dir: {e}");
            let _ = handle.emit(EV_NEEDS_PICKER, ());
            return;
        }
    };

    let ws = match workspace::discover(&app_data_dir) {
        Ok(ws) => ws,
        Err(workspace::WorkspaceError::NeedsPicker) => {
            let _ = handle.emit(EV_NEEDS_PICKER, ());
            return;
        }
        Err(e) => {
            eprintln!("[setup] workspace discovery failed: {e}");
            let _ = handle.emit(EV_NEEDS_PICKER, ());
            return;
        }
    };

    match ws.verify() {
        workspace::VerifyOutcome::Ok => {}
        workspace::VerifyOutcome::MissingPython => {
            let _ = handle.emit(EV_MISSING_PYTHON, ());
            return;
        }
    }

    let sidecar = match Sidecar::spawn(&ws.python, &ws.root).await {
        Ok(sc) => sc,
        Err(e) => {
            eprintln!("[setup] sidecar spawn failed: {e:?}");
            let event = e.event_name();
            let err_msg = format!("Sidecar spawn failed: {e}");
            let _ = handle.emit(event, err_msg);
            return;
        }
    };
    let backend = sidecar.backend_info();

    let health_generation = {
        let state = handle.state::<AppState>();
        let mut guard = match state.sidecar.lock() {
            Ok(g) => g,
            Err(_) => {
                eprintln!("[setup] AppState mutex poisoned; aborting sidecar wiring");
                return;
            }
        };
        *guard = Some(sidecar);
        state.invalidate_health_loops()
    };

    let health_handle = handle.clone();
    tauri::async_runtime::spawn(async move {
        let mut consecutive_failures: u32 = 0;
        loop {
            tokio::time::sleep(HEALTH_INTERVAL).await;
            let healthy = healthcheck_state(&health_handle, health_generation).await;
            match healthy {
                Some(true) => consecutive_failures = 0,
                Some(false) => {
                    consecutive_failures += 1;
                    if consecutive_failures >= HEALTH_FAIL_THRESHOLD {
                        eprintln!(
                            "[health] sidecar unhealthy after {consecutive_failures} consecutive failures"
                        );
                        let err_msg = format!(
                            "Sidecar health check failed {} times.",
                            consecutive_failures
                        );
                        let _ = health_handle.emit(EV_UNHEALTHY, err_msg);
                        break;
                    }
                }
                // Sidecar taken (shutdown) or replaced.
                None => break,
            }
        }
    });

    eprintln!(
        "[setup] capability service ready on 127.0.0.1:{} (token len {})",
        backend.port,
        backend.token.len()
    );
}

/// Run one healthcheck; `None` when the sidecar is gone or replaced.
///
/// `(port, token)` is copied out so the `std::sync::Mutex` is never held across
/// an await.
async fn healthcheck_state(handle: &tauri::AppHandle, expected_generation: u64) -> Option<bool> {
    let (port, token) = {
        let state = handle.state::<AppState>();
        if state.health_generation.load(Ordering::SeqCst) != expected_generation {
            return None;
        }
        let guard = state.sidecar.lock().ok()?;
        if state.health_generation.load(Ordering::SeqCst) != expected_generation {
            return None;
        }
        let sc = guard.as_ref()?;
        (sc.port, sc.token.clone())
    };
    let state = handle.state::<AppState>();
    health_result_for_generation(
        &state.health_generation,
        expected_generation,
        sidecar::capability_healthcheck_at(port, &token),
    )
    .await
}

async fn health_result_for_generation<F>(
    generation: &AtomicU64,
    expected_generation: u64,
    healthcheck: F,
) -> Option<bool>
where
    F: Future<Output = bool>,
{
    if generation.load(Ordering::SeqCst) != expected_generation {
        return None;
    }
    let healthy = healthcheck.await;
    (generation.load(Ordering::SeqCst) == expected_generation).then_some(healthy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    #[tokio::test]
    async fn stale_health_generation_never_polls_replacement_backend() {
        let generation = AtomicU64::new(2);
        let polled = AtomicBool::new(false);

        let result = health_result_for_generation(&generation, 1, async {
            polled.store(true, Ordering::SeqCst);
            false
        })
        .await;

        assert_eq!(result, None);
        assert!(!polled.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn same_target_restart_discards_inflight_stale_health_failure() {
        let generation = Arc::new(AtomicU64::new(7));
        let started = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn({
            let generation = Arc::clone(&generation);
            let started = Arc::clone(&started);
            let release = Arc::clone(&release);
            async move {
                health_result_for_generation(&generation, 7, async move {
                    started.store(true, Ordering::SeqCst);
                    while !release.load(Ordering::SeqCst) {
                        tokio::task::yield_now().await;
                    }
                    false
                })
                .await
            }
        });

        while !started.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
        generation.fetch_add(1, Ordering::SeqCst);
        release.store(true, Ordering::SeqCst);

        assert_eq!(task.await.expect("health task joined"), None);
    }
}
