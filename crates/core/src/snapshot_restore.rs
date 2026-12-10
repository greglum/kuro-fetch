use rusqlite::{Connection, TransactionBehavior, params};
use std::collections::HashSet;
use std::path::Path;

use crate::backup_restore::{SnapshotPayload, create_safety_backup};
use crate::external_links::sanitize_external_url;
use crate::model::{BackupInfo, BlockKind, CoreError, DayKey};
use crate::ops::{merge_field_clocks, upsert_fts};
use crate::review::ICEBOX_START_DATE;
use crate::settings::{
    DEFAULT_CAPTURE_SHORTCUT, is_valid_loopback_ollama_url, is_valid_surface,
    migrate_legacy_obsidian_dir, normalize_obsidian_export_subdir,
};
use crate::week_math::{next_hlc, parse_iso_date};

fn validate_snapshot(payload: &SnapshotPayload) -> Result<(), CoreError> {
    if !(1..=4).contains(&payload.schema_version) {
        return Err(CoreError::Validation(format!(
            "unsupported snapshot schemaVersion {}",
            payload.schema_version
        )));
    }
    if !(1..=24).contains(&payload.settings.day_hours) {
        return Err(CoreError::Validation(
            "snapshot settings.dayHours must be between 1 and 24".to_string(),
        ));
    }
    if !matches!(payload.settings.theme.as_str(), "light" | "dark" | "system") {
        return Err(CoreError::Validation(format!(
            "invalid snapshot theme '{}'",
            payload.settings.theme
        )));
    }
    if !is_valid_surface(&payload.settings.surface) {
        return Err(CoreError::Validation(format!(
            "invalid snapshot surface '{}'",
            payload.settings.surface
        )));
    }
    if !matches!(
        payload.settings.density.as_str(),
        "comfortable" | "compact" | "clean" | "modern"
    ) {
        return Err(CoreError::Validation(format!(
            "invalid snapshot density '{}'",
            payload.settings.density
        )));
    }
    if let Some(url) = payload.settings.ai_ollama_url.as_deref().map(str::trim)
        && !url.is_empty()
        && !is_valid_loopback_ollama_url(url)
    {
        return Err(CoreError::Validation(
            "invalid snapshot aiOllamaUrl".to_string(),
        ));
    }

    let mut week_ids = HashSet::new();
    for w in &payload.weeks {
        if w.id.trim().is_empty() {
            return Err(CoreError::Validation("snapshot week has empty id".into()));
        }
        if w.start_date != ICEBOX_START_DATE {
            parse_iso_date(&w.start_date)?;
        }
        week_ids.insert(w.id.as_str());
    }
    for g in &payload.goals {
        if g.id.trim().is_empty() || g.name.trim().is_empty() {
            return Err(CoreError::Validation(
                "snapshot goal has empty id or name".into(),
            ));
        }
    }
    let mut block_ids = HashSet::new();
    for b in &payload.blocks {
        if b.id.trim().is_empty() || b.text_md.trim().is_empty() {
            return Err(CoreError::Validation(
                "snapshot block has empty id or text".into(),
            ));
        }
        if !week_ids.contains(b.week_id.as_str()) {
            return Err(CoreError::Validation(format!(
                "snapshot block '{}' references missing week '{}'",
                b.id, b.week_id
            )));
        }
        let _ = DayKey::parse(&b.day_key)?;
        if let Some(ed) = b.event_day.as_deref() {
            let _ = DayKey::parse(ed)?;
        }
        let _ = BlockKind::parse(&b.kind)?;
        if b.minutes.is_some_and(|m| !(0..=1440).contains(&m)) {
            return Err(CoreError::Validation(format!(
                "snapshot block '{}' has out-of-range minutes",
                b.id
            )));
        }
        if b.carries < 0 {
            return Err(CoreError::Validation(format!(
                "snapshot block '{}' has negative carries",
                b.id
            )));
        }
        block_ids.insert(b.id.as_str());
    }
    for r in &payload.routines {
        if r.id.trim().is_empty() || r.text_md.trim().is_empty() || r.days.is_empty() {
            return Err(CoreError::Validation(
                "snapshot routine is incomplete".into(),
            ));
        }
        if r.days.contains(&DayKey::Notes) {
            return Err(CoreError::Validation(
                "snapshot routine cannot target Notes".into(),
            ));
        }
    }
    for p in &payload.workback_plans {
        if p.id.trim().is_empty()
            || p.name.trim().is_empty()
            || !matches!(p.mode.as_str(), "workback" | "forward")
        {
            return Err(CoreError::Validation(
                "snapshot workback plan is invalid".into(),
            ));
        }
        parse_iso_date(&p.anchor_date)?;
        for h in &p.holiday_dates {
            parse_iso_date(h)?;
        }
        for s in &p.steps {
            if s.id.trim().is_empty() || s.step_key.trim().is_empty() || s.name.trim().is_empty() {
                return Err(CoreError::Validation(
                    "snapshot workback step is incomplete".into(),
                ));
            }
        }
    }
    for l in &payload.external_links {
        if let Some(url) = l.external_url.as_deref() {
            let _ = sanitize_external_url(url)?;
        }
    }
    let _ = block_ids;
    Ok(())
}

