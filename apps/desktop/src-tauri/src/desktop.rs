use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    App, AppHandle, Emitter, Manager, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_global_shortcut::GlobalShortcutExt;

pub struct DesktopRuntime {
    pub is_quitting: AtomicBool,
    pub shortcut_status: std::sync::Mutex<String>,
}

impl DesktopRuntime {
    pub fn new() -> Self {
        Self {
            is_quitting: AtomicBool::new(false),
            shortcut_status: std::sync::Mutex::new("unregistered".to_string()),
        }
    }

    pub fn set_shortcut_status(&self, status: String) {
        if let Ok(mut guard) = self.shortcut_status.lock() {
            *guard = status;
        }
    }

    pub fn get_shortcut_status(&self) -> String {
        self.shortcut_status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "unknown".to_string())
    }
}

pub fn reveal_main_window(app: &AppHandle, event_to_emit: Option<&str>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        if let Some(ev) = event_to_emit {
            let _ = window.emit(ev, ());
        }
    }
}

pub fn configure(app: &mut App, capture_shortcut: &str) -> Result<(), String> {
    let runtime = app.state::<DesktopRuntime>();
    match app.global_shortcut().register(capture_shortcut) {
        Ok(()) => runtime.set_shortcut_status(format!("active ({capture_shortcut})")),
        Err(err) => runtime.set_shortcut_status(format!("unavailable ({capture_shortcut}): {err}")),
    }

    create_tray(app).map_err(|e| e.to_string())?;

    if let Some(window) = app.get_webview_window("main") {
        let app_handle = app.handle().clone();
        let win_clone = window.clone();
        window.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let quitting = app_handle
                    .state::<DesktopRuntime>()
                    .is_quitting
                    .load(Ordering::SeqCst);
                if !quitting {
                    api.prevent_close();
                    let _ = win_clone.hide();
                }
            }
        });
    }

    Ok(())
}

fn create_tray(app: &App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show Kuro Fetch", true, None::<&str>)?;
    let capture = MenuItem::with_id(app, "capture", "Quick capture", true, None::<&str>)?;
    let sync_cal = MenuItem::with_id(app, "sync_cal", "Sync Mac Calendar", true, None::<&str>)?;
    let export_md =
        MenuItem::with_id(app, "export_md", "Export Weekly Review", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Kuro Fetch", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &capture, &sync_cal, &export_md, &quit])?;

    let mut builder = TrayIconBuilder::with_id("kuro-fetch-tray")
        .tooltip("Kuro Fetch")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => reveal_main_window(app, None),
            "capture" => reveal_main_window(app, Some("open-quick-capture")),
            "sync_cal" => reveal_main_window(app, Some("menu-sync-calendar")),
            "export_md" => reveal_main_window(app, Some("menu-export-review")),
            "quit" => {
                app.state::<DesktopRuntime>()
                    .is_quitting
                    .store(true, Ordering::SeqCst);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                reveal_main_window(tray.app_handle(), None);
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    Ok(())
}
