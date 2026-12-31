//! NumerixWeave Studio — Tauri 2 application shell.
//!
//! `run()` registers plugins (single-instance first, so a second launch reaches
//! the running instance before any window or service work), resolves the
//! workspace, spawns the capability service, polls its health, and shuts it
//! down gracefully on exit.

pub mod agent;
pub mod analysis;
pub mod assistant;
pub mod blender;
pub mod cluster;
pub mod commands;
pub mod documents;
pub mod elements;
pub mod folders;
pub mod menu;
pub mod pictures;
mod process;
pub mod results;
pub mod runs;
pub mod sidecar;
pub mod telemetry;
pub mod view;
pub mod workspace;

use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{Emitter, Manager};

use agent::conversation;
use sidecar::Sidecar;

/// Health-check cadence and the consecutive failures before the webview is told.
const HEALTH_INTERVAL: Duration = Duration::from_secs(2);
const HEALTH_FAIL_THRESHOLD: u32 = 3;
/// How long the end of Studio waits for the end of a drawing. Blender itself needs less.
const BLENDER_LIMIT: Duration = Duration::from_secs(10);
/// The same for the cluster program. A submission that is ended here can be asked about again.
const CLUSTER_LIMIT: Duration = Duration::from_secs(10);
/// Studio ends after this time in any case, also when a command still waits for the window.
const EXIT_LIMIT: Duration = Duration::from_secs(20);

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
    /// Where the running service keeps results.
    pub results: Mutex<results::ResultsInUse>,
    health_generation: AtomicU64,
    pub launch_failure: Mutex<Option<LaunchFailure>>,
    /// Held during a start. A second one at the same time would replace the service of the first.
    pub(crate) starting: tokio::sync::Mutex<()>,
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
        .manage(documents::ChosenFiles::default())
        .manage(pictures::ChosenPlace::default())
        .manage(blender::Renders::default())
        .manage(cluster::work::Clusters::default())
        .manage(conversation::Agents::default())
        .manage(view::open::Views::default())
        .manage(runs::ChosenMeshes::default())
        .manage(runs::Looks::default())
        .manage(analysis::job::Jobs::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_backend,
            commands::launch_failure,
            commands::restart_backend,
            documents::read_text_file,
            documents::read_open_file,
            documents::write_text_file,
            documents::pick_document,
            documents::pick_save_path,
            blender::blender_setup,
            blender::pick_blender,
            blender::pick_nw_blender,
            blender::blender_draw,
            blender::blender_stop,
            cluster::commands::cluster_settings,
            cluster::commands::pick_cluster_program,
            cluster::commands::pick_cluster_folder,
            cluster::commands::clear_cluster_folder,
            cluster::commands::save_cluster_words,
            cluster::commands::remove_cluster_program,
            cluster::commands::cluster_targets,
            cluster::commands::cluster_check,
            cluster::commands::cluster_case_problem,
            cluster::commands::pick_folder_to_send,
            cluster::commands::cluster_plan,
            cluster::commands::cluster_submit,
            cluster::commands::cluster_ask_again,
            cluster::commands::cluster_set_aside,
            cluster::commands::cluster_dismiss,
            cluster::commands::cluster_stop_sending,
            cluster::commands::cluster_jobs,
            cluster::commands::cluster_look,
            cluster::commands::cluster_log,
            cluster::commands::cluster_cancel,
            cluster::commands::cluster_fetch_offer,
            cluster::commands::cluster_fetch,
            cluster::commands::cluster_fetching,
            cluster::commands::cluster_stop_fetching,
            pictures::pick_picture_file,
            pictures::pick_film_file,
            pictures::pick_picture_folder,
            pictures::pick_table_file,
            pictures::save_picture,
            commands::validate_native_file_filters_cmd,
            commands::resolve_contained_path,
            assistant::assistant_info,
            conversation::local_server,
            conversation::save_local_server,
            conversation::agent_list,
            conversation::agent_start,
            conversation::agent_send,
            conversation::agent_answer,
            conversation::agent_stop,
            #[cfg(unix)]
            conversation::agent_admit,
            #[cfg(unix)]
            conversation::agent_take_over,
            #[cfg(unix)]
            conversation::agent_let_go_on,
            conversation::agent_close,
            conversation::agent_text_before,
            conversation::agent_history,
            conversation::agent_history_read,
            conversation::agent_history_until,
            conversation::agent_history_delete,
            conversation::agent_history_keep,
            assistant::assistant_folder_list,
            folders::readable_folders,
            folders::add_readable_folder,
            folders::remove_readable_folder,
            results::results_info,
            results::save_results_settings,
            results::results_usage,
            runs::list_runs,
            runs::run_details,
            runs::run_log,
            runs::run_setup,
            runs::record_run,
            runs::open_run_in_paraview,
            runs::results_offer,
            runs::index_results,
            runs::choose_mesh_file,
            runs::add_runs_folder,
            runs::remove_runs_folder,
            view::open::view_open,
            view::open::view_surface,
            view::open::view_values,
            view::deformed::view_shift,
            view::deformed::view_outline,
            view::open::view_probe,
            view::open::view_probe_recovered,
            view::open::view_eroded,
            view::open::view_close,
            analysis::commands::analysis_select,
            analysis::commands::analysis_size,
            analysis::commands::analysis_curve,
            analysis::commands::analysis_cracks,
            analysis::commands::analysis_crack_faces,
            analysis::commands::analysis_follow_cracks,
            analysis::commands::analysis_facts,
            analysis::commands::analysis_question_size,
            analysis::commands::analysis_question,
            analysis::commands::compare_facts,
            analysis::commands::compare_step,
            analysis::commands::compare_numbers,
            analysis::commands::compare_at,
            analysis::commands::compare_size,
            analysis::commands::compare_series,
            analysis::commands::mesh_error_step,
            analysis::commands::mesh_error_numbers,
            analysis::commands::mesh_error_at,
            analysis::commands::analysis_stop,
            analysis::commands::analysis_stop_cracks,
            analysis::commands::analysis_against,
            analysis::commands::analysis_toughness,
            analysis::commands::save_table,
            analysis::commands::open_table,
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
            let cleaning = handle.clone();
            tauri::async_runtime::spawn_blocking(move || {
                cluster::commands::clean_up(&cleaning);
            });
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<AppState>();
                let _one = state.starting.lock().await;
                setup_backend(handle.clone()).await;
            });

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        // Quit in the menu of macOS sends only `Exit`. What is ended the first time is not there
        // the second time.
        if let tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit = event {
            std::thread::spawn(|| {
                std::thread::sleep(EXIT_LIMIT);
                std::process::exit(1);
            });
            let agents = app_handle.state::<conversation::Agents>();
            tauri::async_runtime::block_on(agents.close());
            let renders = app_handle.state::<blender::Renders>();
            let clusters = app_handle.state::<cluster::work::Clusters>();
            tauri::async_runtime::block_on(async {
                tokio::join!(
                    renders.stop_within(BLENDER_LIMIT),
                    clusters.close_within(CLUSTER_LIMIT)
                )
            });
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

/// Why the last start gave no service.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LaunchFailure {
    /// Name of the event that was sent.
    pub event: &'static str,
    pub message: String,
}

