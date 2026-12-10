use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::icebox::{ICEBOX_WEEK_ID, ensure_icebox_week_tx};
use crate::model::{CoreError, DayKey};
use crate::ops::{last_sort_key, merge_field_clocks, remove_fts, upsert_fts};
use crate::undo::{capture_block_snapshot, record_block_batch_tx};
use crate::week_math::{next_hlc_after, sort_key_between};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum BulkBlockAction {
    MoveToDay { day_key: DayKey },
    MoveToBacklog,
    SetDone { done: bool },
    SetGoal { goal_id: Option<String> },
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkBlockResult {
    pub updated_count: i64,
    pub skipped_count: i64,
    pub undo_label: String,
}

fn bulk_action_label(action: &BulkBlockAction) -> String {
    match action {
        BulkBlockAction::MoveToDay { .. } => "Bulk move items".to_string(),
        BulkBlockAction::MoveToBacklog => "Bulk move to backlog".to_string(),
        BulkBlockAction::SetDone { done: true } => "Bulk complete items".to_string(),
        BulkBlockAction::SetDone { done: false } => "Bulk reopen items".to_string(),
        BulkBlockAction::SetGoal { .. } => "Bulk assign goal".to_string(),
        BulkBlockAction::Delete => "Bulk delete items".to_string(),
    }
}

/// Apply one action across multiple active blocks inside a single `BEGIN IMMEDIATE` transaction
/// and record one composite entry in `undo_log`.
pub fn bulk_update_blocks(
    conn: &mut Connection,
    block_ids: &[String],
    action: BulkBlockAction,
    actor: &str,
) -> Result<BulkBlockResult, CoreError> {
    let undo_label = bulk_action_label(&action);
    if block_ids.is_empty() {
        return Ok(BulkBlockResult {
            updated_count: 0,
            skipped_count: 0,
            undo_label,
        });
    }

    let mut unique_ids = Vec::with_capacity(block_ids.len());
    let mut seen = HashSet::new();
    for raw in block_ids {
        let trimmed = raw.trim();
        if trimmed.is_empty() || !seen.insert(trimmed.to_string()) {
            continue;
        }
        unique_ids.push(trimmed.to_string());
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

    if let BulkBlockAction::SetGoal {
        goal_id: Some(ref gid),
    } = action
    {
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM goals WHERE id = ?1 AND deleted_at IS NULL",
                params![gid],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(CoreError::NotFound(format!("goal {gid}")));
        }
    }

    if matches!(action, BulkBlockAction::MoveToBacklog) {
        ensure_icebox_week_tx(&tx)?;
    }

    let mut before_snaps = Vec::with_capacity(unique_ids.len());
    let mut after_snaps = Vec::with_capacity(unique_ids.len());
    let mut skipped_count = 0_i64;

    for block_id in &unique_ids {
        let before = match capture_block_snapshot(&tx, block_id) {
            Ok(s) if s.deleted_at.is_none() => s,
            Ok(_) | Err(CoreError::NotFound(_)) => {
                skipped_count += 1;
                continue;
            }
            Err(e) => return Err(e),
        };

        let hlc = next_hlc_after(Some(&before.updated_at));
        match &action {
            BulkBlockAction::MoveToDay { day_key } => {
                if before.week_id == ICEBOX_WEEK_ID {
                    skipped_count += 1;
                    continue;
                }
                let last_key = last_sort_key(&tx, &before.week_id, *day_key)?;
                let sort_key = sort_key_between(last_key.as_deref(), None);
                let mut fields = vec![("day_key", hlc.as_str()), ("sort_key", hlc.as_str())];
                if before.kind == "event" && before.day_key != day_key.as_str() {
                    fields.push(("user_moved_day", hlc.as_str()));
                }
                let clocks = merge_field_clocks(&before.field_clocks, &fields);
                tx.execute(
                    "UPDATE blocks SET day_key = ?1, sort_key = ?2, updated_at = ?3, field_clocks = ?4 WHERE id = ?5",
                    params![day_key.as_str(), sort_key, hlc, clocks, block_id],
                )?;
            }
            BulkBlockAction::MoveToBacklog => {
                if before.week_id == ICEBOX_WEEK_ID && before.day_key == DayKey::Notes.as_str() {
                    skipped_count += 1;
                    continue;
                }
                let last_key = last_sort_key(&tx, ICEBOX_WEEK_ID, DayKey::Notes)?;
                let sort_key = sort_key_between(last_key.as_deref(), None);
                let mut fields = vec![
                    ("week_id", hlc.as_str()),
                    ("day_key", hlc.as_str()),
                    ("sort_key", hlc.as_str()),
                ];
                if before.kind == "event" {
                    fields.push(("user_moved_day", hlc.as_str()));
                }
                let clocks = merge_field_clocks(&before.field_clocks, &fields);
                tx.execute(
                    "UPDATE blocks SET week_id = ?1, day_key = ?2, sort_key = ?3, updated_at = ?4, field_clocks = ?5 WHERE id = ?6",
                    params![ICEBOX_WEEK_ID, DayKey::Notes.as_str(), sort_key, hlc, clocks, block_id],
                )?;
            }
            BulkBlockAction::SetDone { done } => {
                if before.kind != "todo" {
                    skipped_count += 1;
                    continue;
                }
                let clocks = merge_field_clocks(&before.field_clocks, &[("done", hlc.as_str())]);
                tx.execute(
                    "UPDATE blocks SET done = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
                    params![i64::from(*done), hlc, clocks, block_id],
                )?;
            }
            BulkBlockAction::SetGoal { goal_id } => {
                let clocks = merge_field_clocks(&before.field_clocks, &[("goal_id", hlc.as_str())]);
                tx.execute(
                    "UPDATE blocks SET goal_id = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
                    params![goal_id, hlc, clocks, block_id],
                )?;
            }
            BulkBlockAction::Delete => {
                let clocks = merge_field_clocks(
                    &before.field_clocks,
                    &[("deleted_at", hlc.as_str()), ("user_deleted", hlc.as_str())],
                );
                tx.execute(
                    "UPDATE blocks SET deleted_at = ?1, updated_at = ?1, field_clocks = ?2 WHERE id = ?3",
                    params![hlc, clocks, block_id],
                )?;
                remove_fts(&tx, block_id)?;
            }
        }

        if !matches!(action, BulkBlockAction::Delete) {
            upsert_fts(&tx, block_id, &before.text_md)?;
        }
        let after = capture_block_snapshot(&tx, block_id)?;
        before_snaps.push(before);
        after_snaps.push(after);
    }

    let updated_count = after_snaps.len() as i64;
    if !after_snaps.is_empty() {
        record_block_batch_tx(&tx, &undo_label, &before_snaps, &after_snaps, actor)?;
    }

    tx.commit()?;
    Ok(BulkBlockResult {
        updated_count,
        skipped_count,
        undo_label,
    })
}

impl crate::Store {
    pub fn bulk_update_blocks(
        &mut self,
        block_ids: &[String],
        action: BulkBlockAction,
    ) -> Result<BulkBlockResult, CoreError> {
        bulk_update_blocks(&mut self.conn, block_ids, action, &self.actor)
    }
}
