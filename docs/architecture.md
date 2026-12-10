# Kuro Fetch Architecture & Product Specification

Status: Active (Standalone Kuro Fetch Architecture)
Architecture: Shared Pure-Rust SQLite Core (`kuro-fetch-core`) + Tauri 2 macOS Desktop (`apps/desktop`) + Stdio MCP Server (`kuro-fetch-mcp`) + Future Native SwiftUI iOS via UniFFI

## 1. Product Center of Gravity

Kuro Fetch is an independent, local-first macOS weekly planning cockpit and agent-accessible work bench.

- **Two-band architectural week workspace:** Five focused weekday columns (Monday through Friday) across the primary band, paired with a lower Triage & Weekend shelf (Notes & Carry-ins alongside Weekend) and an explicit **Week objective** callout plus per-day stacked capacity meters (meetings vs tasks against configurable `dayHours`, defaulting to 8h).
- **Today execution cockpit, persisted Workback plans, Ask Kuro & Smart Capture:** A dedicated **Today** view pairs today's open items with a local focus timer and preview-and-confirm **Close Day** triage; **Workback** plans persist in SQLite (`workback_plans` / `workback_steps`) and schedule around booked meetings into linked week blocks; **Ask Kuro** (`Shift+Cmd+A`) connects the user's own local CLIs (`claude`, `codex`, `agy`, `grok`) or loopback Ollama into `plan_batch` preview-and-confirm batches; and **Quick Capture** parses shorthand syntax (`today`, `tomorrow`, `next mon`, `#goal`, trailing durations, kind prefixes).
- **Live Human + AI Activity Log:** Block mutations written to `undo_log` (block adds/edits/toggles/moves/deletes, `quick_capture`, `close_day`, `schedule_workback_plan`, and `apply_plan_batch`) record the initiating actor (`desktop`, `mcp:<client>`, or `ai:<provider>`), allowing selective inspection and conflict-guarded revert across all writers. Saving or deleting Workback plan definitions updates `workback_plans` and `workback_steps` directly without `undo_log` entries.
- **Explicit carry-over, never silent rescheduling:** Rolling into a new week copies unfinished weekday to-dos into the target week's `Notes` bucket with deterministic IDs and an incrementing `carries` staleness count so the user decides what stays, moves, or retires to Backlog.
- **Human and AI agents share one SQLite truth:** Every mutation runs through `kuro-fetch-core` over a single local SQLite WAL database. Both the macOS desktop app (`kuro-fetch-desktop`) and the headless stdio MCP server (`kuro-fetch-mcp`) read and write that database directly without a background daemon or network sync bottleneck.

## 2. Workspace Layout & Hard Boundaries

- `crates/core` (`kuro-fetch-core`): Pure Rust SQLite (`rusqlite` bundled WAL + `STRICT` tables + FTS5) domain engine.
  - **Zero Tauri coupling:** Verified in `scripts/verify.sh` via `cargo tree -p kuro-fetch-core -i tauri`.
  - **UniFFI-safe domain models:** Domain structs/enums (`crates/core/src/model.rs`) use owned, flat types (`String`, `i64`, `bool`, `Vec`, `Option`, flat `thiserror` `CoreError`; no lifetimes, generics, or `serde_json::Value`) ready to wrap in a thin UniFFI facade crate (`crates/ffi`).
- `crates/mcp` (`kuro-fetch-mcp`): Standalone stdio JSON-RPC 2.0 MCP server (`kuro-fetch-mcp [--db <path>] [--actor <label>]`, e.g., `--actor mcp:codex`) exposing the week, task, routine, backlog, review, workback, search, undo, goal, and snapshot surface directly to AI tools. Explicit `--actor` values are stored as given (trimmed, max 48 characters; keep the `mcp:` prefix to preserve violet AI attribution and external-activity notices); otherwise `initialize` clients are attributed as `mcp:<client>`.
- `apps/desktop`: Tauri 2 + React 19 + TypeScript + Vite desktop client with EventKit calendar sync, `.ics` import, collision-safe Obsidian Markdown export, Rust-side one-shot CLI & loopback Ollama runner (`Ask Kuro` + `Settings`; `src-tauri/src/ai_process.rs` runs provider processes and `src-tauri/src/mcp_connect.rs` builds the MCP registration commands), and an in-memory browser fixture for automated UI testing (`pnpm --dir apps/desktop ui:matrix`).

## 3. Concurrent Multi-Writer Safety & Data Model

