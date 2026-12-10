use kuro_fetch_runtime::KuroRuntime;

use crate::engine_ops;
use crate::types_core::{FfiDayKey, KuroFfiError};

#[uniffi::export]
pub fn resolve_default_db_path() -> Result<String, KuroFfiError> {
    let path = kuro_fetch_core::resolve_default_db_path()?;
    Ok(path.to_string_lossy().to_string())
}

#[uniffi::export]
pub fn current_week_start() -> String {
    kuro_fetch_core::current_week_start()
}

#[uniffi::export]
pub fn next_week_start(week_start: String) -> Result<String, KuroFfiError> {
    kuro_fetch_core::next_week_start(&week_start).map_err(Into::into)
}

#[uniffi::export]
pub fn prev_week_start(week_start: String) -> Result<String, KuroFfiError> {
    kuro_fetch_core::prev_week_start(&week_start).map_err(Into::into)
}

#[uniffi::export]
pub fn shift_week_start(week_start: String, delta_weeks: i64) -> Result<String, KuroFfiError> {
    kuro_fetch_core::shift_week_start(&week_start, delta_weeks).map_err(Into::into)
}

#[uniffi::export]
pub fn normalize_week_start(raw: String) -> Result<String, KuroFfiError> {
    kuro_fetch_core::normalize_week_start(&raw).map_err(Into::into)
}

#[uniffi::export]
pub fn validate_external_url(url: String) -> Result<String, KuroFfiError> {
    KuroRuntime::validate_external_url(&url).map_err(Into::into)
}

#[uniffi::export]
pub fn default_capture_shortcut() -> String {
    engine_ops::default_capture_shortcut()
}

#[uniffi::export]
pub fn default_ollama_url() -> String {
    engine_ops::default_ollama_url()
}

#[uniffi::export]
pub fn day_key_as_str(day: FfiDayKey) -> String {
    engine_ops::day_key_as_str(day)
}
