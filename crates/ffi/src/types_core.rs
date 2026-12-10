use kuro_fetch_core::{
    AddBlockInput, Block, BlockKind, CoreError, DayBucket, DayKey, Goal, RolloverSummary,
    SearchHit, Settings, UpdateSettingsInput, WeekView,
};
use kuro_fetch_runtime::RuntimeError;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error, uniffi::Error)]
pub enum KuroFfiError {
    #[error("{message}")]
    InvalidDate { message: String },
    #[error("{message}")]
    InvalidDayKey { message: String },
    #[error("{message}")]
    InvalidBlockKind { message: String },
    #[error("{message}")]
    NotFound { message: String },
    #[error("{message}")]
    Validation { message: String },
    #[error("{message}")]
    Database { message: String },
    #[error("{message}")]
    Io { message: String },
    #[error("Cancelled AI plan request")]
    Cancelled,
    #[error("{message}")]
    Timeout { message: String },
    #[error("{message}")]
    Provider { message: String },
    #[error("{message}")]
    Internal { message: String },
}

impl From<CoreError> for KuroFfiError {
    fn from(err: CoreError) -> Self {
        let message = err.to_string();
        match err {
            CoreError::InvalidDate(_) => Self::InvalidDate { message },
            CoreError::InvalidDayKey(_) => Self::InvalidDayKey { message },
            CoreError::InvalidBlockKind(_) => Self::InvalidBlockKind { message },
            CoreError::NotFound(_) => Self::NotFound { message },
            CoreError::Validation(_) => Self::Validation { message },
            CoreError::Database(_) => Self::Database { message },
            CoreError::Io(_) => Self::Io { message },
        }
    }
}