/// Tell the window, and remember it: an event that comes before the window listens is lost.
fn report_failure(handle: &tauri::AppHandle, event: &'static str, message: String) {
    if let Ok(mut failure) = handle.state::<AppState>().launch_failure.lock() {
        *failure = Some(LaunchFailure {
            event,
            message: message.clone(),
        });
    }
    let _ = handle.emit(event, message);
}

/// Discover the workspace, spawn the sidecar and start the health loop; any
/// non-ready outcome is reported to the webview as an event.
pub(crate) async fn setup_backend(handle: tauri::AppHandle) {
    if let Ok(mut failure) = handle.state::<AppState>().launch_failure.lock() {
        *failure = None;
    }
    // Runs can be looked at without a service, so this does not wait for one.
    let results_folder = results::prepare_for_start(&handle);
    let app_data_dir = match handle.path().app_data_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("[setup] cannot resolve app_data_dir: {e}");
            report_failure(&handle, EV_NEEDS_PICKER, String::new());
            return;
        }
    };

    let ws = match workspace::discover(&app_data_dir) {
        Ok(ws) => ws,
        Err(workspace::WorkspaceError::NeedsPicker) => {
            report_failure(&handle, EV_NEEDS_PICKER, String::new());
            return;
        }
        Err(e) => {
            eprintln!("[setup] workspace discovery failed: {e}");
            report_failure(&handle, EV_NEEDS_PICKER, String::new());
            return;
        }
    };

    match ws.verify() {
        workspace::VerifyOutcome::Ok => {}
        workspace::VerifyOutcome::MissingPython => {
            report_failure(&handle, EV_MISSING_PYTHON, String::new());
            return;
        }
    }

    let readable = folders::prepare_for_start(&handle, &ws).await;
    let started = Sidecar::spawn(
        &ws.python,
        &ws.root,
        results_folder.as_deref(),
        Some(&readable),
    );
    let sidecar = match started.await {
        Ok(sc) => sc,
        Err(e) => {
            eprintln!("[setup] sidecar spawn failed: {e:?}");
            let event = e.event_name();
            let err_msg = format!("Sidecar spawn failed: {e}");
            report_failure(&handle, event, err_msg);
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
