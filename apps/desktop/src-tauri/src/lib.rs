mod ai_planner;
mod ai_process;
mod ai_prompt;
mod ai_providers;
mod ai_validate;
mod commands;
mod commands_extra;
mod desktop;
mod eventkit;
mod external;
mod launch;
mod mcp_connect;
mod ollama_http;

use kuro_fetch_core::{Store, resolve_default_db_path};
use launch::LaunchTimer;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Manager, RunEvent};
use tauri_plugin_global_shortcut::ShortcutState;

pub struct AppState {
    pub store: Arc<Mutex<Store>>,
    pub db_path: Arc<PathBuf>,
    pub backup_dir: Arc<PathBuf>,
    pub ai_active_pid: Arc<Mutex<Option<u32>>>,
    pub ai_run_seq: Arc<AtomicU64>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let launch_timer = LaunchTimer::start();
    let db_path = match resolve_default_db_path() {
        Ok(path) => path,
        Err(e) => fatal_alert(
            "Kuro Fetch can't prepare its database",
            &format!("Could not adopt existing data: {e}"),
        ),
    };
    let backup_dir = Arc::new(
        db_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("backups"),
    );
    let store = match Store::open(&db_path) {
        Ok(store) => store,
        Err(e) => fatal_alert(
            "Kuro Fetch can't open its database",
            &format!(
                "{}\n\n{e}\n\nAnother copy may be holding a lock, or the file came from a newer version. Backups are in {}.",
                db_path.display(),
                backup_dir.display()
            ),
        ),
    };
    launch_timer.stamp("store_open");
    let capture_shortcut = store
        .read_settings()
        .map(|s| s.capture_shortcut)
        .unwrap_or_else(|_| kuro_fetch_core::settings::DEFAULT_CAPTURE_SHORTCUT.to_string());

    let state = AppState {
        store: Arc::new(Mutex::new(store)),
        db_path: Arc::new(db_path),
        backup_dir: Arc::clone(&backup_dir),
        ai_active_pid: Arc::new(Mutex::new(None)),
        ai_run_seq: Arc::new(AtomicU64::new(0)),
    };

    let bench_mode = launch::bench_mode();

    let app = tauri::Builder::default()
        // Per Tauri docs, single-instance must be registered first.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            desktop::reveal_main_window(app, None);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        desktop::reveal_main_window(app, Some("open-quick-capture"));
                    }
                })
                .build(),
        )
        .manage(state)
        .manage(launch_timer)
        .manage(desktop::DesktopRuntime::new())
        .setup(move |app| {
            app.state::<LaunchTimer>().stamp("setup_start");
            desktop::configure(app, &capture_shortcut)?;
            app.state::<LaunchTimer>().stamp("setup");
            if !bench_mode {
                // Daily rotating backup, kept off the launch path.
                let store_bg = Arc::clone(&app.state::<AppState>().store);
                let dir_bg = Arc::clone(&backup_dir);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(2));
                    if let Ok(guard) = store_bg.lock() {
                        let _ = guard.create_rotating_backup(&dir_bg, 7);
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_current_week_start,
            commands::shift_week_start,
            commands::get_shortcut_status,
            launch::report_frame1,
            commands::get_data_version,
            commands::get_week,
            commands::set_intention,
            commands::add_block,
            commands::update_block_text,
            commands::toggle_todo,
            commands::move_block,
            commands::set_block_goal,
            commands::delete_block,
            commands::create_goal,
            commands::archive_goal,
            commands::update_settings,
            commands::trigger_rollover,
            commands::search_blocks,
            commands::sync_macos_calendar,
            commands::import_ics_file,
            commands::export_week_markdown,
            commands::undo_last,
            commands::redo_last,
            commands::get_undo_status,
            commands::list_routines,
            commands::add_routine,
            commands::delete_routine,
            commands::seed_week_routines,
            commands::list_icebox,
            commands::add_icebox_item,
            commands::move_block_to_week,
            commands::list_archived_weeks,
            commands::goal_balance,
            commands::get_stale_items,
            commands::close_day,
            commands::mine_week_digest,
            commands::plan_workback,
            commands_extra::list_workback_plans,
            commands_extra::save_workback_plan,
            commands_extra::delete_workback_plan,
            commands_extra::schedule_workback_plan,
            commands_extra::list_activity,
            commands_extra::undo_activity_entry,
            commands_extra::preview_quick_capture,
            commands_extra::quick_capture,
            commands_extra::set_block_minutes,
            commands::create_backup,
            commands::export_json_snapshot,
            external::export_json_snapshot_to,
            external::open_external_url,
            ai_providers::detect_ai_providers,
            mcp_connect::get_mcp_connect_info,
            ai_planner::run_ai_plan,
            ai_planner::cancel_ai_plan,
            ai_planner::apply_ai_plan,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Kuro Fetch desktop application");
    app.state::<LaunchTimer>().stamp("built");

    app.run(|app_handle, event| match event {
        RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } => {
            desktop::reveal_main_window(app_handle, None);
        }
        RunEvent::ExitRequested { .. } => {
            ai_process::kill_active_child(app_handle);
            app_handle
                .state::<desktop::DesktopRuntime>()
                .is_quitting
                .store(true, Ordering::SeqCst);
        }
        _ => {}
    });
}

/// Show a native alert before any window exists, then exit. Title and message travel as `argv`,
/// so paths with quotes or backslashes need no AppleScript escaping.
fn fatal_alert(title: &str, message: &str) -> ! {
    eprintln!("{title}: {message}");
    let _ = std::process::Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "display alert (item 1 of argv) message (item 2 of argv) as critical",
            "-e",
            "end run",
            title,
            message,
        ])
        .status();
    std::process::exit(1);
}
