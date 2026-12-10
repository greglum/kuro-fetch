use chrono::{
    DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Utc, Weekday,
};

use crate::model::{CalendarEventInput, CoreError};
use crate::week_math::{monday_of, parse_iso_date};

/// Compact RFC 5545 `VEVENT` `.ics` parser for deterministic unit tests and fallback calendar
/// imports when macOS EventKit is unavailable.
///
/// Supports line unfolding, `UID`, `SUMMARY`, `DTSTART`/`DTEND` (UTC `Z`, local wall-clock, and
/// `TZID` wall-clock), `STATUS`, `TRANSP`, all-attendee `PARTSTAT=DECLINED`, `EXDATE`, and
/// `RRULE` `FREQ=DAILY|WEEKLY` expansion within the target Monday-Sunday week window.
pub fn parse_ics_for_week(
    ics_text: &str,
    week_start: &str,
) -> Result<Vec<CalendarEventInput>, CoreError> {
    let monday = monday_of(parse_iso_date(week_start)?);
    let sunday = monday + Duration::days(6);

    let unfolded = unfold_lines(ics_text);
    let mut out = Vec::new();
    // 0 = outside any VEVENT, 1 = directly inside one, >1 = inside a nested component such as
    // VALARM, whose properties (a declined alarm ATTENDEE, say) must not touch the parent.
    let mut depth = 0_usize;
    let mut current = RawEvent::default();

    for line in unfolded {
        let trimmed = line.trim();
        let Some((lhs, val)) = split_ics_property(trimmed) else {
            continue;
        };
        if lhs.eq_ignore_ascii_case("BEGIN") {
            if depth > 0 {
                depth += 1;
            } else if val.trim().eq_ignore_ascii_case("VEVENT") {
                depth = 1;
                current = RawEvent::default();
            }
            continue;
        }
        if lhs.eq_ignore_ascii_case("END") {
            if depth == 1 {
                emit_event(&current, monday, sunday, &mut out);
            }
            depth = depth.saturating_sub(1);
            continue;
        }
        if depth != 1 {
            continue;
        }
        let (prop, params) = lhs.split_once(';').unwrap_or((lhs, ""));
        match prop.to_ascii_uppercase().as_str() {
            "UID" => current.uid = val.trim().to_string(),
            "SUMMARY" => current.summary = unescape_ics(val.trim()),
            "DTSTART" => {
                current.dtstart = Some(val.trim().to_string());
                current.dtstart_params = params.to_string();
            }
            "DTEND" => {
                current.dtend = Some(val.trim().to_string());
                current.dtend_params = params.to_string();
            }
            "STATUS" => current.cancelled = val.trim().eq_ignore_ascii_case("CANCELLED"),
            "TRANSP" => current.transparent = val.trim().eq_ignore_ascii_case("TRANSPARENT"),
            "RRULE" => current.rrule = Some(val.trim().to_string()),
            "ATTENDEE" => {
                current.attendees += 1;
                if has_param_value(params, "PARTSTAT", "DECLINED") {
                    current.declined_attendees += 1;
                }
            }
            "EXDATE" => current.exdates.extend(
                val.split(',')
                    .filter_map(|v| parse_ics_instant(v.trim(), params))
                    .map(|i| i.local_date()),
            ),
            _ => {}
        }
    }

    Ok(out)
}

#[derive(Default)]
struct RawEvent {
    uid: String,
    summary: String,
    dtstart: Option<String>,
    dtstart_params: String,
    dtend: Option<String>,
    dtend_params: String,
    cancelled: bool,
    transparent: bool,
    // A `.ics` file does not say which attendee is the user, so an event counts as declined
    // only when every listed attendee declined it.
    attendees: usize,
    declined_attendees: usize,
    exdates: Vec<NaiveDate>,
    rrule: Option<String>,
}

fn unfold_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if (line.starts_with(' ') || line.starts_with('\t')) && !lines.is_empty() {
            if let Some(last) = lines.last_mut() {
                last.push_str(&line[1..]);
            }
        } else {
            lines.push(line.to_string());
        }
    }
    lines
}

