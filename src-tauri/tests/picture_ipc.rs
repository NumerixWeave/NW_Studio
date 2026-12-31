//! Pictures over IPC under the Tauri mock runtime (`tauri/test`). The dialogs are not covered here.

use numerixweave_studio_lib::pictures;

use tauri::test::{get_ipc_response, mock_builder, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::WebviewWindowBuilder;

/// The bytes reach the command in both forms that a window can send them in, and nothing is written
/// before the user has chosen a place.
#[test]
fn a_picture_needs_a_chosen_place_and_its_headers() {
    let app = mock_builder()
        .manage(pictures::ChosenPlace::default())
        .invoke_handler(tauri::generate_handler![pictures::save_picture])
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("failed to build mock app");
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("mock webview window");
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([0; 17]);
    png.extend(b"\0\0\0\0IDAT\0\0\0\0\0\0\0\0IEND\0\0\0\0");
    let send = |body: tauri::ipc::InvokeBody, headers: &[(&'static str, &'static str)]| {
        let mut request = InvokeRequest {
            cmd: "save_picture".into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body,
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        for (name, value) in headers {
            request.headers.insert(*name, value.parse().unwrap());
        }
        get_ipc_response(&webview, request)
            .expect_err("no place was chosen")
            .to_string()
    };
    let headers = [("picture-place", "1"), ("picture-number", "1")];
    assert!(send(png.clone().into(), &headers[..1]).contains("picture-number"));
    assert!(send(b"text".to_vec().into(), &headers).contains("not a whole PNG"));
    assert!(send(png.clone().into(), &headers).contains("where you have chosen"));
    let list = serde_json::to_value(&png).unwrap();
    assert!(send(list.into(), &headers).contains("where you have chosen"));
}
