# Kuro Fetch Architecture & Product Specification

Status: Active (Apple-Native SwiftUI + UniFFI Architecture)
Architecture: Pure-Rust SQLite Core (`kuro-fetch-core`) + Shared Rust Runtime (`kuro-fetch-runtime`) + UniFFI `0.33.0` (`kuro-fetch-ffi`) + Shared Swift 6.0 Kit (`Packages/KuroFetchKit`) + macOS 15 SwiftUI App (`apps/apple`) + Stdio MCP Server (`kuro-fetch-mcp`)

## 1. Product Center of Gravity

Kuro Fetch is an independent, local-first Apple weekly planner and agent-accessible work bench.

- **Two-band architectural week workspace:** Five focused weekday columns (Monday through Friday) across the primary band (`5 -> 3 -> 2 -> 1`), paired with a lower Triage & Weekend shelf (Notes & Carry-ins alongside Weekend) and an explicit **Week objective** callout plus per-day stacked capacity meters (meetings vs tasks against configurable `dayHours`, defaulting to 8h).
- **Today execution cockpit, persisted Workback plans, Ask Kuro & Smart Capture:** A dedicated **Today** view pairs today's open items with a local focus timer and preview-and-confirm **Close Day** triage; **Workback** plans persist in SQLite (`workback_plans` / `workback_steps`) and schedule around booked meetings into linked week blocks; **Ask Kuro** (`Shift+Cmd+A`) connects the user's own local CLIs (`claude`, `codex`, `agy`, `grok`) or loopback Ollama into `plan_batch` preview-and-confirm batches; and **Quick Capture** parses shorthand syntax (`today`, `tomorrow`, `next mon`, `#goal`, trailing durations, kind prefixes).
- **Live Human + AI Activity Log:** Block mutations written to `undo_log` (block adds/edits/toggles/moves/deletes, `quick_capture`, `close_day`, `schedule_workback_plan`, and `apply_plan_batch`) record the initiating actor (`desktop`, `mcp:<client>`, or `ai:<provider>`), allowing selective inspection and conflict-guarded revert across all writers.
- **Explicit carry-over, never silent rescheduling:** Rolling into a new week copies unfinished weekday to-dos into the target week's `Notes` bucket with deterministic IDs and an incrementing `carries` staleness count.
- **Human and AI agents share one SQLite truth:** Every mutation runs through `kuro-fetch-core` over a single local SQLite WAL database (`journal_mode = WAL`, `BEGIN IMMEDIATE`). Both `Kuro Fetch.app` and the bundled 36-tool `kuro-fetch-mcp` binary read and write that database directly with zero background daemons.

## 2. Workspace Layout & Hard Boundaries

- `crates/core` (`kuro-fetch-core`): Pure Rust SQLite (`rusqlite` bundled WAL + `STRICT` tables + FTS5) domain engine.
  - **Zero Tauri / Zero UniFFI coupling:** Enforced in `./scripts/verify.sh` via `cargo tree`.
  - **Native core + UniFFI facade separation:** `crates/core` exposes native Rust domain types and helpers, while `crates/ffi` owns the UniFFI-safe exported records, enums, errors, and methods (enforced by `crates/ffi/tests/export_boundary.rs`).
- `crates/runtime` (`kuro-fetch-runtime`): Tauri-free shared runtime managing thread-safe `Store` access, one-shot CLI & loopback Ollama planner execution with synchronized `AiProcessState` cancellation/shutdown, backup rotation, URL scheme validation (`https`, `http`, `mailto`, `obsidian://open?`), and `kuro-fetch-mcp` setup instructions.
- `crates/ffi` (`kuro-fetch-ffi`): Thin UniFFI `0.33.0` static library facade exporting `KuroEngine` (`reserve_ai_run`, cancellable `run_ai_plan`, `cancel_ai_plan`, terminal `shutdown_ai`, plus full week/task/workback/activity/snapshot surface) built via `./scripts/build-apple.sh` into `Packages/KuroFetchKit/Frameworks/KuroFetchFFI.xcframework`.
- `crates/mcp` (`kuro-fetch-mcp`): Standalone stdio JSON-RPC 2.0 MCP server (`kuro-fetch-mcp [--db <path>] [--actor <label>]`) exposing 36 tools directly to AI coding tools.
- `Packages/KuroFetchKit`: Shared Swift `6.0` package (`macOS(.v15)`, `iOS(.v18)`) pinning `Shelfwake` `v0.1.0`. Links `KuroFetchFFI.xcframework` on macOS only, renders views/modals via pure SwiftUI (`zero WebKit`), decouples storage via `KuroStoreClient` (`LiveFFIStoreClient` + `FixtureStoreClient`), and includes `FoundationTests`, `LiveStoreIntegrationTests`, and `WorkbackAndViewLogicTests`.
- `apps/apple`: XcodeGen (`project.yml`) macOS desktop host split into the `KuroFetch` app binary (bundling `kuro-fetch-mcp`), `KuroFetchTests`, and `KuroFetchUI` (`KuroFetchUITests`). Owns AppKit `AppDelegate`, menu bar status item, Carbon global capture hotkey, `EventKit` calendar sync (preserving `ek:<eventId>:<occurrenceStart>`), native open/save panels, `BenchRecorder`, and headless `--harness` snapshot capture.

