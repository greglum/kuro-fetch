use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::model::CoreError;
use crate::ops::merge_field_clocks;
use crate::week_math::{next_hlc, next_hlc_after};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "entityKind", rename_all = "snake_case")]
pub enum EntitySnapshot {
    WeekIntention {
        id: String,
        start_date: String,
        intention: String,
        reviewed: i64,
        updated_at: String,
        field_clocks: String,
        deleted_at: Option<String>,
    },
    WeekReflection {
        id: String,
        start_date: String,
        reflection_md: String,
        updated_at: String,
        field_clocks: String,
        deleted_at: Option<String>,
    },
    Goal {
        id: String,
        name: String,
        hue: i64,
        archived: i64,
        updated_at: String,
        field_clocks: String,
        deleted_at: Option<String>,
    },
    Routine {
        id: String,
        text_md: String,
        days_csv: String,
        minutes: Option<i64>,
        goal_id: Option<String>,
        updated_at: String,
        deleted_at: Option<String>,
    },
}

impl EntitySnapshot {
    pub(crate) fn touched_key(&self) -> String {
        match self {
            Self::WeekIntention { id, .. } => format!("week_intention:{id}"),
            Self::WeekReflection { id, .. } => format!("week_reflection:{id}"),
            Self::Goal { id, .. } => format!("goal:{id}"),
            Self::Routine { id, .. } => format!("routine:{id}"),
        }
    }

    pub(crate) fn summary(&self) -> String {
        let raw = match self {
            Self::WeekIntention {
                start_date,
                intention,
                ..
            } => {
                if intention.trim().is_empty() {
                    format!("Clear week objective ({start_date})")
                } else {
                    intention.clone()
                }
            }
            Self::WeekReflection {
                start_date,
                reflection_md,
                ..
            } => match reflection_md.lines().find(|l| !l.trim().is_empty()) {
                Some(first) => first.to_string(),
                None => format!("Clear weekly reflection ({start_date})"),
            },
            Self::Goal { name, .. } => name.clone(),
            Self::Routine { text_md, .. } => text_md.clone(),
        };
        let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut chars = normalized.chars();
        let mut out: String = chars.by_ref().take(80).collect();
        if chars.next().is_some() {
            out.push('…');
        }
        out
    }

    pub(crate) fn as_deleted(&self) -> Self {
        let mut copy = self.clone();
        let hlc = next_hlc();
        match &mut copy {
            Self::WeekIntention { deleted_at, .. }
            | Self::WeekReflection { deleted_at, .. }
            | Self::Goal { deleted_at, .. }
            | Self::Routine { deleted_at, .. } => {
                *deleted_at = Some(hlc);
            }
        }
        copy
    }
}

