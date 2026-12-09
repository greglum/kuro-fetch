//! Launch timing for the half-bounce benchmark. Inert unless `KURO_FETCH_BENCH_LOG` is set.

use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tauri::{AppHandle, Manager, State};

use crate::desktop;

/// Process-relative stamps (ms since `run()` began), written as one log line at first data paint.
pub struct LaunchTimer {
    started_at: Instant,
    stamps: Mutex<Vec<(&'static str, f64)>>,
    reported: AtomicBool,
}

impl LaunchTimer {
    pub fn start() -> Self {
        Self {
            started_at: Instant::now(),
            stamps: Mutex::new(Vec::new()),
            reported: AtomicBool::new(false),
        }
    }

    fn elapsed_ms(&self) -> f64 {
        self.started_at.elapsed().as_secs_f64() * 1000.0
    }

    pub fn stamp(&self, name: &'static str) {
        let ms = self.elapsed_ms();
        if let Ok(mut stamps) = self.stamps.lock() {
            stamps.push((name, ms));
        }
    }
}

pub fn bench_mode() -> bool {
    std::env::var("KURO_FETCH_BENCH_LOG").is_ok_and(|v| !v.trim().is_empty())
}

/// Called once by the webview after the first week has painted. `script_ms` and `paint_ms` are
/// `performance.now()` readings, so they count from the webview's own navigation start.
#[tauri::command]
pub fn report_frame1(app: AppHandle, timer: State<'_, LaunchTimer>, script_ms: f64, paint_ms: f64) {
    if timer.reported.swap(true, Ordering::SeqCst) {
        return;
    }
    let total_ms = timer.elapsed_ms();
    if let Ok(log_path) = std::env::var("KURO_FETCH_BENCH_LOG")
        && !log_path.trim().is_empty()
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
    {
        let mut line = String::new();
        for (name, ms) in timer.stamps.lock().map(|s| s.clone()).unwrap_or_default() {
            line.push_str(&format!("{name}_ms={ms:.2} "));
        }
        let _ = writeln!(
            file,
            "{line}webview_script_ms={script_ms:.2} webview_paint_ms={paint_ms:.2} total_to_data_paint_ms={total_ms:.2}"
        );
    }
    if std::env::var("KURO_FETCH_BENCH_EXIT").as_deref() == Ok("1") {
        app.state::<desktop::DesktopRuntime>()
            .is_quitting
            .store(true, Ordering::SeqCst);
        app.exit(0);
    }
}