fn unescape_ics(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some(',') => out.push(','),
            Some(';') => out.push(';'),
            Some('n' | 'N') => out.push(' '),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Split `PROP;PARAMS:VALUE` at the first unquoted `:`.
fn split_ics_property(line: &str) -> Option<(&str, &str)> {
    let mut in_quotes = false;
    for (idx, b) in line.bytes().enumerate() {
        match b {
            b'"' => in_quotes = !in_quotes,
            b':' if !in_quotes => return Some((&line[..idx], &line[idx + 1..])),
            _ => {}
        }
    }
    None
}

/// Check an RFC 5545 `;KEY=VALUE` parameter outside double quotes.
fn has_param_value(params: &str, key: &str, expected: &str) -> bool {
    let mut in_quotes = false;
    let mut start = 0;
    let bytes = params.as_bytes();
    for idx in 0..=bytes.len() {
        let is_delim = idx == bytes.len() || (bytes[idx] == b';' && !in_quotes);
        if !is_delim {
            if bytes[idx] == b'"' {
                in_quotes = !in_quotes;
            }
            continue;
        }
        let part = &params[start..idx];
        start = idx + 1;
        if let Some((k, v)) = part.split_once('=')
            && k.trim().eq_ignore_ascii_case(key)
            && v.trim().trim_matches('"').eq_ignore_ascii_case(expected)
        {
            return true;
        }
    }
    false
}

#[derive(Clone)]
enum ParsedInstant {
    DateOnly(NaiveDate),
    DateTime {
        local: NaiveDateTime,
        utc: Option<DateTime<Utc>>,
    },
}

impl ParsedInstant {
    fn local_date(&self) -> NaiveDate {
        match self {
            ParsedInstant::DateOnly(d) => *d,
            ParsedInstant::DateTime { local, .. } => local.date(),
        }
    }

    /// Latest local moment this instant covers; a bare date covers the whole day.
    fn latest(&self) -> NaiveDateTime {
        match self {
            ParsedInstant::DateOnly(d) => d.and_hms_opt(23, 59, 59).unwrap_or_default(),
            ParsedInstant::DateTime { local, .. } => *local,
        }
    }
}

fn parse_ics_instant(raw: &str, params: &str) -> Option<ParsedInstant> {
    if has_param_value(params, "VALUE", "DATE")
        || (raw.len() == 8 && raw.chars().all(|c| c.is_ascii_digit()))
    {
        return NaiveDate::parse_from_str(raw, "%Y%m%d")
            .ok()
            .map(ParsedInstant::DateOnly);
    }
    if let Some(stripped) = raw.strip_suffix('Z') {
        let naive = NaiveDateTime::parse_from_str(stripped, "%Y%m%dT%H%M%S").ok()?;
        let utc = DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc);
        return Some(ParsedInstant::DateTime {
            local: utc.with_timezone(&Local).naive_local(),
            utc: Some(utc),
        });
    }
    NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M%S")
        .ok()
        .map(|local| ParsedInstant::DateTime { local, utc: None })
}

fn elapsed_minutes(start: &ParsedInstant, end: Option<&ParsedInstant>) -> Option<i64> {
    let end = end?;
    match (start, end) {
        (
            ParsedInstant::DateTime {
                utc: Some(s_utc), ..
            },
            ParsedInstant::DateTime {
                utc: Some(e_utc), ..
            },
        ) if e_utc > s_utc => Some((*e_utc - *s_utc).num_minutes()),
        (ParsedInstant::DateTime { local: s, .. }, ParsedInstant::DateTime { local: e, .. })
            if e > s =>
        {
            Some((*e - *s).num_minutes())
        }
        _ => None,
    }
}

