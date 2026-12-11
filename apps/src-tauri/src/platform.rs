use tauri::{AppHandle, Emitter, Manager};

#[cfg(windows)]
pub fn main_origin() -> &'static str {
    if tauri::is_dev() {
        "http://127.0.0.1:1421"
    } else {
        "http://tauri.localhost"
    }
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(windows)]
pub fn install_tray(app: &AppHandle) -> tauri::Result<()> {
    use tauri::{
        menu::{Menu, MenuItem},
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    };
    let open = MenuItem::with_id(app, "show", "Открыть Simple Harness", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выйти", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().expect("bundled app icon").clone())
        .tooltip("Simple Harness")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show(app),
            "quit" => {
                // The main window saves any edited note before acknowledging exit.
                let _ = app.emit_to("main", "exit-requested", ());
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}

#[tauri::command]
pub fn close_window(app: AppHandle, quit: bool) -> Result<(), String> {
    #[cfg(all(windows, feature = "extensions"))]
    let quit = app
        .state::<crate::task_store::TaskStore>()
        .pause_interrupted()
        .map_err(|e| e.to_string())?
        || quit;
    #[cfg(windows)]
    if !quit && app.tray_by_id("main").is_some() {
        return app
            .get_webview_window("main")
            .ok_or("Окно закрыто")?
            .hide()
            .map_err(|e| e.to_string());
    }
    #[cfg(all(windows, feature = "extensions"))]
    app.state::<crate::agent::Tasks>().shutdown();
    app.exit(0);
    Ok(())
}
