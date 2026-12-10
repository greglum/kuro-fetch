use kuro_fetch_core::{
    BackupEntry, BulkBlockAction, BulkBlockResult, PlaceBlockInput, PrepMeetingItem,
    PrepMeetingsPlan, UpdateRoutineInput,
};

use crate::types_core::FfiDayKey;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiUpdateRoutineInput {
    pub id: String,
    pub text_md: String,
    pub days: Vec<FfiDayKey>,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
}

impl From<FfiUpdateRoutineInput> for UpdateRoutineInput {
    fn from(r: FfiUpdateRoutineInput) -> Self {
        Self {
            id: r.id,
            text_md: r.text_md,
            days: r.days.into_iter().map(Into::into).collect(),
            minutes: r.minutes,
            goal_id: r.goal_id,
        }
    }
}

/// Guarded placement: applies only while the block is still in
/// `(expected_week_id, expected_day_key)`. `target_week_start` also accepts `"icebox"`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPlaceBlockInput {
    pub block_id: String,
    pub expected_week_id: String,
    pub expected_day_key: FfiDayKey,
    pub target_week_start: String,
    pub target_day: FfiDayKey,
    pub before_block_id: Option<String>,
}

impl From<FfiPlaceBlockInput> for PlaceBlockInput {
    fn from(p: FfiPlaceBlockInput) -> Self {
        Self {
            block_id: p.block_id,
            expected_week_id: p.expected_week_id,
            expected_day_key: p.expected_day_key.into(),
            target_week_start: p.target_week_start,
            target_day: p.target_day.into(),
            before_block_id: p.before_block_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBackupEntry {
    pub path: String,
    pub filename: String,
    pub bytes: i64,
    pub modified_at: String,
}

impl From<BackupEntry> for FfiBackupEntry {
    fn from(b: BackupEntry) -> Self {
        Self {
            path: b.path,
            filename: b.filename,
            bytes: b.bytes,
            modified_at: b.modified_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrepMeetingItem {
    pub event_block_id: String,
    pub event_title: String,
    pub day_key: FfiDayKey,
    pub suggested_prep_day: FfiDayKey,
    pub suggested_text: String,
    pub suggested_minutes: i64,
    pub already_has_prep: bool,
}

impl From<PrepMeetingItem> for FfiPrepMeetingItem {
    fn from(p: PrepMeetingItem) -> Self {
        Self {
            event_block_id: p.event_block_id,
            event_title: p.event_title,
            day_key: p.day_key.into(),
            suggested_prep_day: p.suggested_prep_day.into(),
            suggested_text: p.suggested_text,
            suggested_minutes: p.suggested_minutes,
            already_has_prep: p.already_has_prep,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrepMeetingsPlan {
    pub week_start: String,
    pub items: Vec<FfiPrepMeetingItem>,
    pub created_block_ids: Vec<String>,
    pub applied: bool,
}

impl From<PrepMeetingsPlan> for FfiPrepMeetingsPlan {
    fn from(p: PrepMeetingsPlan) -> Self {
        Self {
            week_start: p.week_start,
            items: p.items.into_iter().map(Into::into).collect(),
            created_block_ids: p.created_block_ids,
            applied: p.applied,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiBulkBlockAction {
    MoveToDay { day_key: FfiDayKey },
    MoveToBacklog,
    SetDone { done: bool },
    SetGoal { goal_id: Option<String> },
    Delete,
}

impl From<FfiBulkBlockAction> for BulkBlockAction {
    fn from(a: FfiBulkBlockAction) -> Self {
        match a {
            FfiBulkBlockAction::MoveToDay { day_key } => Self::MoveToDay {
                day_key: day_key.into(),
            },
            FfiBulkBlockAction::MoveToBacklog => Self::MoveToBacklog,
            FfiBulkBlockAction::SetDone { done } => Self::SetDone { done },
            FfiBulkBlockAction::SetGoal { goal_id } => Self::SetGoal { goal_id },
            FfiBulkBlockAction::Delete => Self::Delete,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBulkBlockResult {
    pub updated_count: i64,
    pub skipped_count: i64,
    pub undo_label: String,
}

impl From<BulkBlockResult> for FfiBulkBlockResult {
    fn from(r: BulkBlockResult) -> Self {
        Self {
            updated_count: r.updated_count,
            skipped_count: r.skipped_count,
            undo_label: r.undo_label,
        }
    }
}