fn emit_event(
    ev: &RawEvent,
    monday: NaiveDate,
    sunday: NaiveDate,
    out: &mut Vec<CalendarEventInput>,
) {
    let Some(raw_start) = ev.dtstart.as_deref() else {
        return;
    };
    let Some(start) = parse_ics_instant(raw_start, &ev.dtstart_params) else {
        return;
    };
    let end = ev
        .dtend
        .as_deref()
        .and_then(|s| parse_ics_instant(s, &ev.dtend_params));

    let uid = if ev.uid.is_empty() {
        format!("{}-{}", ev.summary, raw_start)
    } else {
        ev.uid.clone()
    };

    let start_of_day = match &start {
        ParsedInstant::DateOnly(_) => NaiveTime::MIN,
        ParsedInstant::DateTime { local, .. } => local.time(),
    };
    let mins = elapsed_minutes(&start, end.as_ref());
    let (base_date, start_time, all_day, minutes) = match start {
        ParsedInstant::DateOnly(d) => (d, None, true, None),
        ParsedInstant::DateTime { local: dt, .. } => {
            (dt.date(), Some(dt.format("%H:%M").to_string()), false, mins)
        }
    };

    let occurrence_dates: Vec<NaiveDate> = match ev.rrule.as_deref() {
        Some(rrule) => recurrence_in_week(rrule, base_date, start_of_day, monday, sunday),
        None if base_date >= monday && base_date <= sunday => vec![base_date],
        None => Vec::new(),
    }
    .into_iter()
    .filter(|d| !ev.exdates.contains(d))
    .collect();
    let declined = ev.attendees > 0 && ev.declined_attendees == ev.attendees;

    for date in occurrence_dates {
        let date_str = date.format("%Y-%m-%d").to_string();
        let occ_start = match &start_time {
            Some(t) => format!("{date_str}T{t}"),
            None => date_str.clone(),
        };
        out.push(CalendarEventInput {
            source_prefix: "ics".to_string(),
            event_id: uid.clone(),
            occurrence_start: occ_start,
            local_date: date_str,
            start_time_label: start_time.clone(),
            title: ev.summary.clone(),
            minutes,
            all_day,
            busy: !ev.transparent,
            cancelled: ev.cancelled,
            declined,
        });
    }
}

/// Days to walk from DTSTART when `COUNT` forces a full replay (about 200 years).
const MAX_COUNT_REPLAY_DAYS: i64 = 73_000;

/// `MO`, `1MO`, `-2FR`: an ordinal prefix only matters for monthly rules, so drop it.
fn parse_byday_token(token: &str) -> Option<Weekday> {
    let t = token.trim().trim_start_matches(['+', '-']);
    match t
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim()
        .to_ascii_uppercase()
        .as_str()
    {
        "MO" => Some(Weekday::Mon),
        "TU" => Some(Weekday::Tue),
        "WE" => Some(Weekday::Wed),
        "TH" => Some(Weekday::Thu),
        "FR" => Some(Weekday::Fri),
        "SA" => Some(Weekday::Sat),
        "SU" => Some(Weekday::Sun),
        _ => None,
    }
}

