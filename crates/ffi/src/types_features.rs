use kuro_fetch_core::{
    ActivityEntry, AddRoutineInput, ArchiveWeekSummary, BackupInfo, CalendarEventInput,
    CalendarImportSummary, CloseDayPlan, ExportResult, GoalBalanceRow, ParsedCapture, Routine,
    StaleItem, UndoStatus,
};

use crate::types_core::{FfiBlockKind, FfiDayKey};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCalendarEventInput {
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

impl From<FfiCalendarEventInput> for CalendarEventInput {
    fn from(c: FfiCalendarEventInput) -> Self {
        Self {
            source_prefix: c.source_prefix,
            event_id: c.event_id,
            occurrence_start: c.occurrence_start,
            local_date: c.local_date,
            start_time_label: c.start_time_label,
            title: c.title,
            minutes: c.minutes,
            all_day: c.all_day,
            busy: c.busy,
            cancelled: c.cancelled,
            declined: c.declined,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCalendarImportSummary {
    pub week_start: String,
    pub added: i64,
    pub updated: i64,
    pub restored: i64,
    pub skipped: i64,
    pub removed_stale: i64,
}

impl From<CalendarImportSummary> for FfiCalendarImportSummary {
    fn from(s: CalendarImportSummary) -> Self {
        Self {
            week_start: s.week_start,
            added: s.added,
            updated: s.updated,
            restored: s.restored,
            skipped: s.skipped,
            removed_stale: s.removed_stale,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiExportResult {
    pub path: String,
    pub week_start: String,
    pub preserved_notes: bool,
}

impl From<ExportResult> for FfiExportResult {
    fn from(e: ExportResult) -> Self {
        Self {
            path: e.path,
            week_start: e.week_start,
            preserved_notes: e.preserved_notes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRoutine {
    pub id: String,
    pub text_md: String,
    pub days: Vec<FfiDayKey>,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
    pub updated_at: String,
}

impl From<Routine> for FfiRoutine {
    fn from(r: Routine) -> Self {
        Self {
            id: r.id,
            text_md: r.text_md,
            days: r.days.into_iter().map(Into::into).collect(),
            minutes: r.minutes,
            goal_id: r.goal_id,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAddRoutineInput {
    pub text_md: String,
    pub days: Vec<FfiDayKey>,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
}

impl From<FfiAddRoutineInput> for AddRoutineInput {
    fn from(r: FfiAddRoutineInput) -> Self {
        Self {
            text_md: r.text_md,
            days: r.days.into_iter().map(Into::into).collect(),
            minutes: r.minutes,
            goal_id: r.goal_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiGoalBalanceRow {
    pub goal_id: String,
    pub goal_name: String,
    pub hue: i64,
    pub done_minutes: i64,
    pub open_minutes: i64,
    pub done_count: i64,
    pub open_count: i64,
}

impl From<GoalBalanceRow> for FfiGoalBalanceRow {
    fn from(g: GoalBalanceRow) -> Self {
        Self {
            goal_id: g.goal_id,
            goal_name: g.goal_name,
            hue: g.hue,
            done_minutes: g.done_minutes,
            open_minutes: g.open_minutes,
            done_count: g.done_count,
            open_count: g.open_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiStaleItem {
    pub block_id: String,
    pub week_start: String,
    pub day_key: FfiDayKey,
    pub text_md: String,
    pub carries: i64,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
}

impl From<StaleItem> for FfiStaleItem {
    fn from(s: StaleItem) -> Self {
        Self {
            block_id: s.block_id,
            week_start: s.week_start,
            day_key: s.day_key.into(),
            text_md: s.text_md,
            carries: s.carries,
            minutes: s.minutes,
            goal_id: s.goal_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiArchiveWeekSummary {
    pub week_id: String,
    pub start_date: String,
    pub intention: String,
    pub done_count: i64,
    pub open_count: i64,
    pub planned_minutes: i64,
}

impl From<ArchiveWeekSummary> for FfiArchiveWeekSummary {
    fn from(a: ArchiveWeekSummary) -> Self {
        Self {
            week_id: a.week_id,
            start_date: a.start_date,
            intention: a.intention,
            done_count: a.done_count,
            open_count: a.open_count,
            planned_minutes: a.planned_minutes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCloseDayPlan {
    pub week_start: String,
    pub from_day: FfiDayKey,
    pub to_day: FfiDayKey,
    pub open_block_ids: Vec<String>,
    pub open_titles: Vec<String>,
    pub applied: bool,
}

impl From<CloseDayPlan> for FfiCloseDayPlan {
    fn from(c: CloseDayPlan) -> Self {
        Self {
            week_start: c.week_start,
            from_day: c.from_day.into(),
            to_day: c.to_day.into(),
            open_block_ids: c.open_block_ids,
            open_titles: c.open_titles,
            applied: c.applied,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiUndoStatus {
    pub can_undo: bool,
    pub can_redo: bool,
    pub last_label: Option<String>,
}

impl From<UndoStatus> for FfiUndoStatus {
    fn from(u: UndoStatus) -> Self {
        Self {
            can_undo: u.can_undo,
            can_redo: u.can_redo,
            last_label: u.last_label,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBackupInfo {
    pub path: String,
    pub bytes: i64,
    pub pruned_count: i64,
}

impl From<BackupInfo> for FfiBackupInfo {
    fn from(b: BackupInfo) -> Self {
        Self {
            path: b.path,
            bytes: b.bytes,
            pruned_count: b.pruned_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiParsedCapture {
    pub week_start: String,
    pub day_key: FfiDayKey,
    pub kind: FfiBlockKind,
    pub text_md: String,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
    pub goal_name: Option<String>,
}

impl From<ParsedCapture> for FfiParsedCapture {
    fn from(p: ParsedCapture) -> Self {
        Self {
            week_start: p.week_start,
            day_key: p.day_key.into(),
            kind: p.kind.into(),
            text_md: p.text_md,
            minutes: p.minutes,
            goal_id: p.goal_id,
            goal_name: p.goal_name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiActivityEntry {
    pub seq: i64,
    pub actor: String,
    pub label: String,
    pub summary: String,
    pub block_count: i64,
    pub created_at: String,
    pub undone: bool,
    pub reversible: bool,
}

impl From<ActivityEntry> for FfiActivityEntry {
    fn from(a: ActivityEntry) -> Self {
        Self {
            seq: a.seq,
            actor: a.actor,
            label: a.label,
            summary: a.summary,
            block_count: a.block_count,
            created_at: a.created_at,
            undone: a.undone,
            reversible: a.reversible,
        }
    }
}