- **SQLite pragmas:** `journal_mode = WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, and `busy_timeout = 5000`.
- **Transactional writes:** Every database write executes inside `BEGIN IMMEDIATE`.
- **Field-scoped mutations & clocks:** Writes update only targeted columns and merge Hybrid Logical Clock timestamps into per-row `field_clocks` JSON maps (`update_block_text`, `toggle_todo`, `move_block`, `set_block_goal`, `set_block_minutes`, `delete_block`, and the single-transaction `apply_plan_batch`), preventing stale desktop state from clobbering concurrent `kuro-fetch-mcp` edits.
- **Live external refresh:** Desktop keeps a persistent `Store` connection and polls `PRAGMA data_version` on window focus and active interval so MCP commits appear immediately.
- **Migration stability & legacy data preservation:**
  - Migration v1 (`0001_phase1_week_core`) and v2 (`0002_routines_and_undo`) remain immutable and checksum-verified (`schema_migrations`).
  - Migration v3 (`0003_workback_plans_and_activity`) adds persisted `workback_plans` and `workback_steps` tables plus the `undo_log.actor` column.
  - Migration v4 (`0004_workback_step_blocks`) is additive and links Workback steps to the week blocks they schedule.
  - First-run adoption copies any existing `~/Library/Application Support/com.greglum.weekmark/weekmark.db` atomically via `VACUUM INTO` without mutating the source file.
  - Existing `wm-icebox` and `wm-*` deterministic row IDs and legacy `<!-- weekmark:summary:end -->` Markdown export sentinels remain supported so existing user databases and Obsidian notes stay intact.
- **Safe CommonMark rendering:** `blocks.text_md` stores inline CommonMark (`**bold**`, `*italic*`, `` `code` ``, `[label](url)`) parsed into React elements via `src/components/markdown.ts` with zero `dangerouslySetInnerHTML` or `innerHTML`. Trailing duration syntax (`2h`, `45m`, `1h30`) parses into `minutes` automatically on create and text edit.

## 4. MCP Tool Surface (`kuro-fetch-mcp`)

Standalone stdio JSON-RPC 2.0 server exposing 36 tools across planning, review, scheduling, activity, goals, and export:

- **Week & Blocks:** `get_week`, `set_intention`, `add_block`, `update_block_text`, `toggle_todo`, `move_block`, `set_block_goal`, `set_block_minutes`, `delete_block`, `search_blocks`, `trigger_rollover`, `quick_capture`
- **Undo, Activity, Goals & Routines:** `undo_last`, `redo_last`, `undo_activity_entry`, `list_activity`, `create_goal`, `list_routines`, `add_routine`, `delete_routine`
- **Backlog & Review:** `list_icebox`, `add_icebox_item`, `move_block_to_week`, `goal_balance`, `get_stale_items`, `close_day`, `mine_week_digest`, `list_archived_weeks`
- **Calendars, Workback & Export:** `import_ics`, `plan_workback`, `list_workback_plans`, `save_workback_plan`, `delete_workback_plan`, `schedule_workback_plan`, `export_week_markdown` (vault-restricted when writing to disk), `export_json_snapshot`

## 5. Verification Gates

Run `./scripts/verify.sh`:
1. Zero unsafe HTML sink guard (`dangerouslySetInnerHTML`, `innerHTML`/`outerHTML` assignment, `insertAdjacentHTML`, `document.write`) across `apps/desktop/src`
2. Source file line cap (`<= 500` lines across `.rs`, `.ts`, `.tsx`, `.css`, `.m`, and `apps/desktop/scripts/*.mjs`, including `src-tauri/build.rs`)
3. `pnpm --dir apps/desktop run typecheck`, `pnpm --dir apps/desktop run test`, then `pnpm --dir apps/desktop exec vite build` (typecheck runs once)
4. `cargo fmt --all -- --check`
5. `cargo clippy --workspace --all-targets -- -D warnings`
6. `cargo test --workspace` (rollover idempotence, DST/local-Monday week math, FTS5 10k-block latency, concurrent WAL contention + `PRAGMA data_version`, field-scoped clock preservation, undo/redo, routines, workback DAG, Obsidian export)
7. Zero-Tauri dependency check (`cargo tree -p kuro-fetch-core -i tauri`)

Live browser UI & accessibility gate (`apps/desktop/scripts/ui-matrix.mjs`). CI runs `./scripts/verify.sh` only; `ui:matrix` runs locally:
- `CHROME_PATH=<chromium-binary> pnpm --dir apps/desktop ui:matrix` runs across 68 cells (48 `slate` view cells: `today`, `week`, `review`, and `workback` across densities, themes, and desktop/tablet/phone viewports; 8 `slate` desktop modal cells: `settings`, `activity`, `capture`, and `ask`; 2 mobile `ask` modal cells at 390px; and 10 `oceanic` spot-checks) with zero serious/critical `axe-core` violations, zero horizontal overflow, and zero console/page errors.
