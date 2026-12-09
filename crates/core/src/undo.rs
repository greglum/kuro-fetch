use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

use crate::model::{BlockKind, CoreError, DayKey, UndoStatus};
use crate::ops::{remove_fts, upsert_fts};
use crate::week_math::next_hlc;

const MAX_UNDO_ENTRIES: i64 = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub seq: i64,
    pub actor: String,
    pub label: String,
    pub summary: String,
    pub block_count: i64,
    pub undone: bool,
    pub reversible: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockSnapshot {
    pub id: String,
    pub week_id: String,
    pub day_key: String,
    pub kind: String,
    pub text_md: String,
    pub done: i64,
    pub minutes: Option<i64>,
    pub carries: i64,
    pub goal_id: Option<String>,
    pub sort_key: String,
    pub updated_at: String,
    pub field_clocks: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum UndoPayload {
    One(Box<BlockSnapshot>),
    Many(Vec<BlockSnapshot>),
}

impl UndoPayload {
    fn into_vec(self) -> Vec<BlockSnapshot> {
        match self {
            UndoPayload::One(s) => vec![*s],
            UndoPayload::Many(v) => v,
        }
    }
}

pub fn capture_block_snapshot(
    tx: &Transaction<'_>,
    block_id: &str,
) -> Result<BlockSnapshot, CoreError> {
    tx.query_row(
        "SELECT id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at
         FROM blocks WHERE id = ?1",
        params![block_id],
        |r| {
            Ok(BlockSnapshot {
                id: r.get(0)?,
                week_id: r.get(1)?,
                day_key: r.get(2)?,
                kind: r.get(3)?,
                text_md: r.get(4)?,
                done: r.get(5)?,
                minutes: r.get(6)?,
                carries: r.get(7)?,
                goal_id: r.get(8)?,
                sort_key: r.get(9)?,
                updated_at: r.get(10)?,
                field_clocks: r.get(11)?,
                deleted_at: r.get(12)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("block {block_id}")))
}

pub fn capture_block_state(tx: &Transaction<'_>, block_id: &str) -> Result<String, CoreError> {
    let snap = capture_block_snapshot(tx, block_id)?;
    serde_json::to_string(&snap).map_err(|e| CoreError::Database(e.to_string()))
}

pub fn snapshot_as_deleted_json(after_snap: &BlockSnapshot) -> Result<String, CoreError> {
    serde_json::to_string(&snapshot_as_deleted(after_snap))
        .map_err(|e| CoreError::Database(e.to_string()))
}

pub(crate) fn snapshot_as_deleted(snap: &BlockSnapshot) -> BlockSnapshot {
    let mut before = snap.clone();
    before.deleted_at = Some(next_hlc());
    before
}

pub fn serialize_many_snapshots(snaps: &[BlockSnapshot]) -> Result<String, CoreError> {
    serde_json::to_string(snaps).map_err(|e| CoreError::Database(e.to_string()))
}

pub fn record_block_change(
    tx: &Transaction<'_>,
    label: &str,
    before_json: &str,
    after_json: &str,
    actor: &str,
) -> Result<(), CoreError> {
    tx.execute("DELETE FROM undo_log WHERE undone = 1", [])?;
    let created_at = next_hlc();
    tx.execute(
        "INSERT INTO undo_log (label, before_json, after_json, undone, created_at, actor)
         VALUES (?1, ?2, ?3, 0, ?4, ?5)",
        params![label, before_json, after_json, created_at, actor],
    )?;
    tx.execute(
        "DELETE FROM undo_log
         WHERE seq NOT IN (SELECT seq FROM undo_log ORDER BY seq DESC LIMIT ?1)",
        params![MAX_UNDO_ENTRIES],
    )?;
    Ok(())
}

fn apply_snapshot(tx: &Transaction<'_>, snap: &BlockSnapshot) -> Result<(), CoreError> {
    let _ = DayKey::parse(&snap.day_key)?;
    let _ = BlockKind::parse(&snap.kind)?;
    let hlc = next_hlc();
    let current = match capture_block_snapshot(tx, &snap.id) {
        Ok(row) => Some(row),
        Err(CoreError::NotFound(_)) => None,
        Err(err) => return Err(err),
    };
    let fields = [
        (
            "week_id",
            current
                .as_ref()
                .is_none_or(|row| row.week_id != snap.week_id),
        ),
        (
            "day_key",
            current
                .as_ref()
                .is_none_or(|row| row.day_key != snap.day_key),
        ),
        (
            "kind",
            current.as_ref().is_none_or(|row| row.kind != snap.kind),
        ),
        (
            "text_md",
            current
                .as_ref()
                .is_none_or(|row| row.text_md != snap.text_md),
        ),
        (
            "done",
            current.as_ref().is_none_or(|row| row.done != snap.done),
        ),
        (
            "minutes",
            current
                .as_ref()
                .is_none_or(|row| row.minutes != snap.minutes),
        ),
        (
            "carries",
            current
                .as_ref()
                .is_none_or(|row| row.carries != snap.carries),
        ),
        (
            "goal_id",
            current
                .as_ref()
                .is_none_or(|row| row.goal_id != snap.goal_id),
        ),
        (
            "sort_key",
            current
                .as_ref()
                .is_none_or(|row| row.sort_key != snap.sort_key),
        ),
        (
            "deleted_at",
            current
                .as_ref()
                .is_none_or(|row| row.deleted_at != snap.deleted_at),
        ),
    ];
    let saved: BTreeMap<String, String> =
        serde_json::from_str(&snap.field_clocks).unwrap_or_default();
    let mut clocks = current
        .map(|row| serde_json::from_str(&row.field_clocks).unwrap_or_default())
        .unwrap_or_else(|| saved.clone());
    for (field, changed) in fields {
        if changed {
            clocks.insert(field.to_string(), hlc.clone());
        }
    }
    // Calendar sync uses these markers to distinguish a user edit from an imported value.
    for marker in [
        "user_edited_text",
        "user_edited_minutes",
        "user_deleted",
        "sync_removed",
    ] {
        if let Some(stamp) = saved.get(marker) {
            clocks.insert(marker.to_string(), stamp.clone());
        } else {
            clocks.remove(marker);
        }
    }
    let clocks =
        serde_json::to_string(&clocks).map_err(|err| CoreError::Database(err.to_string()))?;
    tx.execute(
        "INSERT INTO blocks
            (id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(id) DO UPDATE SET
            week_id = excluded.week_id,
            day_key = excluded.day_key,
            kind = excluded.kind,
            text_md = excluded.text_md,
            done = excluded.done,
            minutes = excluded.minutes,
            carries = excluded.carries,
            goal_id = excluded.goal_id,
            sort_key = excluded.sort_key,
            updated_at = excluded.updated_at,
            field_clocks = excluded.field_clocks,
            deleted_at = excluded.deleted_at",
        params![
            snap.id,
            snap.week_id,
            snap.day_key,
            snap.kind,
            snap.text_md,
            snap.done,
            snap.minutes,
            snap.carries,
            snap.goal_id,
            snap.sort_key,
            hlc,
            clocks,
            snap.deleted_at,
        ],
    )?;
    if snap.deleted_at.is_none() {
        upsert_fts(tx, &snap.id, &snap.text_md)?;
    } else {
        remove_fts(tx, &snap.id)?;
    }
    Ok(())
}

fn parse_payload(payload_json: &str) -> Result<Vec<BlockSnapshot>, CoreError> {
    serde_json::from_str::<UndoPayload>(payload_json)
        .map(UndoPayload::into_vec)
        .map_err(|e| CoreError::Database(format!("invalid undo snapshot: {e}")))
}

/// True when every block still holds the content `expected` recorded. Clocks are ignored because
/// undo and redo stamp a fresh HLC; a mismatch means another writer (calendar sync, MCP) changed it.
fn rows_match(tx: &Transaction<'_>, expected: &[BlockSnapshot]) -> Result<bool, CoreError> {
    for snap in expected {
        let current = match capture_block_snapshot(tx, &snap.id) {
            Ok(row) => Some(row),
            Err(CoreError::NotFound(_)) => None,
            Err(e) => return Err(e),
        };
        // A row that never existed matches an expected tombstone.
        let same = current.map_or(snap.deleted_at.is_some(), |c| {
            c.week_id == snap.week_id
                && c.day_key == snap.day_key
                && c.kind == snap.kind
                && c.text_md == snap.text_md
                && c.done == snap.done
                && c.minutes == snap.minutes
                && c.carries == snap.carries
                && c.goal_id == snap.goal_id
                && c.sort_key == snap.sort_key
                && c.deleted_at.is_some() == snap.deleted_at.is_some()
        });
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

fn has_later_applied_touch(
    tx: &Transaction<'_>,
    seq: i64,
    blocks: &[BlockSnapshot],
) -> Result<bool, CoreError> {
    let ids: HashSet<&str> = blocks.iter().map(|b| b.id.as_str()).collect();
    if ids.is_empty() {
        return Ok(false);
    }
    let mut stmt = tx.prepare("SELECT after_json FROM undo_log WHERE seq > ?1 AND undone = 0")?;
    let mut rows = stmt.query([seq])?;
    while let Some(row) = rows.next()? {
        let after_json: String = row.get(0)?;
        if parse_payload(&after_json)?
            .iter()
            .any(|b| ids.contains(b.id.as_str()))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

impl crate::Store {
    pub fn list_activity(&self, limit: i64) -> Result<Vec<ActivityEntry>, CoreError> {
        let tx = self.conn.unchecked_transaction()?;
        let mut stmt = tx.prepare(
            "SELECT seq, actor, label, after_json, undone, created_at
             FROM undo_log ORDER BY seq DESC LIMIT ?1",
        )?;
        let mut rows = stmt.query([limit.clamp(1, 100)])?;
        let mut entries = Vec::new();
        let mut later_applied_ids: HashSet<String> = HashSet::new();
        while let Some(row) = rows.next()? {
            let seq: i64 = row.get(0)?;
            let after_json: String = row.get(3)?;
            let blocks = parse_payload(&after_json)?;
            let undone = row.get::<_, bool>(4)?;
            let summary = match blocks.as_slice() {
                [block] => {
                    let text = block
                        .text_md
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    let mut chars = text.chars();
                    let mut summary: String = chars.by_ref().take(80).collect();
                    if chars.next().is_some() {
                        summary.push('…');
                    }
                    summary
                }
                _ => format!("{} items", blocks.len()),
            };
            let touched_later = blocks.iter().any(|b| later_applied_ids.contains(&b.id));
            let reversible = !undone && !touched_later && rows_match(&tx, &blocks)?;
            if !undone {
                for block in blocks.iter() {
                    later_applied_ids.insert(block.id.clone());
                }
            }
            entries.push(ActivityEntry {
                seq,
                actor: row.get(1)?,
                label: row.get(2)?,
                summary,
                block_count: blocks.len() as i64,
                undone,
                reversible,
                created_at: row.get(5)?,
            });
        }
        Ok(entries)
    }

    pub fn undo_activity_entry(&mut self, seq: i64) -> Result<String, CoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (label, before_json, after_json, undone): (String, String, String, bool) = tx
            .query_row(
                "SELECT label, before_json, after_json, undone FROM undo_log WHERE seq = ?1",
                [seq],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?
            .ok_or_else(|| CoreError::NotFound(format!("activity entry {seq}")))?;
        if undone {
            return Err(CoreError::Validation(format!(
                "'{label}' is already undone"
            )));
        }
        let after_blocks = parse_payload(&after_json)?;
        if has_later_applied_touch(&tx, seq, &after_blocks)? || !rows_match(&tx, &after_blocks)? {
            return Err(CoreError::Validation(format!(
                "Cannot undo '{label}': one or more items changed since this activity"
            )));
        }
        for snap in parse_payload(&before_json)? {
            apply_snapshot(&tx, &snap)?;
        }
        tx.execute("UPDATE undo_log SET undone = 1 WHERE seq = ?1", [seq])?;
        tx.commit()?;
        Ok(label)
    }
}

/// Apply one side of an undo entry if its other side still matches the database. A stale entry is
/// dropped so the next undo or redo reaches older history instead of sticking on it.
fn step(conn: &mut Connection, undone: bool) -> Result<Option<String>, CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let query = if undone {
        "SELECT seq, label, before_json, after_json FROM undo_log
         WHERE undone = 1 AND seq > COALESCE((SELECT MAX(seq) FROM undo_log WHERE undone = 0), 0)
         ORDER BY seq ASC LIMIT 1"
    } else {
        "SELECT seq, label, before_json, after_json FROM undo_log
         WHERE undone = 0 ORDER BY seq DESC LIMIT 1"
    };
    let entry: Option<(i64, String, String, String)> = tx
        .query_row(query, [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()?;
    let Some((seq, label, before_json, after_json)) = entry else {
        tx.commit()?;
        return Ok(None);
    };
    let (expected, target) = if undone {
        (before_json, after_json)
    } else {
        (after_json, before_json)
    };
    if !rows_match(&tx, &parse_payload(&expected)?)? {
        tx.execute("DELETE FROM undo_log WHERE seq = ?1", params![seq])?;
        tx.commit()?;
        return Err(CoreError::Validation(format!(
            "'{label}' changed elsewhere since then (for example a calendar sync), so it was skipped"
        )));
    }
    for snap in parse_payload(&target)? {
        apply_snapshot(&tx, &snap)?;
    }
    tx.execute(
        "UPDATE undo_log SET undone = ?1 WHERE seq = ?2",
        params![i64::from(!undone), seq],
    )?;
    tx.commit()?;
    Ok(Some(label))
}

pub fn undo_last(conn: &mut Connection) -> Result<Option<String>, CoreError> {
    step(conn, false)
}

pub fn redo_last(conn: &mut Connection) -> Result<Option<String>, CoreError> {
    step(conn, true)
}

pub fn undo_status(conn: &Connection) -> Result<UndoStatus, CoreError> {
    let last_label: Option<String> = conn
        .query_row(
            "SELECT label FROM undo_log WHERE undone = 0 ORDER BY seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let can_redo = conn
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM undo_log
                WHERE undone = 1 AND seq > COALESCE((SELECT MAX(seq) FROM undo_log WHERE undone = 0), 0)
            )",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|v| v != 0)?;
    Ok(UndoStatus {
        can_undo: last_label.is_some(),
        can_redo,
        last_label,
    })
}
