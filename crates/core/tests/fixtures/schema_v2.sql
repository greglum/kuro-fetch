-- Kuro Fetch schema before migration v3. Keep this upgrade fixture frozen.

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

INSERT INTO schema_migrations (version, name, checksum, applied_at) VALUES
    (1, '0001_phase1_week_core', 'v1-strict-hlc-fts5', '2030-01-01'),
    (2, '0002_routines_and_undo', 'v2-routines-undo-strict', '2030-01-02');
