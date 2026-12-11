# Kuro Fetch Architecture & Product Specification

Status: Active (Apple-Native SwiftUI + UniFFI Architecture)
Architecture: Pure-Rust SQLite Core (`kuro-fetch-core`) + Shared Rust Runtime (`kuro-fetch-runtime`) + UniFFI `0.33.0` (`kuro-fetch-ffi`) + Shared Swift 6.0 Kit (`Packages/KuroFetchKit`) + macOS 15 SwiftUI App (`apps/apple`) + Stdio MCP Server (`kuro-fetch-mcp`)

## 1. Product Center of Gravity

Kuro Fetch is an independent, local-first Apple weekly planner and agent-accessible work bench.

- **Two-band architectural week workspace:** Five focused weekday columns (Monday through Friday) across the primary band (`5 -> 3 -> 2 -> 1`), paired with a lower Triage & Weekend shelf (Notes & Carry-ins alongside Weekend) and an explicit **Week objective** callout plus per-day stacked capacity meters (meetings vs tasks against configurable `dayHours`, defaulting to 8h).
- **Today execution cockpit, persisted Workback plans, Ask Kuro & Smart Capture:** A dedicated **Today** view pairs today's open items with a local focus timer and preview-and-confirm **Close Day** triage; **Workback** plans persist in SQLite (`workback_plans` / `workback_steps`) and schedule around booked meetings into linked week blocks; **Ask Kuro** (`Shift+Cmd+A`) connects the user's own local CLIs (`claude`, `codex`, `agy`, `grok`) or loopback Ollama into `plan_batch` preview-and-confirm batches; and **Quick Capture** parses shorthand syntax (`today`, `tomorrow`, `next mon`, `#goal`, trailing durations, kind prefixes). Today supports inline title edits and quick-add preview chips for the parsed goal and duration.
- **Today reads never write:** Today, the menu bar popover, and the Today celebration render from `AppModel.todaySnapshot`, filled by the read-only `peek_week` call (`Ok(None)` when the current week has no row yet). Browsing another week in `AppModel.week` never changes what Today shows, and opening Today never creates a week row.
- **Menu bar Today popover:** Left-clicking the status item toggles a transient `NSPopover` (`MenuBarTodayPopoverView`) with today's open and done counts, planned time against `dayHours`, the active Focus timer, one-click Done, and an inline add field. Right-click or Control-click shows the context menu (Show, Quick capture, Sync Mac Calendar, Export Weekly Review, Quit).
- **Guarded moves and reveal:** Typed drag-and-drop (`kuro-block:v1:` payloads) and move menus call `place_block`, which moves and positions a block in one `BEGIN IMMEDIATE` transaction and one Activity entry, and rejects stale drops with a `conflict:` error. Search reveals the exact block it found, and the Week Grid supports keyboard navigation across day columns.
- **Celebrations and sound:** Clearing Today, marking a week reviewed, or finishing a Focus session plays a native SwiftUI `KuroCelebrationOverlay` (`Canvas` particles, static under Reduce Motion) and an optional sound cue through `KuroFeedbackPlayer` when `soundEffects` is on.
- **Live Human + AI Activity Log:** Block mutations written to `undo_log` (block adds/edits/toggles/moves/deletes, `quick_capture`, `close_day`, `schedule_workback_plan`, and `apply_plan_batch`) record the initiating actor (`desktop`, `mcp:<client>`, or `ai:<provider>`), allowing selective inspection and conflict-guarded revert across all writers.
- **Explicit carry-over, never silent rescheduling:** Rolling into a new week copies unfinished weekday to-dos into the target week's `Notes` bucket with deterministic IDs and an incrementing `carries` staleness count.
- **Human and AI agents share one SQLite truth:** Every mutation runs through `kuro-fetch-core` over a single local SQLite WAL database (`journal_mode = WAL`, `BEGIN IMMEDIATE`). Both `Kuro Fetch.app` and the bundled 44-tool `kuro-fetch-mcp` binary read and write that database directly with zero background daemons.

## 2. Workspace Layout & Hard Boundaries

- `crates/core` (`kuro-fetch-core`): Pure Rust SQLite (`rusqlite` bundled WAL + `STRICT` tables + FTS5) domain engine.
  - **Zero Tauri / Zero UniFFI coupling:** Enforced in `./scripts/verify.sh` via `cargo tree`.
  - **UniFFI-safe domain models:** Flat owned domain structs/enums wrapped cleanly across FFI.