impl From<RuntimeError> for KuroFfiError {
    fn from(err: RuntimeError) -> Self {
        match err {
            RuntimeError::Core(c) => Self::from(c),
            RuntimeError::Cancelled => Self::Cancelled,
            RuntimeError::Timeout(message) => Self::Timeout { message },
            RuntimeError::Provider(message) => Self::Provider { message },
            RuntimeError::Validation(message) => Self::Validation { message },
            RuntimeError::Io(message) => Self::Io { message },
            RuntimeError::Poisoned(message) => Self::Internal { message },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FfiDayKey {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Weekend,
    Notes,
}

impl From<DayKey> for FfiDayKey {
    fn from(value: DayKey) -> Self {
        match value {
            DayKey::Mon => Self::Mon,
            DayKey::Tue => Self::Tue,
            DayKey::Wed => Self::Wed,
            DayKey::Thu => Self::Thu,
            DayKey::Fri => Self::Fri,
            DayKey::Weekend => Self::Weekend,
            DayKey::Notes => Self::Notes,
        }
    }
}

impl From<FfiDayKey> for DayKey {
    fn from(value: FfiDayKey) -> Self {
        match value {
            FfiDayKey::Mon => Self::Mon,
            FfiDayKey::Tue => Self::Tue,
            FfiDayKey::Wed => Self::Wed,
            FfiDayKey::Thu => Self::Thu,
            FfiDayKey::Fri => Self::Fri,
            FfiDayKey::Weekend => Self::Weekend,
            FfiDayKey::Notes => Self::Notes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiBlockKind {
    Todo,
    Text,
    Event,
}

impl From<BlockKind> for FfiBlockKind {
    fn from(value: BlockKind) -> Self {
        match value {
            BlockKind::Todo => Self::Todo,
            BlockKind::Text => Self::Text,
            BlockKind::Event => Self::Event,
        }
    }
}

impl From<FfiBlockKind> for BlockKind {
    fn from(value: FfiBlockKind) -> Self {
        match value {
            FfiBlockKind::Todo => Self::Todo,
            FfiBlockKind::Text => Self::Text,
            FfiBlockKind::Event => Self::Event,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBlock {
    pub id: String,
    pub week_id: String,
    pub day_key: FfiDayKey,
    pub kind: FfiBlockKind,
    pub text_md: String,
    pub done: bool,
    pub minutes: Option<i64>,
    pub carries: i64,
    pub goal_id: Option<String>,
    pub sort_key: String,
    pub updated_at: String,
}

impl From<Block> for FfiBlock {
    fn from(b: Block) -> Self {
        Self {
            id: b.id,
            week_id: b.week_id,
            day_key: b.day_key.into(),
            kind: b.kind.into(),
            text_md: b.text_md,
            done: b.done,
            minutes: b.minutes,
            carries: b.carries,
            goal_id: b.goal_id,
            sort_key: b.sort_key,
            updated_at: b.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiGoal {
    pub id: String,
    pub name: String,
    pub hue: i64,
    pub archived: bool,
    pub updated_at: String,
}

impl From<Goal> for FfiGoal {
    fn from(g: Goal) -> Self {
        Self {
            id: g.id,
            name: g.name,
            hue: g.hue,
            archived: g.archived,
            updated_at: g.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSettings {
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

impl From<Settings> for FfiSettings {
    fn from(s: Settings) -> Self {
        Self {
            theme: s.theme,
            density: s.density,
            surface: s.surface,
            day_hours: s.day_hours,
            capture_shortcut: s.capture_shortcut,
            obsidian_dir: s.obsidian_dir,
            obsidian_export_subdir: s.obsidian_export_subdir,
            ai_provider: s.ai_provider,
            ai_model: s.ai_model,
            ai_ollama_url: s.ai_ollama_url,
            calendar_auto_sync: s.calendar_auto_sync,
            hide_meeting_times: s.hide_meeting_times,
            sound_effects: s.sound_effects,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct FfiUpdateSettingsInput {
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

impl From<FfiUpdateSettingsInput> for UpdateSettingsInput {
    fn from(u: FfiUpdateSettingsInput) -> Self {
        Self {
            theme: u.theme,
            density: u.density,
            surface: u.surface,
            day_hours: u.day_hours,
            capture_shortcut: u.capture_shortcut,
            obsidian_dir: u.obsidian_dir,
            obsidian_export_subdir: u.obsidian_export_subdir,
            ai_provider: u.ai_provider,
            ai_model: u.ai_model,
            ai_ollama_url: u.ai_ollama_url,
            calendar_auto_sync: u.calendar_auto_sync,
            hide_meeting_times: u.hide_meeting_times,
            sound_effects: u.sound_effects,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDayBucket {
    pub day_key: FfiDayKey,
    pub blocks: Vec<FfiBlock>,
    pub planned_minutes: i64,
    pub open_todos: i64,
    pub done_todos: i64,
}

impl From<DayBucket> for FfiDayBucket {
    fn from(d: DayBucket) -> Self {
        Self {
            day_key: d.day_key.into(),
            blocks: d.blocks.into_iter().map(Into::into).collect(),
            planned_minutes: d.planned_minutes,
            open_todos: d.open_todos,
            done_todos: d.done_todos,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiWeekView {
    pub id: String,
    pub start_date: String,
    pub intention: String,
    pub reflection_md: String,
    pub reviewed: bool,
    pub days: Vec<FfiDayBucket>,
    pub goals: Vec<FfiGoal>,
    pub settings: FfiSettings,
    pub total_open: i64,
    pub total_done: i64,
    pub total_planned_minutes: i64,
    pub week_capacity_minutes: i64,
    pub data_version: i64,
}

impl From<WeekView> for FfiWeekView {
    fn from(w: WeekView) -> Self {
        Self {
            id: w.id,
            start_date: w.start_date,
            intention: w.intention,
            reflection_md: w.reflection_md,
            reviewed: w.reviewed,
            days: w.days.into_iter().map(Into::into).collect(),
            goals: w.goals.into_iter().map(Into::into).collect(),
            settings: w.settings.into(),
            total_open: w.total_open,
            total_done: w.total_done,
            total_planned_minutes: w.total_planned_minutes,
            week_capacity_minutes: w.week_capacity_minutes,
            data_version: w.data_version,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAddBlockInput {
    pub week_start: String,
    pub day_key: FfiDayKey,
    pub kind: FfiBlockKind,
    pub text_md: String,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
}

impl From<FfiAddBlockInput> for AddBlockInput {
    fn from(a: FfiAddBlockInput) -> Self {
        Self {
            week_start: a.week_start,
            day_key: a.day_key.into(),
            kind: a.kind.into(),
            text_md: a.text_md,
            minutes: a.minutes,
            goal_id: a.goal_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRolloverSummary {
    pub from_week_start: String,
    pub to_week_start: String,
    pub carried_count: i64,
    pub skipped_existing: i64,
}

impl From<RolloverSummary> for FfiRolloverSummary {
    fn from(r: RolloverSummary) -> Self {
        Self {
            from_week_start: r.from_week_start,
            to_week_start: r.to_week_start,
            carried_count: r.carried_count,
            skipped_existing: r.skipped_existing,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSearchHit {
    pub block_id: String,
    pub week_start: String,
    pub day_key: FfiDayKey,
    pub kind: FfiBlockKind,
    pub text_md: String,
    pub done: bool,
    pub goal_id: Option<String>,
}

impl From<SearchHit> for FfiSearchHit {
    fn from(h: SearchHit) -> Self {
        Self {
            block_id: h.block_id,
            week_start: h.week_start,
            day_key: h.day_key.into(),
            kind: h.kind.into(),
            text_md: h.text_md,
            done: h.done,
            goal_id: h.goal_id,
        }
    }
}
