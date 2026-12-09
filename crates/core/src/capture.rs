use chrono::{Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::{AddBlockInput, Block, BlockKind, CoreError, DayKey, Goal};
use crate::week_math::{
    day_for_date, extract_trailing_duration, monday_of, next_week_start, normalize_week_start,
};
use crate::{Store, goals, ops};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedCapture {
    pub week_start: String,
    pub day_key: DayKey,
    pub kind: BlockKind,
    pub text_md: String,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
    pub goal_name: Option<String>,
}

enum CaptureDay {
    Date(NaiveDate),
    Reference(DayKey),
    Next(DayKey),
}

fn strip_kind(text: &str) -> (BlockKind, &str) {
    for (prefix, kind) in [("event:", BlockKind::Event), ("note:", BlockKind::Text)] {
        if text
            .get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        {
            return (kind, text[prefix.len()..].trim_start());
        }
    }
    for (prefix, kind) in [
        ("@", BlockKind::Event),
        ("·", BlockKind::Text),
        ("-", BlockKind::Todo),
        ("[]", BlockKind::Todo),
    ] {
        if let Some(rest) = text
            .strip_prefix(prefix)
            .filter(|rest| rest.starts_with(char::is_whitespace))
        {
            return (kind, rest.trim_start());
        }
    }
    (BlockKind::Todo, text)
}

fn parse_day(word: &str, today: NaiveDate) -> Option<CaptureDay> {
    if word.eq_ignore_ascii_case("today") {
        Some(CaptureDay::Date(today))
    } else if word.eq_ignore_ascii_case("tomorrow") || word.eq_ignore_ascii_case("tmr") {
        Some(CaptureDay::Date(today + Duration::days(1)))
    } else {
        DayKey::parse(word).ok().map(CaptureDay::Reference)
    }
}

fn parse_next(word: &str) -> Option<CaptureDay> {
    DayKey::parse(word)
        .ok()
        .filter(|day| *day != DayKey::Notes)
        .map(CaptureDay::Next)
}

fn leading_day(text: &str, today: NaiveDate) -> Option<(CaptureDay, &str)> {
    let (first, rest) = text.split_once(char::is_whitespace)?;
    let rest = rest.trim_start();
    if first.eq_ignore_ascii_case("next") {
        let (weekday, tail) = rest.split_once(char::is_whitespace)?;
        return Some((parse_next(weekday)?, tail.trim_start()));
    }
    Some((parse_day(first, today)?, rest))
}

fn trailing_day(text: &str, today: NaiveDate) -> Option<(CaptureDay, &str)> {
    let (head, last) = text.rsplit_once(char::is_whitespace)?;
    let head = head.trim_end();
    if let Some((rest, word)) = head.rsplit_once(char::is_whitespace)
        && word.eq_ignore_ascii_case("next")
    {
        return Some((parse_next(last)?, rest.trim_end()));
    }
    if head.eq_ignore_ascii_case("next") {
        return None;
    }
    Some((parse_day(last, today)?, head))
}

fn goal_key(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn match_goal<'a>(tag: &str, goals: &'a [Goal]) -> Option<&'a Goal> {
    let key = goal_key(tag);
    if key.is_empty() {
        return None;
    }
    let active = || goals.iter().filter(|goal| !goal.archived);
    let tag = tag.to_lowercase();
    let mut named = active().filter(|goal| goal.name.to_lowercase() == tag);
    if let Some(goal) = named.next() {
        // Two active goals with the same name are ambiguous, so the tag stays literal.
        return named.next().is_none().then_some(goal);
    }
    if key.chars().all(char::is_numeric) {
        return None;
    }
    let mut prefix = None;
    let mut prefix_count = 0;
    let mut exact = None;
    for goal in active() {
        let candidate = goal_key(&goal.name);
        if candidate == key {
            if exact.is_some() {
                return None;
            }
            exact = Some(goal);
        } else if candidate.starts_with(&key) {
            prefix = Some(goal);
            prefix_count += 1;
        }
    }
    exact.or(prefix.filter(|_| prefix_count == 1))
}

fn strip_goal<'a>(text: &str, goals: &'a [Goal]) -> (String, Option<&'a Goal>) {
    for (start, _) in text.match_indices('#') {
        let head = &text[..start];
        if (head.is_empty() || head.ends_with(char::is_whitespace))
            && let Some(tag) = text[start + 1..].split(char::is_whitespace).next()
            && let Some(goal) = match_goal(tag, goals)
        {
            let head = head.trim_end();
            let tail = &text[start + 1 + tag.len()..];
            let cleaned = format!("{head}{tail}");
            return (cleaned.trim().to_string(), Some(goal));
        }
    }
    (text.to_string(), None)
}

pub fn parse_capture_at(
    raw: &str,
    reference_week_start: &str,
    default_day: DayKey,
    today: NaiveDate,
    active_goals: &[Goal],
) -> Result<ParsedCapture, CoreError> {
    let reference = normalize_week_start(reference_week_start)?;
    let (kind, text) = strip_kind(raw.trim());
    let (day, text) = match leading_day(text, today) {
        Some((day, rest)) => (Some(day), rest),
        None => (None, text),
    };
    let (text, goal) = strip_goal(text, active_goals);
    let (mut text_md, mut minutes) = extract_trailing_duration(&text);
    let resolved_day = if day.is_none() {
        if let Some((trailing, rest)) = trailing_day(&text_md, today) {
            if minutes.is_none() {
                (text_md, minutes) = extract_trailing_duration(rest);
            } else {
                text_md = rest.to_string();
            }
            Some(trailing)
        } else {
            None
        }
    } else {
        day
    };
    if text_md.is_empty() {
        return Err(CoreError::Validation("block text cannot be empty".into()));
    }
    let (week_start, day_key) = match resolved_day {
        Some(CaptureDay::Date(date)) => (
            monday_of(date).format("%Y-%m-%d").to_string(),
            day_for_date(date),
        ),
        Some(CaptureDay::Next(day)) => (next_week_start(&reference)?, day),
        Some(CaptureDay::Reference(day)) => (reference, day),
        None => (reference, default_day),
    };
    Ok(ParsedCapture {
        week_start,
        day_key,
        kind,
        text_md,
        minutes,
        goal_id: goal.map(|goal| goal.id.clone()),
        goal_name: goal.map(|goal| goal.name.clone()),
    })
}

impl Store {
    pub fn preview_quick_capture(
        &self,
        raw: &str,
        reference_week_start: &str,
        default_day: DayKey,
    ) -> Result<ParsedCapture, CoreError> {
        let active_goals = goals::list_active_goals(&self.conn)?;
        parse_capture_at(
            raw,
            reference_week_start,
            default_day,
            Local::now().date_naive(),
            &active_goals,
        )
    }

    pub fn quick_capture(
        &mut self,
        raw: &str,
        reference_week_start: &str,
        default_day: DayKey,
    ) -> Result<Block, CoreError> {
        let parsed = self.preview_quick_capture(raw, reference_week_start, default_day)?;
        ops::add_block(
            &mut self.conn,
            AddBlockInput {
                week_start: parsed.week_start,
                day_key: parsed.day_key,
                kind: parsed.kind,
                text_md: parsed.text_md,
                minutes: parsed.minutes,
                goal_id: parsed.goal_id,
            },
            &self.actor,
        )
    }
}