pub(crate) fn capture_week_intention_snapshot(
    tx: &Transaction<'_>,
    week_id: &str,
) -> Result<EntitySnapshot, CoreError> {
    tx.query_row(
        "SELECT id, start_date, intention, reviewed, updated_at, field_clocks, deleted_at
         FROM weeks WHERE id = ?1",
        params![week_id],
        |r| {
            Ok(EntitySnapshot::WeekIntention {
                id: r.get(0)?,
                start_date: r.get(1)?,
                intention: r.get(2)?,
                reviewed: r.get(3)?,
                updated_at: r.get(4)?,
                field_clocks: r.get(5)?,
                deleted_at: r.get(6)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("week {week_id}")))
}

pub(crate) fn capture_goal_snapshot(
    tx: &Transaction<'_>,
    goal_id: &str,
) -> Result<EntitySnapshot, CoreError> {
    tx.query_row(
        "SELECT id, name, hue, archived, updated_at, field_clocks, deleted_at
         FROM goals WHERE id = ?1",
        params![goal_id],
        |r| {
            Ok(EntitySnapshot::Goal {
                id: r.get(0)?,
                name: r.get(1)?,
                hue: r.get(2)?,
                archived: r.get(3)?,
                updated_at: r.get(4)?,
                field_clocks: r.get(5)?,
                deleted_at: r.get(6)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("goal {goal_id}")))
}

pub(crate) fn capture_routine_snapshot(
    tx: &Transaction<'_>,
    routine_id: &str,
) -> Result<EntitySnapshot, CoreError> {
    tx.query_row(
        "SELECT id, text_md, days_csv, minutes, goal_id, updated_at, deleted_at
         FROM routines WHERE id = ?1",
        params![routine_id],
        |r| {
            Ok(EntitySnapshot::Routine {
                id: r.get(0)?,
                text_md: r.get(1)?,
                days_csv: r.get(2)?,
                minutes: r.get(3)?,
                goal_id: r.get(4)?,
                updated_at: r.get(5)?,
                deleted_at: r.get(6)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("routine {routine_id}")))
}

pub(crate) fn record_entity_change_tx(
    tx: &Transaction<'_>,
    label: &str,
    before: &EntitySnapshot,
    after: &EntitySnapshot,
    actor: &str,
) -> Result<(), CoreError> {
    let before_json =
        serde_json::to_string(before).map_err(|e| CoreError::Database(e.to_string()))?;
    let after_json =
        serde_json::to_string(after).map_err(|e| CoreError::Database(e.to_string()))?;
    crate::undo::record_block_change(tx, label, &before_json, &after_json, actor)
}

pub(crate) fn entity_matches_current(
    tx: &Transaction<'_>,
    expected: &EntitySnapshot,
) -> Result<bool, CoreError> {
    match expected {
        EntitySnapshot::WeekIntention {
            id,
            intention,
            deleted_at,
            ..
        } => {
            let cur = match capture_week_intention_snapshot(tx, id) {
                Ok(c) => Some(c),
                Err(CoreError::NotFound(_)) => None,
                Err(e) => return Err(e),
            };
            Ok(match cur {
                Some(EntitySnapshot::WeekIntention {
                    intention: c_int,
                    deleted_at: c_del,
                    ..
                }) => c_int == *intention && c_del.is_some() == deleted_at.is_some(),
                None => deleted_at.is_some(),
                _ => false,
            })
        }
        EntitySnapshot::WeekReflection {
            id,
            reflection_md,
            deleted_at,
            ..
        } => crate::reflection::reflection_matches_current(
            tx,
            id,
            reflection_md,
            deleted_at.is_some(),
        ),
        EntitySnapshot::Goal {
            id,
            name,
            hue,
            archived,
            deleted_at,
            ..
        } => {
            let cur = match capture_goal_snapshot(tx, id) {
                Ok(c) => Some(c),
                Err(CoreError::NotFound(_)) => None,
                Err(e) => return Err(e),
            };
            Ok(match cur {
                Some(EntitySnapshot::Goal {
                    name: c_name,
                    hue: c_hue,
                    archived: c_arch,
                    deleted_at: c_del,
                    ..
                }) => {
                    c_name == *name
                        && c_hue == *hue
                        && c_arch == *archived
                        && c_del.is_some() == deleted_at.is_some()
                }
                None => deleted_at.is_some(),
                _ => false,
            })
        }
        EntitySnapshot::Routine {
            id,
            text_md,
            days_csv,
            minutes,
            goal_id,
            deleted_at,
            ..
        } => {
            let cur = match capture_routine_snapshot(tx, id) {
                Ok(c) => Some(c),
                Err(CoreError::NotFound(_)) => None,
                Err(e) => return Err(e),
            };
            Ok(match cur {
                Some(EntitySnapshot::Routine {
                    text_md: c_text,
                    days_csv: c_days,
                    minutes: c_mins,
                    goal_id: c_gid,
                    deleted_at: c_del,
                    ..
                }) => {
                    c_text == *text_md
                        && c_days == *days_csv
                        && c_mins == *minutes
                        && c_gid == *goal_id
                        && c_del.is_some() == deleted_at.is_some()
                }
                None => deleted_at.is_some(),
                _ => false,
            })
        }
    }
}

pub(crate) fn apply_entity_snapshot(
    tx: &Transaction<'_>,
    snap: &EntitySnapshot,
) -> Result<(), CoreError> {
    match snap {
        EntitySnapshot::WeekIntention {
            id,
            start_date,
            intention,
            reviewed,
            updated_at,
            field_clocks,
            deleted_at,
        } => {
            let existing = capture_week_intention_snapshot(tx, id).ok();
            let (prev_upd, base_clocks, cur_rev) = match existing {
                Some(EntitySnapshot::WeekIntention {
                    updated_at: u,
                    field_clocks: fc,
                    reviewed: rev,
                    ..
                }) => (Some(u), fc, rev),
                _ => (Some(updated_at.clone()), field_clocks.clone(), *reviewed),
            };
            let hlc = next_hlc_after(prev_upd.as_deref());
            let clocks = merge_field_clocks(&base_clocks, &[("intention", &hlc)]);
            tx.execute(
                "INSERT INTO weeks (id, start_date, intention, reviewed, updated_at, field_clocks, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET
                    intention = excluded.intention,
                    updated_at = excluded.updated_at,
                    field_clocks = excluded.field_clocks",
                params![id, start_date, intention, cur_rev, hlc, clocks, deleted_at],
            )?;
        }
        EntitySnapshot::WeekReflection {
            id,
            start_date,
            reflection_md,
            updated_at,
            field_clocks,
            ..
        } => crate::reflection::apply_week_reflection(
            tx,
            id,
            start_date,
            reflection_md,
            updated_at,
            field_clocks,
        )?,
        EntitySnapshot::Goal {
            id,
            name,
            hue,
            archived,
            updated_at,
            field_clocks,
            deleted_at,
        } => {
            let cur = capture_goal_snapshot(tx, id).ok();
            let (prev_upd, cur_clocks) = match &cur {
                Some(EntitySnapshot::Goal {
                    updated_at: u,
                    field_clocks: fc,
                    ..
                }) => (Some(u.as_str()), fc.as_str()),
                _ => (Some(updated_at.as_str()), field_clocks.as_str()),
            };
            let hlc = next_hlc_after(prev_upd);
            let mut map: BTreeMap<String, String> =
                serde_json::from_str(cur_clocks).unwrap_or_default();
            for k in ["name", "hue", "archived", "deleted_at"] {
                map.insert(k.to_string(), hlc.clone());
            }
            let clocks = serde_json::to_string(&map).unwrap_or_else(|_| "{}".to_string());
            let del = deleted_at.as_ref().map(|_| hlc.clone());
            tx.execute(
                "INSERT INTO goals (id, name, hue, archived, updated_at, field_clocks, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name,
                    hue = excluded.hue,
                    archived = excluded.archived,
                    updated_at = excluded.updated_at,
                    field_clocks = excluded.field_clocks,
                    deleted_at = excluded.deleted_at",
                params![id, name, hue, archived, hlc, clocks, del],
            )?;
        }
        EntitySnapshot::Routine {
            id,
            text_md,
            days_csv,
            minutes,
            goal_id,
            updated_at,
            deleted_at,
        } => {
            let cur_upd = capture_routine_snapshot(tx, id).ok().and_then(|s| match s {
                EntitySnapshot::Routine { updated_at, .. } => Some(updated_at),
                _ => None,
            });
            let hlc = next_hlc_after(cur_upd.as_deref().or(Some(updated_at.as_str())));
            let del = deleted_at.as_ref().map(|_| hlc.clone());
            tx.execute(
                "INSERT INTO routines (id, text_md, days_csv, minutes, goal_id, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET
                    text_md = excluded.text_md,
                    days_csv = excluded.days_csv,
                    minutes = excluded.minutes,
                    goal_id = excluded.goal_id,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at",
                params![id, text_md, days_csv, minutes, goal_id, hlc, del],
            )?;
        }
    }
    Ok(())
}
