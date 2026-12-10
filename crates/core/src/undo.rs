use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::model::{CoreError, UndoStatus};
pub use crate::undo_snapshot::{
    BlockSnapshot, capture_block_snapshot, capture_block_state, serialize_many_snapshots,
    snapshot_as_deleted_json,
};
pub(crate) use crate::undo_snapshot::{
    apply_snapshot, parse_payload, rows_match, snapshot_as_deleted,
};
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

const SUPERSEDED_SCHEDULE: &str = "Cannot undo: workback step already has another live schedule";

/// True when applying `target` would revive a deleted workback slice whose step already holds a
/// live slice from another scheduling pass (or an unstamped pre-release v4 pass). Slices from
/// the same non-empty pass may come back together.
fn resurrects_superseded_slice(
    tx: &Transaction<'_>,
    target: &[BlockSnapshot],
) -> Result<bool, CoreError> {
    let mut stmt = tx.prepare_cached(
        "SELECT EXISTS(
            SELECT 1 FROM blocks b
            JOIN workback_step_blocks sb ON sb.block_id = b.id
            JOIN workback_steps s ON s.id = sb.step_id AND s.deleted_at IS NULL
            JOIN workback_step_blocks sb2 ON sb2.step_id = sb.step_id AND sb2.block_id != sb.block_id
            JOIN blocks b2 ON b2.id = sb2.block_id AND b2.deleted_at IS NULL
            WHERE b.id = ?1 AND b.deleted_at IS NOT NULL
              AND (sb2.schedule_hlc != sb.schedule_hlc OR sb2.schedule_hlc = ''))",
    )?;
    for snap in target.iter().filter(|s| s.deleted_at.is_none()) {
        if stmt.query_row([&snap.id], |r| r.get::<_, bool>(0))? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn actor_matches(actor: &str, filter: Option<&str>) -> bool {
    let Some(raw) = filter.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let clean = actor.trim().to_ascii_lowercase();
    match raw.to_ascii_lowercase().as_str() {
        "all" => true,
        "desktop" => clean == "desktop",
        "mcp" => clean == "mcp" || clean.starts_with("mcp:"),
        "ai" => {
            clean == "mcp" || clean.starts_with("mcp:") || clean == "ai" || clean.starts_with("ai:")
        }
        other => clean == other,
    }
}

impl crate::Store {
    pub fn list_activity(&self, limit: i64) -> Result<Vec<ActivityEntry>, CoreError> {
        self.list_activity_filtered(limit, None, None)
    }

    pub fn list_activity_filtered(
        &self,
        limit: i64,
        actor_filter: Option<&str>,
        since_seq: Option<i64>,
    ) -> Result<Vec<ActivityEntry>, CoreError> {
        let max_entries = limit.clamp(1, 100) as usize;
        let tx = self.conn.unchecked_transaction()?;
        let mut stmt = tx.prepare(
            "SELECT seq, actor, label, after_json, undone, created_at, before_json
             FROM undo_log ORDER BY seq DESC",
        )?;
        let mut rows = stmt.query([])?;
        let mut entries = Vec::new();
        let mut later_applied_ids: HashSet<String> = HashSet::new();
        while let Some(row) = rows.next()? {
            let seq: i64 = row.get(0)?;
            if since_seq.is_some_and(|s| seq <= s) {
                break;
            }
            let actor: String = row.get(1)?;
            let after_json: String = row.get(3)?;
            let blocks = parse_payload(&after_json)?;
            let undone = row.get::<_, bool>(4)?;
            if actor_matches(&actor, actor_filter) {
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
                let reversible = !undone
                    && !touched_later
                    && rows_match(&tx, &blocks)?
                    && !resurrects_superseded_slice(
                        &tx,
                        &parse_payload(&row.get::<_, String>(6)?)?,
                    )?;
                entries.push(ActivityEntry {
                    seq,
                    actor,
                    label: row.get(2)?,
                    summary,
                    block_count: blocks.len() as i64,
                    undone,
                    reversible,
                    created_at: row.get(5)?,
                });
            }
            if !undone {
                for block in &blocks {
                    later_applied_ids.insert(block.id.clone());
                }
            }
            if entries.len() >= max_entries {
                break;
            }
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
        let before_blocks = parse_payload(&before_json)?;
        if resurrects_superseded_slice(&tx, &before_blocks)? {
            return Err(CoreError::Validation(SUPERSEDED_SCHEDULE.into()));
        }
        for snap in before_blocks {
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
    let target = parse_payload(&target)?;
    if resurrects_superseded_slice(&tx, &target)? {
        tx.execute("DELETE FROM undo_log WHERE seq = ?1", params![seq])?;
        tx.commit()?;
        return Err(CoreError::Validation(format!(
            "'{label}' was skipped because its workback step already has another live schedule"
        )));
    }
    for snap in target {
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

#[cfg(test)]
mod tests {
    use crate::{DayKey, Store};

    #[test]
    fn filtered_activity_keeps_older_mcp_entries_visible_and_preserves_reversibility() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("filtered-activity.db");
        let mut desktop = Store::open(&path).unwrap();
        let mut mcp = Store::open(&path).unwrap();
        mcp.set_actor("mcp:codex");

        let week = "2030-01-07";
        let shared = mcp
            .quick_capture("Shared agent task", week, DayKey::Mon)
            .unwrap();
        let solo = mcp
            .quick_capture("Solo agent task", week, DayKey::Tue)
            .unwrap();
        let solo_seq = mcp
            .list_activity_filtered(5, Some("mcp"), None)
            .unwrap()
            .into_iter()
            .find(|e| e.summary.contains("Solo"))
            .unwrap()
            .seq;

        for idx in 0..8 {
            desktop
                .quick_capture(&format!("Desktop follow-up {idx}"), week, DayKey::Wed)
                .unwrap();
        }
        desktop
            .update_block_text(&shared.id, "Shared task edited by human")
            .unwrap();

        let mcp_recent = desktop
            .list_activity_filtered(5, Some("mcp"), None)
            .unwrap();
        assert_eq!(mcp_recent.len(), 2);
        assert_eq!(mcp_recent[0].seq, solo_seq);
        assert!(
            mcp_recent[0].reversible,
            "untouched agent task should stay reversible"
        );
        assert!(
            !mcp_recent[1].reversible,
            "shared task edited later by desktop must not appear reversible"
        );

        let after_solo = desktop
            .list_activity_filtered(10, Some("mcp"), Some(solo_seq - 1))
            .unwrap();
        assert_eq!(after_solo.len(), 1);
        assert!(after_solo[0].summary.contains(&solo.text_md));
    }
}