/// Validate `json_text` as a Kuro Fetch JSON snapshot and atomically replace database state inside
/// one `BEGIN IMMEDIATE` transaction, creating a pre-restore safety backup when `backup_dir` is provided.
pub fn restore_from_json_snapshot(
    conn: &mut Connection,
    json_text: &str,
    backup_dir: Option<&Path>,
) -> Result<BackupInfo, CoreError> {
    let payload: SnapshotPayload = serde_json::from_str(json_text)
        .map_err(|e| CoreError::Validation(format!("invalid JSON snapshot: {e}")))?;
    validate_snapshot(&payload)?;

    let safety = match backup_dir {
        Some(dir) => create_safety_backup(conn, dir)?,
        None => BackupInfo {
            path: String::new(),
            bytes: 0,
            pruned_count: 0,
        },
    };

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "DELETE FROM external_links;
         DELETE FROM workback_step_blocks;
         DELETE FROM workback_steps;
         DELETE FROM workback_plans;
         DELETE FROM block_search;
         DELETE FROM blocks;
         DELETE FROM routines;
         DELETE FROM goals;
         DELETE FROM weeks;
         DELETE FROM undo_log;
         DELETE FROM settings;",
    )?;

    let now = next_hlc();
    let density = match payload.settings.density.as_str() {
        "clean" => "comfortable",
        "modern" => "compact",
        other => other,
    };
    let mut settings_pairs: Vec<(&str, String)> = vec![
        ("theme", payload.settings.theme),
        ("density", density.to_string()),
        ("surface", payload.settings.surface),
        ("day_hours", payload.settings.day_hours.to_string()),
        (
            "capture_shortcut",
            if payload.settings.capture_shortcut.trim().is_empty() {
                DEFAULT_CAPTURE_SHORTCUT.to_string()
            } else {
                payload.settings.capture_shortcut
            },
        ),
        (
            "calendar_auto_sync",
            payload.settings.calendar_auto_sync.to_string(),
        ),
        (
            "hide_meeting_times",
            payload.settings.hide_meeting_times.to_string(),
        ),
        ("sound_effects", payload.settings.sound_effects.to_string()),
    ];
    for (k, val) in [
        ("obsidian_dir", payload.settings.obsidian_dir),
        (
            "obsidian_export_subdir",
            payload
                .settings
                .obsidian_export_subdir
                .and_then(|v| normalize_obsidian_export_subdir(&v).ok()),
        ),
        ("ai_provider", payload.settings.ai_provider),
        ("ai_model", payload.settings.ai_model),
        ("ai_ollama_url", payload.settings.ai_ollama_url),
    ] {
        if let Some(v) = val.filter(|s| !s.trim().is_empty()) {
            settings_pairs.push((k, v));
        }
    }
    for (k, v) in settings_pairs {
        tx.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
            params![k, v, now],
        )?;
    }

    let mut goal_ids = HashSet::new();
    for g in &payload.goals {
        let clocks = merge_field_clocks("{}", &[("name", &g.updated_at), ("hue", &g.updated_at)]);
        tx.execute(
            "INSERT INTO goals (id, name, hue, archived, updated_at, field_clocks, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![
                g.id,
                g.name.trim(),
                g.hue.rem_euclid(6),
                i64::from(g.archived),
                g.updated_at,
                clocks
            ],
        )?;
        goal_ids.insert(g.id.as_str());
    }

    for r in &payload.routines {
        let days_csv = r
            .days
            .iter()
            .map(|d| d.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let gid = r.goal_id.as_deref().filter(|id| goal_ids.contains(id));
        tx.execute(
            "INSERT INTO routines (id, text_md, days_csv, minutes, goal_id, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![
                r.id,
                r.text_md.trim(),
                days_csv,
                r.minutes,
                gid,
                r.updated_at
            ],
        )?;
    }

    for w in &payload.weeks {
        let clocks = merge_field_clocks(
            "{}",
            &[
                ("intention", &w.updated_at),
                ("reviewed", &w.updated_at),
                ("reflection_md", &w.updated_at),
            ],
        );
        tx.execute(
            "INSERT INTO weeks (id, start_date, intention, reviewed, reflection_md, updated_at, field_clocks, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
            params![
                w.id,
                w.start_date,
                w.intention,
                i64::from(w.reviewed),
                crate::reflection::normalize_reflection(&w.reflection_md),
                w.updated_at,
                clocks
            ],
        )?;
    }

    let mut live_blocks = HashSet::new();
    for b in &payload.blocks {
        let day = DayKey::parse(&b.day_key)?;
        let event_day = b
            .event_day
            .as_deref()
            .map(DayKey::parse)
            .transpose()?
            .map(|d| d.as_str().to_string());
        let kind = BlockKind::parse(&b.kind)?;
        let gid = b.goal_id.as_deref().filter(|id| goal_ids.contains(id));
        let mut clock_pairs: Vec<(&str, &str)> =
            vec![("text_md", &b.updated_at), ("day_key", &b.updated_at)];
        if b.user_edited_text {
            clock_pairs.push(("user_edited_text", &b.updated_at));
        }
        if b.user_edited_minutes {
            clock_pairs.push(("user_edited_minutes", &b.updated_at));
        }
        if b.user_moved_day {
            clock_pairs.push(("user_moved_day", &b.updated_at));
        }
        let clocks = merge_field_clocks("{}", &clock_pairs);
        tx.execute(
            "INSERT INTO blocks
                (id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at, event_day, prep_for)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, NULL, ?13, ?14)",
            params![
                b.id,
                b.week_id,
                day.as_str(),
                kind.as_str(),
                b.text_md.trim(),
                i64::from(b.done),
                b.minutes,
                b.carries,
                gid,
                b.sort_key,
                b.updated_at,
                clocks,
                event_day,
                b.prep_for,
            ],
        )?;
        upsert_fts(&tx, &b.id, b.text_md.trim())?;
        live_blocks.insert(b.id.as_str());
    }

    for p in &payload.workback_plans {
        let holidays_csv = p.holiday_dates.join(",");
        let clocks = merge_field_clocks(
            "{}",
            &[("name", &p.updated_at), ("anchor_date", &p.updated_at)],
        );
        tx.execute(
            "INSERT INTO workback_plans (id, name, anchor_date, mode, holidays_csv, updated_at, field_clocks, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
            params![
                p.id,
                p.name,
                p.anchor_date,
                p.mode,
                holidays_csv,
                p.updated_at,
                clocks
            ],
        )?;
        for (idx, s) in p.steps.iter().enumerate() {
            let deps_csv = s.depends_on.join(",");
            let linked = s
                .linked_block_id
                .as_deref()
                .filter(|id| live_blocks.contains(id));
            let s_clocks = merge_field_clocks("{}", &[("name", &p.updated_at)]);
            tx.execute(
                "INSERT INTO workback_steps
                    (id, plan_id, step_key, name, estimate_hours, depends_on_csv, linked_block_id, sort_order, updated_at, field_clocks, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL)",
                params![
                    s.id,
                    p.id,
                    s.step_key,
                    s.name,
                    s.estimate_hours,
                    deps_csv,
                    linked,
                    idx as i64,
                    p.updated_at,
                    s_clocks
                ],
            )?;
            if let Some(block_id) = linked {
                tx.execute(
                    "INSERT OR IGNORE INTO workback_step_blocks (step_id, block_id, slice_index, schedule_hlc)
                     VALUES (?1, ?2, 0, ?3)",
                    params![s.id, block_id, p.updated_at],
                )?;
            }
        }
    }

    for l in &payload.external_links {
        if !live_blocks.contains(l.block_id.as_str()) {
            continue;
        }
        let clocks = merge_field_clocks("{}", &[("block_id", &l.updated_at)]);
        tx.execute(
            "INSERT INTO external_links
                (id, block_id, connector_id, source_kind, source_label, external_id, external_url, synced_at, updated_at, field_clocks)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                l.id,
                l.block_id,
                l.connector_id,
                l.source_kind,
                l.source_label,
                l.external_id,
                l.external_url,
                l.synced_at,
                l.updated_at,
                clocks,
            ],
        )?;
    }

    tx.commit()?;
    let _ = migrate_legacy_obsidian_dir(conn);
    Ok(safety)
}