## 3. Concurrent Multi-Writer Safety & Data Model

- **SQLite pragmas & transactional discipline:** `journal_mode = WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, and `busy_timeout = 5000`. Live domain writes start via `schema::begin_write` (`BEGIN IMMEDIATE`, checked by `./scripts/verify.sh` across `rusqlite` transaction starts in `crates/core/src`), while designated read snapshots (`backup`, `list_activity_filtered`, `list_workback_plans`, `plan_with_calendar`, and `close_day` preview) stay deferred/unchecked (`close_day` confirmation uses `begin_write`).
- **Field-scoped mutations & clocks:** Writes update only targeted columns and merge Hybrid Logical Clock timestamps into `field_clocks` JSON maps on clocked domain tables (`weeks`, `goals`, `blocks`, `workback_plans`, `workback_steps` via `update_block_text`, `toggle_todo`, `move_block`, `set_block_goal`, `set_block_minutes`, `delete_block`, workback CRUD/scheduling, and single-transaction `apply_plan_batch`). Untouched inline SwiftUI editors record initial draft identity so background MCP updates are never overwritten on blur.
- **Live external refresh:** `LiveFFIStoreClient` dispatches quick store ops on a dedicated serial queue (`storeQueue`), polls `PRAGMA data_version`, and runs long-lived AI provider calls off-store on `aiQueue` with synchronous `reserve_ai_run()` ticket reservation and mutex-guarded process-group shutdown.
- **Migration stability & legacy data preservation:**
  - Migrations v1-v4 remain immutable and checksum-verified.
  - First-run adoption copies `~/Library/Application Support/com.greglum.weekmark/weekmark.db` atomically via `VACUUM INTO` without mutating the source file.
  - Existing `wm-icebox` and `wm-*` deterministic IDs and Obsidian Markdown export sentinels remain supported.
  - Pre-open launch validation enforces isolated `KURO_FETCH_DB` outside `~/Library/Application Support` or `--seed-fixture` for `--harness`, benchmark runs (`KURO_FETCH_BENCH_LOG`, `KURO_FETCH_BENCH_EXIT=1`), `KURO_FETCH_AUTOMATION=1`, and any explicit `KURO_FETCH_DB` override under XCTest (while preserving implicit XCTest `FixtureStoreClient` when unset).

## 4. MCP Tool Surface (`kuro-fetch-mcp`)

Standalone stdio JSON-RPC 2.0 server exposing 36 tools across planning, review, scheduling, activity, goals, and export:

- **Week & Blocks:** `get_week`, `set_intention`, `add_block`, `update_block_text`, `toggle_todo`, `move_block`, `set_block_goal`, `set_block_minutes`, `delete_block`, `search_blocks`, `trigger_rollover`, `quick_capture`
- **Undo, Activity, Goals & Routines:** `undo_last`, `redo_last`, `undo_activity_entry`, `list_activity`, `create_goal`, `list_routines`, `add_routine`, `delete_routine`
- **Backlog & Review:** `list_icebox`, `add_icebox_item`, `move_block_to_week`, `goal_balance`, `get_stale_items`, `close_day`, `mine_week_digest`, `list_archived_weeks`
- **Calendars, Workback & Export:** `import_ics`, `plan_workback`, `list_workback_plans`, `save_workback_plan`, `delete_workback_plan`, `schedule_workback_plan`, `export_week_markdown` (vault-restricted when writing to disk), `export_json_snapshot`

## 5. Verification Gates

Run `./scripts/verify.sh` as the canonical local and CI entrypoint before committing (line cap `<= 500` across `crates/`, `Packages/KuroFetchKit/Sources/` excl. `Generated/`, and `apps/apple/Sources/`). Note that `./scripts/verify.sh` executes the Rust workspace suite, Swift package tests, iOS Simulator build, macOS host XCTest bundle (`KuroFetchTests`) against an isolated temp DB, and bundled Release `.app` / `kuro-fetch-mcp` checks, whereas the XCUITest scheme (`KuroFetchUI` / `KuroFetchUITests`) is verified via `build-for-testing` compilation rather than headless GUI execution.