- `crates/runtime` (`kuro-fetch-runtime`): Tauri-free shared runtime managing thread-safe `Store` access, one-shot CLI & loopback Ollama planner execution with synchronized `AiProcessState` cancellation/shutdown, backup rotation, URL scheme validation (`https`, `http`, `mailto`, `obsidian://open?`), and `kuro-fetch-mcp` setup instructions.
- `crates/ffi` (`kuro-fetch-ffi`): Thin UniFFI `0.33.0` static library facade exporting `KuroEngine` (`reserve_ai_run`, cancellable `run_ai_plan`, `cancel_ai_plan`, terminal `shutdown_ai`, plus full week/task/workback/activity/snapshot surface) built via `./scripts/build-apple.sh` into `Packages/KuroFetchKit/Frameworks/KuroFetchFFI.xcframework`.
- `crates/mcp` (`kuro-fetch-mcp`): Standalone stdio JSON-RPC 2.0 MCP server (`kuro-fetch-mcp [--db <path>] [--actor <label>]`) exposing 44 tools directly to AI coding tools.
- `Packages/KuroFetchKit`: Shared Swift `6.0` package (`macOS(.v15)`, `iOS(.v18)`) pinning `Shelfwake` `v0.1.0`. Links `KuroFetchFFI.xcframework` on macOS only, renders views/modals via pure SwiftUI (`zero WebKit`), decouples storage via `KuroStoreClient` (`LiveFFIStoreClient` + `FixtureStoreClient`), and includes `FoundationTests`, `LiveStoreIntegrationTests`, and `WorkbackAndViewLogicTests`.
- `apps/apple`: XcodeGen (`project.yml`) macOS desktop host split into the `KuroFetch` app binary (bundling `kuro-fetch-mcp`), `KuroFetchTests`, and `KuroFetchUI` (`KuroFetchUITests`). Owns AppKit `AppDelegate`, the menu bar status item and Today popover, the Carbon global capture hotkey (`GlobalHotkeyManager` rejects modifier-less and reserved macOS shortcuts, keeps the previous binding when registration fails, and suspends while the Settings shortcut recorder listens), `EventKit` calendar sync (preserving `ek:<eventId>:<occurrenceStart>`), native open/save panels, `BenchRecorder`, and headless `--harness` snapshot capture.
- **Updates (Sparkle 2, pinned `2.10.1`):** `AppUpdater` starts `SPUStandardUpdaterController` and shows **Check for Updates…** only in a normal launch whose Info.plist has a non-empty `SUPublicEDKey`; `scripts/release-mac.sh` passes the key as the `SPARKLE_PUBLIC_ED_KEY` build setting. Development, harness, fixture, and XCTest launches never start Sparkle. The feed is the latest GitHub release's `appcast.xml`, and Sparkle asks before turning on automatic checks. Sparkle.framework links WebKit for its own release-notes view; the app's Swift sources stay WebKit-free and the main binary does not link it.

- **Hosted connectors (Notion, Linear), Debug builds only:** Release builds hide the Settings section and Import Tasks entries, never attach the Keychain vault, and refuse every remote call in `LiveFFIStoreClient+Remote` (`RemoteService.isAvailableInThisBuild`, `#if DEBUG`) until the connectors are tested against the real services. The Rust code still links but is unreachable. `crates/runtime` owns a read-only Streamable HTTP MCP client (`remote_mcp`, `ureq` over macOS `native-tls`, https only, no redirects) and MCP OAuth 2.1 (`remote_oauth`: RFC 9728 + RFC 8414 discovery, dynamic client registration as a public client, PKCE S256, RFC 8707 `resource`, RFC 9207 `iss` check, rotating refresh serialized per service). Sign-in opens the system browser and returns to a one-shot `http://127.0.0.1:<port>/callback` listener (RFC 8252 loopback), because the vendors' OAuth servers reject private-use URI schemes and `ASWebAuthenticationSession` cannot catch an http loopback redirect. Discovery (`remote_discovery`) is pinned per preset: every resource-metadata, issuer, authorize, token, registration, and revocation URL must be on the preset's https origin (`mcp.linear.app` or `mcp.notion.com`), the protected-resource `resource` must equal the MCP URL exactly, and the metadata `issuer` must equal the named issuer. A new client registration is saved only together with its own grant. A sign-in generation counter makes Cancel and Disconnect win over a late token exchange (the late grant is revoked, not saved). Invalid loopback callbacks get a 400 and the listener keeps waiting. Tokens, API keys, and client registrations live only in the login Keychain (file-based, non-synchronizable; the data protection keychain needs a provisioning-profile entitlement) through the `FfiSecretVault` foreign trait (`KeychainSecretVault`); they never reach SQLite, logs, errors, or the activity log. Reads, refreshes, and rewrites of a connector record hold an in-process mutex plus an advisory `remote-connectors.lock` file next to the database, so two app instances sharing one Keychain item never replay a rotated refresh token. Disconnect always deletes the Keychain item and reports separately whether the service confirmed revocation. Presets pin the tool and arguments (`remote_presets`, `remote_notion`), map rows to `ExternalPullDraft`, skip closed items, and import through the normal dedup path under the fixed connector IDs `remote:linear` and `remote:notion`.

