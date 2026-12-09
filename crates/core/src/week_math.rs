use chrono::{Datelike, Duration, Local, NaiveDate, Utc};
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

use crate::model::{CoreError, DayKey};

static HLC_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Generate a monotonic, lexicographically sortable Hybrid Logical Clock string (`<ms13>-<seq4>`).
pub fn next_hlc() -> String {
    let ms = Utc::now().timestamp_millis().max(0) as u64;
    let seq = HLC_COUNTER.fetch_add(1, Ordering::Relaxed) % 10_000;
    format!("{ms:013}-{seq:04}")
}

/// Generate a monotonic HLC string strictly greater than `previous` even across processes.
pub fn next_hlc_after(previous: Option<&str>) -> String {
    let cand = next_hlc();
    let Some(prev) = previous.filter(|p| !p.is_empty()) else {
        return cand;
    };
    if cand.as_str() > prev {
        return cand;
    }
    if let Some((ms_str, seq_str)) = prev.split_once('-')
        && ms_str.len() == 13
        && seq_str.len() == 4
        && let (Ok(ms), Ok(seq)) = (ms_str.parse::<u64>(), seq_str.parse::<u64>())
    {
        let (next_ms, next_seq) = if seq < 9_999 {
            (ms, seq + 1)
        } else {
            (ms.saturating_add(1), 0)
        };
        return format!("{next_ms:013}-{next_seq:04}");
    }
    format!("{prev}~")
}

/// Generate a time-ordered UUIDv7 string for new user-created records.
pub fn new_id() -> String {
    Uuid::now_v7().to_string()
}

/// Parse an ISO `YYYY-MM-DD` date string.
pub fn parse_iso_date(raw: &str) -> Result<NaiveDate, CoreError> {
    // Bounded years keep later `date ± days` arithmetic far from chrono's overflow panic.
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .ok()
        .filter(|d| (1900..=9999).contains(&d.year()))
        .ok_or_else(|| CoreError::InvalidDate(raw.to_string()))
}

/// Return the Monday `YYYY-MM-DD` for any calendar date.
pub fn monday_of(date: NaiveDate) -> NaiveDate {
    let offset = i64::from(date.weekday().num_days_from_monday());
    date - Duration::days(offset)
}

pub(crate) fn day_for_date(date: NaiveDate) -> DayKey {
    DayKey::WEEKDAYS
        .get(date.weekday().num_days_from_monday() as usize)
        .copied()
        .unwrap_or(DayKey::Weekend)
}

/// Normalize any ISO date string to its Monday `YYYY-MM-DD`.
pub fn normalize_week_start(raw: &str) -> Result<String, CoreError> {
    let d = parse_iso_date(raw)?;
    Ok(monday_of(d).format("%Y-%m-%d").to_string())
}

/// Return the local-timezone Monday `YYYY-MM-DD` for today.
pub fn current_week_start() -> String {
    let today = Local::now().date_naive();
    monday_of(today).format("%Y-%m-%d").to_string()
}

/// Return the Monday `YYYY-MM-DD` immediately preceding `week_start`.
pub fn prev_week_start(week_start: &str) -> Result<String, CoreError> {
    shift_week_start(week_start, -1)
}

/// Return the Monday `YYYY-MM-DD` immediately following `week_start`.
pub fn next_week_start(week_start: &str) -> Result<String, CoreError> {
    shift_week_start(week_start, 1)
}

/// Shift `week_start`'s Monday by `delta_weeks` (clamped safely to `1900..=9999`).
pub fn shift_week_start(week_start: &str, delta_weeks: i64) -> Result<String, CoreError> {
    let monday = monday_of(parse_iso_date(week_start)?);
    let delta_days = delta_weeks
        .checked_mul(7)
        .ok_or_else(|| CoreError::InvalidDate(week_start.to_string()))?;
    let delta = Duration::try_days(delta_days)
        .ok_or_else(|| CoreError::InvalidDate(week_start.to_string()))?;
    let shifted = monday
        .checked_add_signed(delta)
        .filter(|d| (1900..=9999).contains(&d.year()))
        .ok_or_else(|| CoreError::InvalidDate(week_start.to_string()))?;
    Ok(shifted.format("%Y-%m-%d").to_string())
}

