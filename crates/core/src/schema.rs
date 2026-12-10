use rusqlite::{Connection, OptionalExtension, params};
use std::path::PathBuf;

use crate::model::CoreError;

pub const CURRENT_SCHEMA_VERSION: i64 = 7;

const MIGRATION_V1_NAME: &str = "0001_phase1_week_core";
const MIGRATION_V1_CHECKSUM: &str = "v1-strict-hlc-fts5";

const MIGRATION_V2_NAME: &str = "0002_routines_and_undo";
const MIGRATION_V2_CHECKSUM: &str = "v2-routines-undo-strict";

const MIGRATION_V1_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    checksum TEXT NOT NULL,
    applied_at TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS weeks (
    id TEXT PRIMARY KEY,
    start_date TEXT NOT NULL UNIQUE,
    intention TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL,
    field_clocks TEXT NOT NULL DEFAULT '{}',
    deleted_at TEXT
) STRICT;

CREATE TABLE IF NOT EXISTS goals (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    hue INTEGER NOT NULL DEFAULT 0,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_at TEXT NOT NULL,
    field_clocks TEXT NOT NULL DEFAULT '{}',
    deleted_at TEXT
) STRICT;

CREATE TABLE IF NOT EXISTS blocks (
    id TEXT PRIMARY KEY,
    week_id TEXT NOT NULL REFERENCES weeks(id) ON DELETE CASCADE,
    day_key TEXT NOT NULL CHECK (day_key IN ('mon','tue','wed','thu','fri','weekend','notes')),
    kind TEXT NOT NULL CHECK (kind IN ('todo','text','event')),
    text_md TEXT NOT NULL,
    done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
    minutes INTEGER CHECK (minutes IS NULL OR minutes >= 0),
    carries INTEGER NOT NULL DEFAULT 0 CHECK (carries >= 0),
    goal_id TEXT REFERENCES goals(id) ON DELETE SET NULL,
    sort_key TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    field_clocks TEXT NOT NULL DEFAULT '{}',
    deleted_at TEXT
) STRICT;

CREATE INDEX IF NOT EXISTS idx_blocks_week_day_sort
    ON blocks(week_id, day_key, sort_key)
    WHERE deleted_at IS NULL;

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE VIRTUAL TABLE IF NOT EXISTS block_search USING fts5(
    block_id UNINDEXED,
    text_md,
    tokenize = 'unicode61 remove_diacritics 2'
);
"#;

const MIGRATION_V2_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS routines (
    id TEXT PRIMARY KEY,
    text_md TEXT NOT NULL,
    days_csv TEXT NOT NULL,
    minutes INTEGER CHECK (minutes IS NULL OR minutes >= 0),
    goal_id TEXT REFERENCES goals(id) ON DELETE SET NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
) STRICT;

CREATE TABLE IF NOT EXISTS undo_log (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    label TEXT NOT NULL,
    before_json TEXT NOT NULL,
    after_json TEXT NOT NULL,
    undone INTEGER NOT NULL DEFAULT 0 CHECK (undone IN (0, 1)),
    created_at TEXT NOT NULL
) STRICT;

INSERT OR IGNORE INTO settings (key, value, updated_at)
VALUES ('look', 'clean', '2026-01-01T00:00:00Z');
"#;

const MIGRATION_V3_NAME: &str = "0003_workback_plans_and_activity";
const MIGRATION_V3_CHECKSUM: &str = "v3-workback-plans-actor";
const MIGRATION_V3_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS workback_plans (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    anchor_date TEXT NOT NULL,
    mode TEXT NOT NULL CHECK (mode IN ('workback','forward')),
    holidays_csv TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL,
    field_clocks TEXT NOT NULL DEFAULT '{}',
    deleted_at TEXT
) STRICT;

CREATE TABLE IF NOT EXISTS workback_steps (
    id TEXT PRIMARY KEY,
    plan_id TEXT NOT NULL REFERENCES workback_plans(id) ON DELETE CASCADE,
    step_key TEXT NOT NULL,
    name TEXT NOT NULL,
    estimate_hours INTEGER NOT NULL CHECK (estimate_hours >= 0),
    depends_on_csv TEXT NOT NULL DEFAULT '',
    linked_block_id TEXT REFERENCES blocks(id) ON DELETE SET NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    field_clocks TEXT NOT NULL DEFAULT '{}',
    deleted_at TEXT
) STRICT;

CREATE INDEX IF NOT EXISTS idx_workback_steps_plan
    ON workback_steps(plan_id, sort_order) WHERE deleted_at IS NULL;

ALTER TABLE undo_log ADD COLUMN actor TEXT NOT NULL DEFAULT 'unknown';
"#;

