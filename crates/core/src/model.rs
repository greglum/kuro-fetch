use serde::{Deserialize, Serialize};
use thiserror::Error;

/// UniFFI-safe flat error enum for all `kuro-fetch-core` operations.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid date '{0}': expected YYYY-MM-DD")]
    InvalidDate(String),
    #[error("invalid day key '{0}'")]
    InvalidDayKey(String),
    #[error("invalid block kind '{0}'")]
    InvalidBlockKind(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("database error: {0}")]
    Database(String),
    #[error("io error: {0}")]
    Io(String),
}

impl From<rusqlite::Error> for CoreError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Database(value.to_string())
    }
}

impl From<std::io::Error> for CoreError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DayKey {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Weekend,
    Notes,
}

impl DayKey {
    pub const ALL: [DayKey; 7] = [
        DayKey::Mon,
        DayKey::Tue,
        DayKey::Wed,
        DayKey::Thu,
        DayKey::Fri,
        DayKey::Weekend,
        DayKey::Notes,
    ];

    pub const WEEKDAYS: [DayKey; 5] = [
        DayKey::Mon,
        DayKey::Tue,
        DayKey::Wed,
        DayKey::Thu,
        DayKey::Fri,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            DayKey::Mon => "mon",
            DayKey::Tue => "tue",
            DayKey::Wed => "wed",
            DayKey::Thu => "thu",
            DayKey::Fri => "fri",
            DayKey::Weekend => "weekend",
            DayKey::Notes => "notes",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "mon" | "monday" => Ok(DayKey::Mon),
            "tue" | "tuesday" => Ok(DayKey::Tue),
            "wed" | "wednesday" => Ok(DayKey::Wed),
            "thu" | "thursday" => Ok(DayKey::Thu),
            "fri" | "friday" => Ok(DayKey::Fri),
            "weekend" | "sat" | "sun" | "saturday" | "sunday" => Ok(DayKey::Weekend),
            "notes" | "inbox" => Ok(DayKey::Notes),
            other => Err(CoreError::InvalidDayKey(other.to_string())),
        }
    }

    pub fn is_weekday(self) -> bool {
        matches!(
            self,
            DayKey::Mon | DayKey::Tue | DayKey::Wed | DayKey::Thu | DayKey::Fri
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockKind {
    Todo,
    Text,
    Event,
}

impl BlockKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BlockKind::Todo => "todo",
            BlockKind::Text => "text",
            BlockKind::Event => "event",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "todo" => Ok(BlockKind::Todo),
            "text" => Ok(BlockKind::Text),
            "event" => Ok(BlockKind::Event),
            other => Err(CoreError::InvalidBlockKind(other.to_string())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub id: String,
    pub week_id: String,
    pub day_key: DayKey,
    pub kind: BlockKind,
    pub text_md: String,
    pub done: bool,
    pub minutes: Option<i64>,
    pub carries: i64,
    pub goal_id: Option<String>,
    pub sort_key: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: String,
    pub name: String,
    pub hue: i64,
    pub archived: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub theme: String,
    pub density: String,
    pub surface: String,
    pub day_hours: i64,
    pub capture_shortcut: String,
    pub obsidian_dir: Option<String>,
    pub obsidian_export_subdir: String,
    pub ai_provider: Option<String>,
    pub ai_model: Option<String>,
    pub ai_ollama_url: Option<String>,
    pub calendar_auto_sync: bool,
    pub hide_meeting_times: bool,
    pub sound_effects: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettingsInput {
    pub theme: Option<String>,
    pub density: Option<String>,
    pub surface: Option<String>,
    pub day_hours: Option<i64>,
    pub capture_shortcut: Option<String>,
    pub obsidian_dir: Option<String>,
    pub obsidian_export_subdir: Option<String>,
    pub ai_provider: Option<String>,
    pub ai_model: Option<String>,
    pub ai_ollama_url: Option<String>,
    pub calendar_auto_sync: Option<bool>,
    pub hide_meeting_times: Option<bool>,
    pub sound_effects: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayBucket {
    pub day_key: DayKey,
    pub blocks: Vec<Block>,
    pub planned_minutes: i64,
    pub open_todos: i64,
    pub done_todos: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeekView {
    pub id: String,
    pub start_date: String,
    pub intention: String,
    pub reflection_md: String,
    pub reviewed: bool,
    pub days: Vec<DayBucket>,
    pub goals: Vec<Goal>,
    pub settings: Settings,
    pub total_open: i64,
    pub total_done: i64,
    pub total_planned_minutes: i64,
    pub week_capacity_minutes: i64,
    pub data_version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddBlockInput {
    pub week_start: String,
    pub day_key: DayKey,
    pub kind: BlockKind,
    pub text_md: String,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
}

/// Guarded placement of one block: the move applies only while the block still sits in
/// `(expected_week_id, expected_day_key)`. `target_week_start` accepts a week date or
/// `"icebox"` / `"backlog"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceBlockInput {
    pub block_id: String,
    pub expected_week_id: String,
    pub expected_day_key: DayKey,
    pub target_week_start: String,
    pub target_day: DayKey,
    pub before_block_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RolloverSummary {
    pub from_week_start: String,
    pub to_week_start: String,
    pub carried_count: i64,
    pub skipped_existing: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub block_id: String,
    pub week_start: String,
    pub day_key: DayKey,
    pub kind: BlockKind,
    pub text_md: String,
    pub done: bool,
    pub goal_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEventInput {
    pub source_prefix: String,
    pub event_id: String,
    pub occurrence_start: String,
    pub local_date: String,
    pub start_time_label: Option<String>,
    pub title: String,
    pub minutes: Option<i64>,
    pub all_day: bool,
    pub busy: bool,
    pub cancelled: bool,
    pub declined: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarImportSummary {
    pub week_start: String,
    pub added: i64,
    pub updated: i64,
    pub restored: i64,
    pub skipped: i64,
    pub removed_stale: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
    pub week_start: String,
    pub preserved_notes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub id: String,
    pub text_md: String,
    pub days: Vec<DayKey>,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRoutineInput {
    pub text_md: String,
    pub days: Vec<DayKey>,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRoutineInput {
    pub id: String,
    pub text_md: String,
    pub days: Vec<DayKey>,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalBalanceRow {
    pub goal_id: String,
    pub goal_name: String,
    pub hue: i64,
    pub done_minutes: i64,
    pub open_minutes: i64,
    pub done_count: i64,
    pub open_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StaleItem {
    pub block_id: String,
    pub week_start: String,
    pub day_key: DayKey,
    pub text_md: String,
    pub carries: i64,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveWeekSummary {
    pub week_id: String,
    pub start_date: String,
    pub intention: String,
    pub done_count: i64,
    pub open_count: i64,
    pub planned_minutes: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseDayPlan {
    pub week_start: String,
    pub from_day: DayKey,
    pub to_day: DayKey,
    pub open_block_ids: Vec<String>,
    pub open_titles: Vec<String>,
    pub applied: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbackTaskInput {
    pub id: String,
    pub name: String,
    pub estimate_hours: i64,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTask {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub estimate_hours: i64,
    pub working_days_used: i64,
    pub late: bool,
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbackPlan {
    pub anchor_date: String,
    pub mode: String,
    pub finish_date: String,
    pub tasks: Vec<ScheduledTask>,
    pub late_tasks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoStatus {
    pub can_undo: bool,
    pub can_redo: bool,
    pub last_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub path: String,
    pub bytes: i64,
    pub pruned_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub path: String,
    pub filename: String,
    pub bytes: i64,
    pub modified_at: String,
}
