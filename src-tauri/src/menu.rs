//! Native application menu: File (Open, Save, Save As, Quit) and Edit (predefined
//! clipboard items, so OS bindings work unaided).
//!
//! The custom item IDs double as the event names forwarded to the webview;
//! the Rust side never touches the filesystem here.

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Runtime};

/// Stable menu-item / event IDs shared with the webview.
pub const MENU_OPEN: &str = "menu://open";
pub const MENU_SAVE: &str = "menu://save";
pub const MENU_SAVE_AS: &str = "menu://save_as";

/// Build the application menu; generic so the `tauri::test` mock runtime can build it.
pub fn build_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let open = MenuItemBuilder::with_id(MENU_OPEN, "Open YAML…")
        .accelerator("CmdOrCtrl+O")
        .build(app)?;
    let save = MenuItemBuilder::with_id(MENU_SAVE, "Save")
        .accelerator("CmdOrCtrl+S")
        .build(app)?;
    let save_as = MenuItemBuilder::with_id(MENU_SAVE_AS, "Save YAML As…")
        .accelerator("CmdOrCtrl+Shift+S")
        .build(app)?;
    let quit = PredefinedMenuItem::quit(app, Some("Quit"))?;

    let file = SubmenuBuilder::new(app, "File")
        .item(&open)
        .item(&save)
        .item(&save_as)
        .separator()
        .item(&quit)
        .build()?;

    let edit = SubmenuBuilder::new(app, "Edit")
        .item(&PredefinedMenuItem::cut(app, Some("Cut"))?)
        .item(&PredefinedMenuItem::copy(app, Some("Copy"))?)
        .item(&PredefinedMenuItem::paste(app, Some("Paste"))?)
        .item(&PredefinedMenuItem::select_all(app, Some("Select All"))?)
        .build()?;

    MenuBuilder::new(app).item(&file).item(&edit).build()
}

/// Forward the custom File items to the webview; predefined items are OS-handled.
pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event_id: &str) {
    match event_id {
        MENU_OPEN => {
            if let Err(e) = app.emit(MENU_OPEN, ()) {
                eprintln!("[menu] failed to emit {MENU_OPEN}: {e}");
            }
        }
        MENU_SAVE => {
            if let Err(e) = app.emit(MENU_SAVE, ()) {
                eprintln!("[menu] failed to emit {MENU_SAVE}: {e}");
            }
        }
        MENU_SAVE_AS => {
            if let Err(e) = app.emit(MENU_SAVE_AS, ()) {
                eprintln!("[menu] failed to emit {MENU_SAVE_AS}: {e}");
            }
        }
        _ => {}
    }
}

/// Top-level item count of the built menu (used by the headless menu test).
pub fn submenu_count<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<usize> {
    let menu = build_menu(app)?;
    Ok(menu.items()?.len())
}