const MIGRATION_V4_NAME: &str = "0004_workback_step_blocks";
const MIGRATION_V4_CHECKSUM: &str = "v4-workback-step-blocks-hlc";
/// Checksum of the pre-release v4 that lacked `schedule_hlc` and the v3 backfill.
const MIGRATION_V4_PRERELEASE_CHECKSUM: &str = "v4-workback-step-blocks";
/// Links v3 steps to their single scheduled block (stamped with the step's clock).
const MIGRATION_V4_BACKFILL_SQL: &str = r#"
INSERT OR IGNORE INTO workback_step_blocks (step_id, block_id, slice_index, schedule_hlc)
SELECT id, linked_block_id, 0, updated_at
FROM workback_steps
WHERE linked_block_id IS NOT NULL AND deleted_at IS NULL;
"#;
/// Every block a scheduled step was split into, so deleting one slice never unlinks the step.
/// `schedule_hlc` names the scheduling pass that created the slice, so undo can refuse to
/// resurrect a slice that a newer pass replaced.
const MIGRATION_V4_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS workback_step_blocks (
    step_id TEXT NOT NULL REFERENCES workback_steps(id) ON DELETE CASCADE,
    block_id TEXT NOT NULL REFERENCES blocks(id) ON DELETE CASCADE,
    slice_index INTEGER NOT NULL DEFAULT 0,
    schedule_hlc TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (step_id, block_id)
) STRICT;
CREATE INDEX IF NOT EXISTS idx_workback_step_blocks_step
    ON workback_step_blocks(step_id, slice_index);
"#;

const MIGRATION_V5_NAME: &str = "0005_external_links";
const MIGRATION_V5_CHECKSUM: &str = "v5-external-links-strict";
const MIGRATION_V5_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS external_links (
    id TEXT PRIMARY KEY,
    block_id TEXT NOT NULL REFERENCES blocks(id) ON DELETE CASCADE,
    connector_id TEXT NOT NULL,
    source_kind TEXT NOT NULL,
    source_label TEXT NOT NULL DEFAULT '',
    external_id TEXT NOT NULL,
    external_url TEXT,
    synced_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    field_clocks TEXT NOT NULL DEFAULT '{}',
    UNIQUE(connector_id, external_id)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_external_links_block
    ON external_links(block_id);
"#;

const MIGRATION_V6_NAME: &str = "0006_review_and_calendar_fields";
const MIGRATION_V6_CHECKSUM: &str = "v6-review-calendar-strict";
const MIGRATION_V6_SQL: &str = r#"
ALTER TABLE weeks ADD COLUMN reviewed INTEGER NOT NULL DEFAULT 0 CHECK (reviewed IN (0, 1));
ALTER TABLE blocks ADD COLUMN event_day TEXT;
ALTER TABLE blocks ADD COLUMN prep_for TEXT;
"#;

const MIGRATION_V7_NAME: &str = "0007_week_reflection";
const MIGRATION_V7_CHECKSUM: &str = "v7-week-reflection-strict";
const MIGRATION_V7_SQL: &str = r#"
ALTER TABLE weeks ADD COLUMN reflection_md TEXT NOT NULL DEFAULT '';
"#;

const MIGRATIONS: [(i64, &str, &str, &str); 7] = [
    (
        1,
        MIGRATION_V1_NAME,
        MIGRATION_V1_CHECKSUM,
        MIGRATION_V1_SQL,
    ),
    (
        2,
        MIGRATION_V2_NAME,
        MIGRATION_V2_CHECKSUM,
        MIGRATION_V2_SQL,
    ),
    (
        3,
        MIGRATION_V3_NAME,
        MIGRATION_V3_CHECKSUM,
        MIGRATION_V3_SQL,
    ),
    (
        4,
        MIGRATION_V4_NAME,
        MIGRATION_V4_CHECKSUM,
        MIGRATION_V4_SQL,
    ),
    (
        5,
        MIGRATION_V5_NAME,
        MIGRATION_V5_CHECKSUM,
        MIGRATION_V5_SQL,
    ),
    (
        6,
        MIGRATION_V6_NAME,
        MIGRATION_V6_CHECKSUM,
        MIGRATION_V6_SQL,
    ),
    (
        7,
        MIGRATION_V7_NAME,
        MIGRATION_V7_CHECKSUM,
        MIGRATION_V7_SQL,
    ),
];

/// Configure mandatory WAL, foreign-key, and multi-process contention pragmas.
pub fn apply_pragmas(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

/// Open an immediate write transaction so writers fail fast or wait on `busy_timeout` upfront.
pub(crate) fn begin_write(conn: &mut Connection) -> rusqlite::Result<rusqlite::Transaction<'_>> {
    conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
}

/// Apply ordered schema migrations transactionally and verify checksum integrity.
pub fn migrate(conn: &mut Connection) -> Result<(), CoreError> {
    let tx = begin_write(conn)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            checksum TEXT NOT NULL,
            applied_at TEXT NOT NULL
        ) STRICT;",
    )?;

    for (version, name, checksum, sql) in MIGRATIONS {
        let existing: Option<String> = tx
            .query_row(
                "SELECT checksum FROM schema_migrations WHERE version = ?1",
                params![version],
                |row| row.get(0),
            )
            .optional()?;

        match existing {
            Some(chk) if chk == checksum => {}
            Some(chk) if version == 4 && chk == MIGRATION_V4_PRERELEASE_CHECKSUM => {
                tx.execute_batch(
                    "ALTER TABLE workback_step_blocks
                     ADD COLUMN schedule_hlc TEXT NOT NULL DEFAULT '';",
                )?;
                tx.execute_batch(MIGRATION_V4_BACKFILL_SQL)?;
                tx.execute(
                    "UPDATE schema_migrations SET checksum = ?1 WHERE version = 4",
                    params![checksum],
                )?;
            }
            Some(other) => {
                return Err(CoreError::Database(format!(
                    "migration v{version} checksum mismatch: expected {checksum}, found {other}"
                )));
            }
            None => {
                tx.execute_batch(sql)?;
                if version == 4 {
                    tx.execute_batch(MIGRATION_V4_BACKFILL_SQL)?;
                }
                let now = chrono::Utc::now().to_rfc3339();
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, checksum, applied_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![version, name, checksum, now],
                )?;
                if version == 1 {
                    tx.execute(
                        "INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES
                            ('theme', 'system', ?1),
                            ('density', 'comfortable', ?1),
                            ('day_hours', '8', ?1)",
                        params![now],
                    )?;
                }
            }
        }
    }

    tx.commit()?;
    Ok(())
}

