use chrono::Local;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

use crate::model::{BackupInfo, CoreError};
use crate::routines::list_routines;
use crate::settings::read_settings;

const DEFAULT_KEEP_DAYS: usize = 7;

fn is_daily_backup_filename(name: &str) -> bool {
    let Some(stem) = name
        .strip_prefix("kuro-fetch-")
        .and_then(|s| s.strip_suffix(".db"))
    else {
        return false;
    };
    stem.len() == 10
        && stem.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

pub fn create_rotating_backup(
    conn: &Connection,
    backup_dir: &Path,
    keep_days: usize,
) -> Result<BackupInfo, CoreError> {
    std::fs::create_dir_all(backup_dir)?;
    let today = Local::now().format("%Y-%m-%d").to_string();
    let final_name = format!("kuro-fetch-{today}.db");
    let final_path = backup_dir.join(&final_name);
    let tmp_path = backup_dir.join(format!(".{final_name}.tmp"));

    if tmp_path.exists() {
        let _ = std::fs::remove_file(&tmp_path);
    }

    {
        let mut dst = Connection::open(&tmp_path)?;
        let backup = rusqlite::backup::Backup::new(conn, &mut dst)?;
        backup.run_to_completion(128, Duration::from_millis(2), None)?;
    }

    std::fs::rename(&tmp_path, &final_path)?;
    let bytes = std::fs::metadata(&final_path)?.len() as i64;

    let retain = if keep_days == 0 {
        DEFAULT_KEEP_DAYS
    } else {
        keep_days
    };

    let mut daily_files = Vec::new();
    for entry in std::fs::read_dir(backup_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if is_daily_backup_filename(&name) {
            daily_files.push((name, entry.path()));
        }
    }
    daily_files.sort_by(|a, b| b.0.cmp(&a.0));

    let mut pruned_count = 0_i64;
    for (_, path) in daily_files.into_iter().skip(retain) {
        if std::fs::remove_file(path).is_ok() {
            pruned_count += 1;
        }
    }

    Ok(BackupInfo {
        path: final_path.to_string_lossy().to_string(),
        bytes,
        pruned_count,
    })
}

pub fn export_json_snapshot(conn: &Connection) -> Result<String, CoreError> {
    // One read transaction so a concurrent MCP write cannot split the snapshot.
    let tx = conn.unchecked_transaction()?;
    let conn: &Connection = &tx;
    let settings = read_settings(conn)?;
    let routines = list_routines(conn)?;

    let mut goal_stmt = conn.prepare(
        "SELECT id, name, hue, archived, updated_at
         FROM goals
         WHERE deleted_at IS NULL
         ORDER BY updated_at ASC",
    )?;
    let goals: Vec<Value> = goal_stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "hue": r.get::<_, i64>(2)?,
                "archived": r.get::<_, i64>(3)? != 0,
                "updatedAt": r.get::<_, String>(4)?,
            }))
        })?
        .collect::<Result<_, _>>()?;

    let mut week_stmt = conn.prepare(
        "SELECT id, start_date, intention, reviewed, updated_at, reflection_md
         FROM weeks
         WHERE deleted_at IS NULL
         ORDER BY start_date ASC",
    )?;
    let weeks: Vec<Value> = week_stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "startDate": r.get::<_, String>(1)?,
                "intention": r.get::<_, String>(2)?,
                "reviewed": r.get::<_, i64>(3)? != 0,
                "updatedAt": r.get::<_, String>(4)?,
                "reflectionMd": r.get::<_, String>(5)?,
            }))
        })?
        .collect::<Result<_, _>>()?;

    let mut block_stmt = conn.prepare(
        "SELECT id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, event_day, prep_for, field_clocks
         FROM blocks
         WHERE deleted_at IS NULL
         ORDER BY week_id ASC, day_key ASC, sort_key ASC",
    )?;
    let blocks: Vec<Value> = block_stmt
        .query_map([], |r| {
            let raw_clocks: String = r.get(13)?;
            let clocks: std::collections::BTreeMap<String, Value> =
                serde_json::from_str(&raw_clocks).unwrap_or_default();
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "weekId": r.get::<_, String>(1)?,
                "dayKey": r.get::<_, String>(2)?,
                "kind": r.get::<_, String>(3)?,
                "textMd": r.get::<_, String>(4)?,
                "done": r.get::<_, i64>(5)? != 0,
                "minutes": r.get::<_, Option<i64>>(6)?,
                "carries": r.get::<_, i64>(7)?,
                "goalId": r.get::<_, Option<String>>(8)?,
                "sortKey": r.get::<_, String>(9)?,
                "updatedAt": r.get::<_, String>(10)?,
                "eventDay": r.get::<_, Option<String>>(11)?,
                "prepFor": r.get::<_, Option<String>>(12)?,
                "userEditedText": clocks.contains_key("user_edited_text"),
                "userEditedMinutes": clocks.contains_key("user_edited_minutes"),
                "userMovedDay": clocks.contains_key("user_moved_day"),
            }))
        })?
        .collect::<Result<_, _>>()?;

    let snapshot = json!({
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "schemaVersion": 4,
        "settings": settings,
        "goals": goals,
        "routines": routines,
        "weeks": weeks,
        "blocks": blocks,
        "workbackPlans": crate::workback_store::list_workback_plans(conn)?,
        "externalLinks": crate::external_links::list_all_external_links_conn(conn)?,
    });
    serde_json::to_string_pretty(&snapshot).map_err(|e| CoreError::Database(e.to_string()))
}
