use std::path::Path;

use crate::KuroEngine;
use crate::types_core::{FfiBlock, FfiGoal, FfiRolloverSummary, FfiWeekView, KuroFfiError};
use crate::types_extra::{
    FfiBackupEntry, FfiBulkBlockAction, FfiBulkBlockResult, FfiPlaceBlockInput,
    FfiPrepMeetingsPlan, FfiUpdateRoutineInput,
};
use crate::types_features::{FfiBackupInfo, FfiRoutine};

#[uniffi::export]
impl KuroEngine {
    pub fn count_unrolled_previous_todos(
        &self,
        target_week_start: String,
    ) -> Result<i64, KuroFfiError> {
        self.runtime
            .with_store(|s| s.count_unrolled_previous_todos(&target_week_start))
            .map_err(Into::into)
    }

    pub fn start_next_week(
        &self,
        current_week_start: String,
    ) -> Result<FfiRolloverSummary, KuroFfiError> {
        self.runtime
            .with_store_mut(|s| s.start_next_week(&current_week_start))
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn mark_week_reviewed(
        &self,
        week_start: String,
        reviewed: bool,
    ) -> Result<bool, KuroFfiError> {
        self.runtime
            .with_store_mut(|s| s.mark_week_reviewed(&week_start, reviewed))
            .map_err(Into::into)
    }

    pub fn set_week_reflection(
        &self,
        week_start: String,
        reflection_md: String,
    ) -> Result<String, KuroFfiError> {
        self.runtime
            .with_store_mut(|s| s.set_week_reflection(&week_start, &reflection_md))
            .map_err(Into::into)
    }

    /// Read-only: never creates the week row or seeds routines. `None` when the week is absent.
    pub fn peek_week(&self, week_start: String) -> Result<Option<FfiWeekView>, KuroFfiError> {
        self.runtime
            .with_store(|s| s.peek_week(&week_start))
            .map(|v| v.map(Into::into))
            .map_err(Into::into)
    }

    /// Guarded move; stale state fails with a Validation error whose message starts `conflict:`.
    pub fn place_block(&self, input: FfiPlaceBlockInput) -> Result<FfiBlock, KuroFfiError> {
        self.runtime
            .with_store_mut(|s| s.place_block(input.into()))
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn list_all_goals(&self) -> Result<Vec<FfiGoal>, KuroFfiError> {
        self.runtime
            .with_store(|s| s.list_all_goals())
            .map(|v| v.into_iter().map(Into::into).collect())
            .map_err(Into::into)
    }

    pub fn update_goal(
        &self,
        goal_id: String,
        name: Option<String>,
        hue: Option<i64>,
        archived: Option<bool>,
    ) -> Result<FfiGoal, KuroFfiError> {
        self.runtime
            .with_store_mut(|s| s.update_goal(&goal_id, name.as_deref(), hue, archived))
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn update_routine(&self, input: FfiUpdateRoutineInput) -> Result<FfiRoutine, KuroFfiError> {
        self.runtime
            .with_store_mut(|s| s.update_routine(input.into()))
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn list_backups(&self) -> Result<Vec<FfiBackupEntry>, KuroFfiError> {
        self.runtime
            .list_backups()
            .map(|v| v.into_iter().map(Into::into).collect())
            .map_err(Into::into)
    }

    pub fn restore_sqlite_backup(
        &self,
        source_path: String,
    ) -> Result<FfiBackupInfo, KuroFfiError> {
        self.runtime
            .restore_sqlite_backup(Path::new(&source_path))
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn restore_json_snapshot_from(
        &self,
        source_path: String,
    ) -> Result<FfiBackupInfo, KuroFfiError> {
        self.runtime
            .restore_json_snapshot_from(Path::new(&source_path))
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn prep_meetings(
        &self,
        week_start: String,
        event_block_ids: Option<Vec<String>>,
        apply: bool,
    ) -> Result<FfiPrepMeetingsPlan, KuroFfiError> {
        self.runtime
            .with_store_mut(|s| s.prep_meetings(&week_start, event_block_ids.as_deref(), apply))
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn bulk_update_blocks(
        &self,
        block_ids: Vec<String>,
        action: FfiBulkBlockAction,
    ) -> Result<FfiBulkBlockResult, KuroFfiError> {
        self.runtime
            .with_store_mut(|s| s.bulk_update_blocks(&block_ids, action.into()))
            .map(Into::into)
            .map_err(Into::into)
    }
}
