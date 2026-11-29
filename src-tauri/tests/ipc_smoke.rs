//! Headless IPC and menu tests under the Tauri mock runtime (`tauri/test`).
//!
//! The OS window, accelerators and a real sidecar handshake are not covered here.

use numerixweave_studio_lib::{menu, AppState};

use tauri::test::{get_ipc_response, mock_builder, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::WebviewWindowBuilder;

/// Mock app with an empty `AppState` and the production `get_backend` handler.
fn build_mock_app() -> tauri::App<tauri::test::MockRuntime> {
    mock_builder()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![numerixweave_studio_lib::commands::get_backend])
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("failed to build mock app")
}

#[test]
fn get_backend_reports_not_ready_when_sidecar_absent() {
    let app = build_mock_app();
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("mock webview window");

    let res = get_ipc_response(
        &webview,
        InvokeRequest {
            cmd: "get_backend".into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: tauri::ipc::InvokeBody::default(),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    );

    let err = res.expect_err("get_backend with no sidecar should be an Err over IPC");
    let msg = err.to_string();
    assert!(
        msg.contains("sidecar not ready"),
        "expected 'sidecar not ready' error, got: {msg}"
    );
}

/// The IDs double as event names the webview listens for.
#[test]
fn menu_event_ids_are_stable() {
    assert_eq!(menu::MENU_OPEN, "menu://open");
    assert_eq!(menu::MENU_SAVE_AS, "menu://save_as");
}

/// macOS `muda` requires the main thread, and cargo runs tests on workers;
/// production builds the menu from the main-thread `setup` hook.
#[test]
#[ignore = "muda menus require the macOS main thread; cargo runs tests on worker threads"]
fn native_menu_builds_with_file_and_edit_submenus() {
    let app = build_mock_app();
    let n = menu::submenu_count(app.handle()).expect("menu should build without panic");
    assert_eq!(
        n, 2,
        "expected exactly two top-level submenus (File + Edit)"
    );
}
