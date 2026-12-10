use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::model::{BlockKind, CoreError, DayKey};
use crate::ops::{remove_fts, upsert_fts};
use crate::week_math::{next_hlc, next_hlc_after};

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
    #[serde(default)]
    pub event_day: Option<String>,
    #[serde(default)]
    pub prep_for: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum UndoPayload {
    Entity(crate::undo_entity::EntitySnapshot),
    One(Box<BlockSnapshot>),
    Many(Vec<BlockSnapshot>),
}

pub(crate) enum ParsedUndoPayload {
    Blocks(Vec<BlockSnapshot>),
    Entity(crate::undo_entity::EntitySnapshot),
}

impl ParsedUndoPayload {
    pub(crate) fn blocks_slice(&self) -> &[BlockSnapshot] {
        match self {
            Self::Blocks(v) => v.as_slice(),
            Self::Entity(_) => &[],
        }
    }

    pub(crate) fn touched_keys(&self) -> Vec<String> {
        match self {
            Self::Blocks(v) => v.iter().map(|b| format!("block:{}", b.id)).collect(),
            Self::Entity(e) => vec![e.touched_key()],
        }
    }

    pub(crate) fn summary_and_count(&self) -> (String, i64) {
        match self {
            Self::Blocks(blocks) => {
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
                (summary, blocks.len() as i64)
            }
            Self::Entity(entity) => (entity.summary(), 1),
        }
    }

    pub(crate) fn matches(&self, tx: &Transaction<'_>) -> Result<bool, CoreError> {
        match self {
            Self::Blocks(v) => rows_match(tx, v),
            Self::Entity(e) => crate::undo_entity::entity_matches_current(tx, e),
        }
    }

    pub(crate) fn apply(&self, tx: &Transaction<'_>) -> Result<(), CoreError> {
        match self {
            Self::Blocks(v) => {
                for snap in v {
                    apply_snapshot(tx, snap)?;
                }
                Ok(())
            }
            Self::Entity(e) => crate::undo_entity::apply_entity_snapshot(tx, e),
        }
    }
}

impl From<UndoPayload> for ParsedUndoPayload {
    fn from(value: UndoPayload) -> Self {
        match value {
            UndoPayload::Entity(e) => Self::Entity(e),
            UndoPayload::One(s) => Self::Blocks(vec![*s]),
            UndoPayload::Many(v) => Self::Blocks(v),
        }
    }
}

pub fn capture_block_snapshot(
    tx: &Transaction<'_>,
    block_id: &str,
) -> Result<BlockSnapshot, CoreError> {
    tx.query_row(
        "SELECT id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at, event_day, prep_for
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
                event_day: r.get(13)?,
                prep_for: r.get(14)?,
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

pub(crate) fn apply_snapshot(tx: &Transaction<'_>, snap: &BlockSnapshot) -> Result<(), CoreError> {
    let _ = DayKey::parse(&snap.day_key)?;
    let _ = BlockKind::parse(&snap.kind)?;
    let current = match capture_block_snapshot(tx, &snap.id) {
        Ok(row) => Some(row),
        Err(CoreError::NotFound(_)) => None,
        Err(err) => return Err(err),
    };
    let prev = current.as_ref().map(|row| row.updated_at.as_str());
    let hlc = next_hlc_after(prev.max(Some(snap.updated_at.as_str())));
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
        "user_moved_day",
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
            (id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at, event_day, prep_for)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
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
            deleted_at = excluded.deleted_at,
            event_day = excluded.event_day,
            prep_for = excluded.prep_for",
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
            snap.event_day,
            snap.prep_for,
        ],
    )?;
    if snap.deleted_at.is_none() {
        upsert_fts(tx, &snap.id, &snap.text_md)?;
    } else {
        remove_fts(tx, &snap.id)?;
    }
    Ok(())
}

pub(crate) fn parse_payload_kind(payload_json: &str) -> Result<ParsedUndoPayload, CoreError> {
    serde_json::from_str::<UndoPayload>(payload_json)
        .map(ParsedUndoPayload::from)
        .map_err(|e| CoreError::Database(format!("invalid undo snapshot: {e}")))
}

/// True when every block still holds the content `expected` recorded. Clocks are ignored because
/// undo and redo stamp a fresh HLC; a mismatch means another writer (calendar sync, MCP) changed it.
pub(crate) fn rows_match(
    tx: &Transaction<'_>,
    expected: &[BlockSnapshot],
) -> Result<bool, CoreError> {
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
                && c.prep_for == snap.prep_for
                && (snap.event_day.is_none() || c.event_day == snap.event_day)
                && c.deleted_at.is_some() == snap.deleted_at.is_some()
        });
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}