## 3. Concurrent Multi-Writer Safety & Data Model

- **SQLite pragmas:** `journal_mode = WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, and `busy_timeout = 5000`.
- **Transactional writes:** Every database write executes inside `BEGIN IMMEDIATE`.
- **Field-scoped mutations & clocks:** Writes update only targeted columns and merge Hybrid Logical Clock timestamps into per-row `field_clocks` JSON maps (`update_block_text`, `toggle_todo`, `move_block`, `set_block_goal`, `set_block_minutes`, `delete_block`, and single-transaction `apply_plan_batch`). Untouched inline SwiftUI editors record initial draft identity so background MCP updates are never overwritten on blur.
- **Live external refresh:** `LiveFFIStoreClient` dispatches quick store ops on a dedicated serial queue (`storeQueue`), polls `PRAGMA data_version`, and runs long-lived AI provider calls off-store on `aiQueue` with synchronous `reserve_ai_run()` ticket reservation and mutex-guarded process-group shutdown.
- **Migration stability & legacy data preservation:**
  - Migrations v1-v4 remain immutable and checksum-verified. The current schema is v7; v7 adds `weeks.reflection_md` for the weekly reflection.
  - First-run adoption copies `~/Library/Application Support/com.greglum.weekmark/weekmark.db` atomically via `VACUUM INTO` without mutating the source file.
  - Existing `wm-icebox` and `wm-*` deterministic IDs and Obsidian Markdown export sentinels remain supported.
  - Headless `--harness` launches validate canonical paths BEFORE opening any store to block live `~/Library/Application Support` databases unless `--seed-fixture` is used alone.

## 4. MCP Tool Surface (`kuro-fetch-mcp`)

Standalone stdio JSON-RPC 2.0 server exposing 44 tools across planning, review, scheduling, activity, goals, settings, and export:

- **Week & Blocks:** `get_week`, `set_intention`, `add_block`, `update_block_text`, `toggle_todo`, `move_block`, `set_block_goal`, `set_block_minutes`, `delete_block`, `search_blocks`, `trigger_rollover`, `start_next_week`, `quick_capture`
- **Undo, Activity, Goals, Routines & Settings:** `undo_last`, `redo_last`, `undo_activity_entry`, `list_activity`, `create_goal`, `update_goal`, `archive_goal`, `list_routines`, `add_routine`, `update_routine`, `delete_routine`, `update_settings` (`theme`, `density`, `surface` of `slate` / `oceanic` / `linen` / `cedar`, `dayHours`, `calendarAutoSync`, `hideMeetingTimes`, `soundEffects`)
- **Backlog & Review:** `list_icebox`, `add_icebox_item`, `move_block_to_week`, `goal_balance`, `get_stale_items`, `close_day`, `mine_week_digest`, `list_archived_weeks`, `mark_week_reviewed`, `set_week_reflection`
- **Calendars, Workback & Export:** `import_ics`, `prep_meetings`, `plan_workback`, `list_workback_plans`, `save_workback_plan`, `delete_workback_plan`, `schedule_workback_plan`, `export_week_markdown` (vault-restricted when writing to disk), `export_json_snapshot`

## 5. Verification Gates

Run `./scripts/verify.sh`:
1. Zero WebKit / unsafe HTML / stock Markdown guard across Swift sources.
2. Source file line cap (`<= 500` lines across `crates/`, `Packages/KuroFetchKit/Sources/` excl. `Generated/`, and `apps/apple/Sources/`).
3. `cargo fmt --all -- --check`
4. `cargo clippy --workspace --all-targets -- -D warnings`
5. `cargo test --workspace`
6. `cargo tree` checks verifying zero Tauri/UniFFI in `kuro-fetch-core` and zero Tauri in `kuro-fetch-runtime`.
7. `./scripts/build-apple.sh` (UniFFI static lib + Swift bindings + `KuroFetchFFI.xcframework` + `kuro-fetch-mcp` + 8-byte `LC_SYMTAB` check).
8. `swift test --package-path Packages/KuroFetchKit` (`FoundationTests`, `LiveStoreIntegrationTests`, `WorkbackAndViewLogicTests`).
9. iOS Simulator build for `KuroFetchKit`.
10. `xcodegen generate`, `KuroFetchTests.xctest` execution against an isolated temp DB (`KURO_FETCH_DB`), and `KuroFetchUI` test build proof.
11. Release `.app` build + `otool -L` zero-WebKit / zero-system-libsqlite3 checks + `scripts/check-release-connectors.sh` (Notion and Linear Settings section present in Debug, absent in Release) + 8-byte `LC_SYMTAB` checks + bundled `kuro-fetch-mcp` 44-tool MCP JSON-RPC handshake.
