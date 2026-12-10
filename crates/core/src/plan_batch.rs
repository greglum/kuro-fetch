use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::icebox::{ICEBOX_WEEK_ID, ensure_icebox_week_tx, read_icebox};
use crate::model::{AddBlockInput, Block, BlockKind, CoreError, DayKey, StaleItem, WeekView};
use crate::ops::{ensure_week_tx, insert_block_tx, last_sort_key, merge_field_clocks, remove_fts};
use crate::review::get_stale_items;
use crate::rollover::load_week_view_tx;
use crate::undo::{
    BlockSnapshot, capture_block_snapshot, record_block_change, serialize_many_snapshots,
    snapshot_as_deleted,
};
use crate::week_math::{next_hlc_after, sort_key_between};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannerContext {
    pub week_start: String,
    pub data_version: i64,
    pub week: WeekView,
    pub backlog: Vec<Block>,
    pub stale_items: Vec<StaleItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanMutation {
    pub op: String,
    pub block_id: Option<String>,
    pub target_day: Option<DayKey>,
    pub text_md: Option<String>,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
    pub expected_updated_at: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyPlanBatchResult {
    pub applied: i64,
    pub skipped: i64,
    pub skipped_reasons: Vec<String>,
    pub undo_label: String,
}

pub fn build_planner_context(
    conn: &mut Connection,
    week_start: &str,
) -> Result<PlannerContext, CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let week = load_week_view_tx(&tx, week_start)?;
    let backlog = read_icebox(&tx)?;
    let stale_items = get_stale_items(&tx, 2)?;
    tx.commit()?;
    Ok(PlannerContext {
        week_start: week.start_date.clone(),
        data_version: week.data_version,
        week,
        backlog,
        stale_items,
    })
}

fn validate_goal_id(tx: &Transaction<'_>, goal_id: Option<&str>) -> Result<Option<String>, String> {
    let Some(trimmed) = goal_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let exists: Option<i64> = tx
        .query_row(
            "SELECT 1 FROM goals WHERE id = ?1 AND deleted_at IS NULL AND archived = 0",
            params![trimmed],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if exists.is_some() {
        Ok(Some(trimmed.to_string()))
    } else {
        Err(format!("goal {trimmed} not found or archived"))
    }
}

fn load_checked_block(
    tx: &Transaction<'_>,
    block_id: &str,
    expected_updated_at: Option<&str>,
    before_map: &HashMap<String, BlockSnapshot>,
) -> Result<BlockSnapshot, String> {
    let snap = capture_block_snapshot(tx, block_id).map_err(|e| e.to_string())?;
    if snap.deleted_at.is_some() {
        return Err(format!("block {block_id} was deleted"));
    }
    if let Some(expected) = expected_updated_at.filter(|s| !s.trim().is_empty()) {
        let initial_stamp = before_map
            .get(block_id)
            .map_or(snap.updated_at.as_str(), |b| b.updated_at.as_str());
        if initial_stamp != expected {
            return Err(format!(
                "block {block_id} changed concurrently (expected {expected}, got {initial_stamp})"
            ));
        }
    }
    Ok(snap)
}

fn apply_single_mutation(
    tx: &Transaction<'_>,
    week_id: &str,
    week_start: &str,
    item: &PlanMutation,
    before_map: &HashMap<String, BlockSnapshot>,
    op_touch: &mut Option<(String, BlockSnapshot)>,
) -> Result<(), String> {
    let op = item.op.trim();
    if op == "add" {
        let day_key = item.target_day.unwrap_or(DayKey::Notes);
        let text_md = item
            .text_md
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("add requires non-empty textMd")?;
        let goal_id = validate_goal_id(tx, item.goal_id.as_deref())?;
        let new_id = insert_block_tx(
            tx,
            AddBlockInput {
                week_start: week_start.to_string(),
                day_key,
                kind: BlockKind::Todo,
                text_md: text_md.to_string(),
                minutes: item.minutes,
                goal_id,
            },
            true,
        )
        .map_err(|e| e.to_string())?;
        let after = capture_block_snapshot(tx, &new_id).map_err(|e| e.to_string())?;
        *op_touch = Some((new_id, snapshot_as_deleted(&after)));
        return Ok(());
    }

    let block_id = item
        .block_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{op} requires blockId"))?;
    let snap = load_checked_block(
        tx,
        block_id,
        item.expected_updated_at.as_deref(),
        before_map,
    )?;

    let initial_week_id = before_map
        .get(block_id)
        .map_or(snap.week_id.as_str(), |b| b.week_id.as_str());
    let in_week = match op {
        "move" | "move_to_backlog" => snap.week_id == week_id,
        "set_minutes" | "set_goal" | "delete" => {
            snap.week_id == week_id || initial_week_id == week_id
        }
        _ => true,
    };
    if !in_week {
        return Err(format!("block {block_id} is not in week {week_start}"));
    }

    match op {
        "move" => {
            if snap.kind == "event" {
                return Err(format!("calendar event {block_id} cannot be moved"));
            }
            let target_day = item.target_day.ok_or("move requires targetDay")?;
            let prev = last_sort_key(tx, week_id, target_day).map_err(|e| e.to_string())?;
            let sort_key = sort_key_between(prev.as_deref(), None);
            let hlc = next_hlc_after(Some(&snap.updated_at));
            let clocks =
                merge_field_clocks(&snap.field_clocks, &[("day_key", &hlc), ("sort_key", &hlc)]);
            tx.execute(
                "UPDATE blocks SET day_key = ?1, sort_key = ?2, updated_at = ?3, field_clocks = ?4 WHERE id = ?5",
                params![target_day.as_str(), sort_key, hlc, clocks, block_id],
            )
            .map_err(|e| e.to_string())?;
            *op_touch = Some((snap.id.clone(), snap));
        }
        "set_minutes" => {
            if snap.kind == "event" {
                return Err(format!(
                    "calendar event {block_id} duration cannot be changed"
                ));
            }
            if item.minutes.is_some_and(|m| !(0..=1440).contains(&m)) {
                return Err("minutes must be between 0 and 1440".to_string());
            }
            let hlc = next_hlc_after(Some(&snap.updated_at));
            let clocks = merge_field_clocks(
                &snap.field_clocks,
                &[("minutes", &hlc), ("user_edited_minutes", &hlc)],
            );
            tx.execute(
                "UPDATE blocks SET minutes = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
                params![item.minutes, hlc, clocks, block_id],
            )
            .map_err(|e| e.to_string())?;
            *op_touch = Some((snap.id.clone(), snap));
        }
        "set_goal" => {
            let goal_id = validate_goal_id(tx, item.goal_id.as_deref())?;
            let hlc = next_hlc_after(Some(&snap.updated_at));
            let clocks = merge_field_clocks(&snap.field_clocks, &[("goal_id", &hlc)]);
            tx.execute(
                "UPDATE blocks SET goal_id = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
                params![goal_id, hlc, clocks, block_id],
            )
            .map_err(|e| e.to_string())?;
            *op_touch = Some((snap.id.clone(), snap));
        }
        "pull_from_backlog" => {
            if snap.week_id != ICEBOX_WEEK_ID {
                return Err(format!("block {block_id} is not in backlog"));
            }
            let target_day = item.target_day.unwrap_or(DayKey::Notes);
            let prev = last_sort_key(tx, week_id, target_day).map_err(|e| e.to_string())?;
            let sort_key = sort_key_between(prev.as_deref(), None);
            let hlc = next_hlc_after(Some(&snap.updated_at));
            let clocks = merge_field_clocks(
                &snap.field_clocks,
                &[
                    ("week_id", &hlc),
                    ("day_key", &hlc),
                    ("carries", &hlc),
                    ("sort_key", &hlc),
                ],
            );
            tx.execute(
                "UPDATE blocks SET week_id = ?1, day_key = ?2, carries = 0, sort_key = ?3, updated_at = ?4, field_clocks = ?5 WHERE id = ?6",
                params![week_id, target_day.as_str(), sort_key, hlc, clocks, block_id],
            )
            .map_err(|e| e.to_string())?;
            *op_touch = Some((snap.id.clone(), snap));
        }
        "move_to_backlog" => {
            if snap.kind == "event" {
                return Err(format!("calendar event {block_id} cannot move to backlog"));
            }
            ensure_icebox_week_tx(tx).map_err(|e| e.to_string())?;
            let prev =
                last_sort_key(tx, ICEBOX_WEEK_ID, DayKey::Notes).map_err(|e| e.to_string())?;
            let sort_key = sort_key_between(prev.as_deref(), None);
            let hlc = next_hlc_after(Some(&snap.updated_at));
            let clocks = merge_field_clocks(
                &snap.field_clocks,
                &[("week_id", &hlc), ("day_key", &hlc), ("sort_key", &hlc)],
            );
            tx.execute(
                "UPDATE blocks SET week_id = ?1, day_key = 'notes', sort_key = ?2, updated_at = ?3, field_clocks = ?4 WHERE id = ?5",
                params![ICEBOX_WEEK_ID, sort_key, hlc, clocks, block_id],
            )
            .map_err(|e| e.to_string())?;
            *op_touch = Some((snap.id.clone(), snap));
        }
        "delete" => {
            if snap.kind == "event" {
                return Err(format!("calendar event {block_id} cannot be deleted"));
            }
            if snap.done != 0 {
                return Err(format!("completed block {block_id} cannot be deleted"));
            }
            let hlc = next_hlc_after(Some(&snap.updated_at));
            let clocks = merge_field_clocks(
                &snap.field_clocks,
                &[("deleted_at", &hlc), ("user_deleted", &hlc)],
            );
            tx.execute(
                "UPDATE blocks SET deleted_at = ?1, updated_at = ?1, field_clocks = ?2 WHERE id = ?3",
                params![hlc, clocks, block_id],
            )
            .map_err(|e| e.to_string())?;
            remove_fts(tx, block_id).map_err(|e| e.to_string())?;
            *op_touch = Some((snap.id.clone(), snap));
        }
        other => return Err(format!("unsupported mutation op '{other}'")),
    }
    Ok(())
}

pub fn apply_plan_batch(
    conn: &mut Connection,
    week_start: &str,
    label: &str,
    actor: &str,
    mutations: &[PlanMutation],
) -> Result<ApplyPlanBatchResult, CoreError> {
    let clean_label = label.trim();
    let undo_label = if clean_label.is_empty() {
        "Apply AI plan".to_string()
    } else {
        clean_label.chars().take(80).collect()
    };
    let clean_actor = actor.trim();
    let actor = if clean_actor.is_empty() {
        "ai"
    } else {
        clean_actor
    };

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (week_id, canonical_start) = ensure_week_tx(&tx, week_start)?;
    let mut touched_order: Vec<String> = Vec::new();
    let mut before_map: HashMap<String, BlockSnapshot> = HashMap::new();
    let mut applied = 0_i64;
    let mut skipped_reasons: Vec<String> = Vec::new();

    for item in mutations {
        tx.execute_batch("SAVEPOINT plan_op")?;
        let mut op_touch: Option<(String, BlockSnapshot)> = None;
        match apply_single_mutation(
            &tx,
            &week_id,
            &canonical_start,
            item,
            &before_map,
            &mut op_touch,
        ) {
            Ok(()) => {
                tx.execute_batch("RELEASE SAVEPOINT plan_op")?;
                if let Some((id, snap)) = op_touch
                    && !before_map.contains_key(&id)
                {
                    touched_order.push(id.clone());
                    before_map.insert(id, snap);
                }
                applied += 1;
            }
            Err(reason) => {
                tx.execute_batch("ROLLBACK TO SAVEPOINT plan_op; RELEASE SAVEPOINT plan_op")?;
                skipped_reasons.push(reason);
            }
        }
    }

    if applied == 0 {
        // Dropping the transaction rolls back, so an all-skipped batch leaves no empty week row.
        drop(tx);
        return Ok(ApplyPlanBatchResult {
            applied,
            skipped: skipped_reasons.len() as i64,
            skipped_reasons,
            undo_label,
        });
    }

    if !touched_order.is_empty() {
        let mut before_snaps = Vec::with_capacity(touched_order.len());
        let mut after_snaps = Vec::with_capacity(touched_order.len());
        for id in touched_order {
            if let Some(before) = before_map.remove(&id) {
                after_snaps.push(capture_block_snapshot(&tx, &id)?);
                before_snaps.push(before);
            }
        }
        let before_json = serialize_many_snapshots(&before_snaps)?;
        let after_json = serialize_many_snapshots(&after_snaps)?;
        record_block_change(&tx, &undo_label, &before_json, &after_json, actor)?;
    }

    tx.commit()?;
    Ok(ApplyPlanBatchResult {
        applied,
        skipped: skipped_reasons.len() as i64,
        skipped_reasons,
        undo_label,
    })
}