/// Resolve the default macOS local database path
/// (`~/Library/Application Support/com.greglum.kuro-fetch/kuro-fetch.db`), honoring `KURO_FETCH_DB`
/// when set. On first use it adopts a database left by Weekmark and propagates copy errors so a
/// transient failure never initializes a silent blank database.
pub fn resolve_default_db_path() -> Result<PathBuf, CoreError> {
    if let Ok(override_path) = std::env::var("KURO_FETCH_DB")
        && !override_path.trim().is_empty()
    {
        return Ok(PathBuf::from(override_path));
    }
    let support = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_string()))
        .join("Library")
        .join("Application Support");
    let path = support.join("com.greglum.kuro-fetch").join("kuro-fetch.db");
    let legacy = support.join("com.greglum.weekmark").join("weekmark.db");
    if !path.exists() && legacy.exists() {
        adopt_legacy_db(&legacy, &path)?;
    }
    Ok(path)
}

/// Backward-compatible wrapper around [`resolve_default_db_path`].
pub fn default_db_path() -> PathBuf {
    match resolve_default_db_path() {
        Ok(path) => path,
        Err(e) => {
            eprintln!("kuro-fetch: failed to prepare default database: {e}");
            PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_string()))
                .join("Library")
                .join("Application Support")
                .join("com.greglum.kuro-fetch")
                .join("kuro-fetch.db")
        }
    }
}

/// `VACUUM INTO` writes one consistent file that includes pages still in the legacy WAL. It
/// writes a private temp file first, then links it into place without replacing a database that
/// another process (the MCP server, say) created meanwhile. The final path never holds a partial
/// copy.
fn adopt_legacy_db(legacy: &std::path::Path, target: &std::path::Path) -> Result<(), CoreError> {
    let io = |e: std::io::Error| CoreError::Io(e.to_string());
    let dir = target
        .parent()
        .ok_or_else(|| CoreError::Io("database path has no folder".into()))?;
    std::fs::create_dir_all(dir).map_err(io)?;
    let tmp = dir.join(format!(".kuro-fetch-adopt-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let copied = (|| {
        let conn = Connection::open_with_flags(legacy, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy().as_ref()])?;
        Ok::<_, CoreError>(())
    })();
    let linked = copied.and_then(|()| match std::fs::hard_link(&tmp, target) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(io(e)),
    });
    let _ = std::fs::remove_file(&tmp);
    linked
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn apply_pragmas_and_begin_write_enforce_wal_timeout_and_immediate_lock() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pragmas.db");

        let mut c1 = Connection::open(&path).expect("open c1");
        c1.busy_timeout(Duration::from_millis(0))
            .expect("clear default rusqlite timeout");
        apply_pragmas(&c1).expect("apply pragmas c1");

        let mode: String = c1
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .expect("journal_mode");
        let timeout: i64 = c1
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .expect("busy_timeout");
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        assert_eq!(timeout, 5000);

        let mut c2 = Connection::open(&path).expect("open c2");
        apply_pragmas(&c2).expect("apply pragmas c2");
        c2.busy_timeout(Duration::from_millis(0))
            .expect("zero timeout c2");

        let tx1 = begin_write(&mut c1).expect("c1 begin_write");
        let err = begin_write(&mut c2)
            .expect_err("c2 immediate write must conflict immediately while c1 holds write lock");
        assert!(
            matches!(
                err,
                rusqlite::Error::SqliteFailure(e, _)
                    if e.code == rusqlite::ErrorCode::DatabaseBusy
                        || e.code == rusqlite::ErrorCode::DatabaseLocked
            ),
            "unexpected error under Immediate lock contention: {err:?}"
        );
        drop(tx1);
    }
}