/// Deterministic 64-bit FNV-1a stable ID so two offline devices rolling over the same week
/// converge on identical IDs without duplicating items.
pub fn stable_id(seed: &str) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for b in seed.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("wm-{hash:016x}")
}

pub fn week_id_for(week_start: &str) -> String {
    stable_id(&format!("week:{week_start}"))
}

pub fn carry_id_for(source_block_id: &str, target_week_start: &str) -> String {
    stable_id(&format!("carry:{source_block_id}:{target_week_start}"))
}

/// Compute a lexicographic fractional `sort_key` strictly between optional `before` and `after`.
///
/// shortcut: simple lowercase base-26 midpoint; reindex siblings only if a key ever exceeds 64 chars.
pub fn sort_key_between(before: Option<&str>, after: Option<&str>) -> String {
    let lo = before.unwrap_or("");
    let hi = after.unwrap_or("");
    if lo.is_empty() && hi.is_empty() {
        return "n".to_string();
    }
    if !lo.is_empty() && hi.is_empty() {
        let mut bytes = lo.as_bytes().to_vec();
        if let Some(last) = bytes.last_mut()
            && *last < b'y'
        {
            *last += 1;
            return String::from_utf8(bytes).unwrap_or_else(|_| format!("{lo}n"));
        }
        return format!("{lo}n");
    }
    if lo.is_empty() && !hi.is_empty() {
        let mut bytes = hi.as_bytes().to_vec();
        if let Some(first) = bytes.first_mut()
            && *first > b'b'
        {
            *first -= 1;
            return String::from_utf8(bytes).unwrap_or_else(|_| "a".to_string());
        }
        return format!("a{hi}");
    }

    // Both lo and hi exist: find first differing byte in [b'a'..=b'z'].
    let lb = lo.as_bytes();
    let hb = hi.as_bytes();
    let max_len = lb.len().max(hb.len());
    let mut out = Vec::with_capacity(max_len + 1);
    for i in 0..max_len {
        let l = *lb.get(i).unwrap_or(&b'a');
        let h = *hb.get(i).unwrap_or(&b'z');
        if l == h {
            out.push(l);
            continue;
        }
        if h > l + 1 {
            out.push(l + (h - l) / 2);
            return String::from_utf8(out).unwrap_or_else(|_| format!("{lo}m"));
        }
        out.push(l);
    }
    out.push(b'n');
    String::from_utf8(out).unwrap_or_else(|_| format!("{lo}n"))
}

/// Parse an optional trailing duration token (`2h`, `45m`, `1h30`, `1.5h`) from quick-add text,
/// returning `(cleaned_text, Some(minutes))` when matched.
pub fn extract_trailing_duration(raw: &str) -> (String, Option<i64>) {
    let trimmed = raw.trim();
    let Some((head, tail)) = trimmed.rsplit_once(char::is_whitespace) else {
        return (trimmed.to_string(), None);
    };
    if let Some(mins) = parse_duration_token(tail) {
        let clean = head.trim_end();
        if !clean.is_empty() {
            return (clean.to_string(), Some(mins));
        }
    }
    (trimmed.to_string(), None)
}

pub fn parse_duration_token(token: &str) -> Option<i64> {
    let lower = token.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if let Some((h_str, m_str)) = lower.split_once('h') {
        let hours: f64 = h_str.parse().ok()?;
        if hours < 0.0 || !hours.is_finite() {
            return None;
        }
        let extra_mins: i64 = if m_str.is_empty() {
            0
        } else {
            let m_clean = m_str.strip_suffix('m').unwrap_or(m_str);
            m_clean.parse::<i64>().ok()?
        };
        let total = ((hours * 60.0).round() as i64).checked_add(extra_mins)?;
        return (1..=1440).contains(&total).then_some(total);
    }
    if let Some(m_str) = lower.strip_suffix('m') {
        let mins: i64 = m_str.parse().ok()?;
        return (1..=1440).contains(&mins).then_some(mins);
    }
    None
}