/// Expand `FREQ=DAILY|WEEKLY` rules (with `INTERVAL`, `BYDAY`, `UNTIL`, `COUNT`) into the dates
/// that fall inside `monday..=sunday`. Other frequencies keep only the base occurrence.
/// The caller applies `EXDATE` after `COUNT`, as RFC 5545 specifies.
fn recurrence_in_week(
    rrule: &str,
    base: NaiveDate,
    start_of_day: NaiveTime,
    monday: NaiveDate,
    sunday: NaiveDate,
) -> Vec<NaiveDate> {
    let upper = rrule.to_ascii_uppercase();
    let mut freq = "";
    let mut interval: i64 = 1;
    let mut until: Option<NaiveDateTime> = None;
    let mut count: Option<i64> = None;
    let mut byday: Option<Vec<Weekday>> = None;
    for part in upper.split(';') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        match key {
            "FREQ" => freq = value,
            "INTERVAL" => interval = value.parse().unwrap_or(1).max(1),
            "UNTIL" => until = parse_ics_instant(value, "").map(|i| i.latest()),
            "COUNT" => count = value.parse().ok(),
            "BYDAY" => byday = Some(value.split(',').filter_map(parse_byday_token).collect()),
            _ => {}
        }
    }
    let weekday_ok = |d: NaiveDate, default: Option<Weekday>| match &byday {
        Some(days) => days.contains(&d.weekday()),
        None => default.is_none_or(|w| d.weekday() == w),
    };
    let matches = |d: NaiveDate| -> bool {
        match freq {
            "DAILY" => (d - base).num_days() % interval == 0 && weekday_ok(d, None),
            "WEEKLY" => {
                let weeks = (monday_of(d) - monday_of(base)).num_days() / 7;
                weeks % interval == 0 && weekday_ok(d, Some(base.weekday()))
            }
            _ => d == base,
        }
    };
    // UNTIL is inclusive and compared as an instant against each occurrence's start.
    let within_until = |d: NaiveDate| until.is_none_or(|u| d.and_time(start_of_day) <= u);

    // Without COUNT the rule is arithmetic, so start at the week. With COUNT, replay from DTSTART.
    let first = if count.is_some() {
        base
    } else {
        base.max(monday)
    };
    if first > sunday || (sunday - first).num_days() > MAX_COUNT_REPLAY_DAYS {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen: i64 = 0;
    let mut day = first;
    while day <= sunday && within_until(day) {
        if matches(day) {
            seen += 1;
            if count.is_some_and(|c| seen > c) {
                break;
            }
            if day >= monday {
                out.push(day);
            }
        }
        day += Duration::days(1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_minutes_uses_utc_across_local_clock_jump() {
        let s_utc = DateTime::parse_from_rfc3339("2026-11-01T08:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let e_utc = DateTime::parse_from_rfc3339("2026-11-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let start = ParsedInstant::DateTime {
            local: NaiveDateTime::parse_from_str("20261101T010000", "%Y%m%dT%H%M%S").unwrap(),
            utc: Some(s_utc),
        };
        let end = ParsedInstant::DateTime {
            local: NaiveDateTime::parse_from_str("20261101T020000", "%Y%m%dT%H%M%S").unwrap(),
            utc: Some(e_utc),
        };
        assert_eq!(elapsed_minutes(&start, Some(&end)), Some(120));
    }

    #[test]
    fn unescape_and_value_date_time_params_work_accurately() {
        assert_eq!(
            unescape_ics(r"Path\\name\, team\; \nnext"),
            r"Path\name, team;  next"
        );
        let ics = "\
BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:dt-param\r\n\
SUMMARY:Launch\\nSync\\, v2\\\\1\r\n\
DTSTART;VALUE=DATE-TIME:20300107T090000\r\n\
DTEND;VALUE=DATE-TIME:20300107T094500\r\n\
RRULE:FREQ=DAILY;COUNT=2\r\n\
EXDATE;VALUE=DATE-TIME:20300108T090000\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
        let events = parse_ics_for_week(ics, "2030-01-07").unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].local_date, "2030-01-07");
        assert_eq!(events[0].start_time_label.as_deref(), Some("09:00"));
        assert_eq!(events[0].minutes, Some(45));
        assert_eq!(events[0].title, "Launch Sync, v2\\1");
    }

    #[test]
    fn parses_quoted_colons_in_summary_and_declined_attendee() {
        let ics = "\
BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:quoted-colon\r\n\
SUMMARY;ALTREP=\"https://example.com/agenda\":Architecture Sync\r\n\
DTSTART:20300107T100000\r\n\
DTEND:20300107T103000\r\n\
ATTENDEE;SENT-BY=\"mailto:boss@co.com\";PARTSTAT=\"DECLINED\":mailto:me@co.com\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
        let events = parse_ics_for_week(ics, "2030-01-07").unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title, "Architecture Sync");
        assert!(events[0].declined);
    }
}
