use kuro_fetch_core::CalendarEventInput;

#[cfg(target_os = "macos")]
mod imp {
    use super::CalendarEventInput;
    use chrono::{Duration, Local, NaiveTime, TimeZone};
    use kuro_fetch_core::week_math::{monday_of, parse_iso_date};
    use serde::Deserialize;
    use std::ffi::{CStr, c_char};

    unsafe extern "C" {
        fn kuro_fetch_eventkit_week(start_epoch_sec: i64, end_epoch_sec: i64) -> *mut c_char;
        fn kuro_fetch_free_string(ptr: *mut c_char);
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct BridgePayload {
        ok: bool,
        events: Option<Vec<CalendarEventInput>>,
        error_code: Option<String>,
        error: Option<String>,
    }

    pub fn fetch_week_events(week_start: &str) -> Result<Vec<CalendarEventInput>, String> {
        let monday = monday_of(parse_iso_date(week_start).map_err(|e| e.to_string())?);
        let next_monday = monday + Duration::days(7);
        let midnight = NaiveTime::from_hms_opt(0, 0, 0).expect("midnight");

        let start_dt = Local
            .from_local_datetime(&monday.and_time(midnight))
            .earliest()
            .ok_or_else(|| "could not resolve local Monday start".to_string())?;
        let end_dt = Local
            .from_local_datetime(&next_monday.and_time(midnight))
            .earliest()
            .ok_or_else(|| "could not resolve local Monday end".to_string())?;

        // SAFETY: Objective-C bridge allocates a null-terminated UTF-8 string freed below.
        let raw_ptr = unsafe { kuro_fetch_eventkit_week(start_dt.timestamp(), end_dt.timestamp()) };
        if raw_ptr.is_null() {
            return Err("EventKit bridge returned null".to_string());
        }
        let json_str = unsafe {
            let s = CStr::from_ptr(raw_ptr).to_string_lossy().into_owned();
            kuro_fetch_free_string(raw_ptr);
            s
        };

        let payload: BridgePayload = serde_json::from_str(&json_str)
            .map_err(|e| format!("invalid EventKit bridge JSON: {e}"))?;
        if !payload.ok {
            let code = payload
                .error_code
                .unwrap_or_else(|| "EVENTKIT_ERROR".into());
            let msg = payload
                .error
                .unwrap_or_else(|| "Calendar access unavailable".into());
            return Err(format!("{code}: {msg}"));
        }
        Ok(payload.events.unwrap_or_default())
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::CalendarEventInput;

    pub fn fetch_week_events(_week_start: &str) -> Result<Vec<CalendarEventInput>, String> {
        Err("EVENTKIT_UNSUPPORTED: macOS EventKit sync is only available on macOS. Use Import .ics instead.".to_string())
    }
}

pub fn fetch_week_events(week_start: &str) -> Result<Vec<CalendarEventInput>, String> {
    imp::fetch_week_events(week_start)
}
