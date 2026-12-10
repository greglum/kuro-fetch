# Kuro Fetch

Local-first Apple-native macOS weekly planner (with an iOS-ready shared SwiftUI kit) and headless 44-tool MCP server built on a pure-Rust SQLite WAL domain core (`kuro-fetch-core`), shared Rust runtime (`kuro-fetch-runtime`), UniFFI facade (`kuro-fetch-ffi`), SwiftUI (`Packages/KuroFetchKit` + `apps/apple`), and stdio MCP server (`kuro-fetch-mcp`).

Human edits and AI agent edits write through the same field-scoped SQLite WAL engine (`PRAGMA data_version`, Hybrid Logical Clocks, and `BEGIN IMMEDIATE` transactions) so desktop views refresh cleanly alongside agent workflows. See [docs/architecture.md](docs/architecture.md) for the architecture contract and [docs/DESIGN.md](docs/DESIGN.md) for the design system.

## Requirements

- macOS 15.0 or later (Xcode 27.2+ and iOS 18 SDK for building `KuroFetchKit`)
- Rust 1.100.1 (pinned in `rust-toolchain.toml` with `rustfmt` and `clippy`)
- XcodeGen (`brew install xcodegen`)

## Highlights

- **Apple-native SwiftUI & iOS-ready package:** Native macOS 15+ workbench (`apps/apple`) backed by a shared Swift 6.0 package (`Packages/KuroFetchKit`, targeting macOS 15+ and iOS 18+) via a UniFFI `0.33.0` static XCFramework with zero WebKit dependencies.
- **Two-band week workspace:** Five weekday columns paired with a Notes & Carry-ins and Weekend shelf, per-day capacity meters separating scheduled meetings from planned tasks, and an explicit weekly objective.
- **Today focus cockpit:** Dedicated Today view with a session timer, quick duration pills (`15m`, `30m`, `1h`, `2h`), keyboard navigation (`j`/`k`/`x`/`f`/`t`/`a`), inline title editing, quick-add preview chips for the parsed goal and duration, and preview-and-confirm Close Day triage. Today always reads the current week through the read-only `peek_week` path, even while you browse another week.
- **Menu bar Today popover:** Left-click the menu bar item for a compact Today view (open and done counts, planned time against `dayHours`, the active Focus timer with pause and resume, one-click Done, and an inline add field). Right-click or Control-click opens the classic menu. Opening the popover never creates a week row.
- **Moving work around:** Typed drag-and-drop moves tasks between Backlog, week days, and Today in one undoable `place_block` write. Search can reveal the exact block it found, and the Week Grid supports keyboard navigation across day columns.
- **Persisted Workback planner:** Capacity-aware dependency graphs stored in SQLite (`workback_plans` and `workback_steps`) that schedule around existing calendar events and link directly to week blocks.
- **Live Human + AI Activity Log:** Tracks desktop, `mcp:<client>`, and `ai:<provider>` mutations with conflict-guarded selective undo and redo.
- **Ask Kuro & Provider Connections:** Connects unmodified local AI CLIs (`claude`, `codex`, `agy`, `grok`) using their own native auth plus loopback Ollama (`Ask Kuro`, `Shift+Cmd+A`) with diff preview and single-batch atomic apply, alongside one-click copyable MCP registration commands in Settings (`Cmd+,`).
- **Smart Quick Capture & search:** Inline shorthand (`today`, `tomorrow`, `next <day>`, `#goal`, trailing durations like `1h30`, and kind prefixes), full-text FTS5 search, EventKit/.ics import, and Obsidian-compatible Markdown export.
- **Shelfwake UI (`Shelfwake` `v0.1.0`):** Four curated surfaces (`slate` by default, plus `oceanic`, `linen`, and `cedar`), Light/System/Dark modes, Comfortable/Compact density, macOS High Contrast support, and zero WebKit or unsafe HTML rendering.
- **Small celebrations:** Native SwiftUI `Canvas` bursts when you clear Today, mark a week reviewed, or finish a Focus session. They respect Reduce Motion, and optional sound cues follow the `soundEffects` setting.

## Workspace Layout

- `crates/core` (`kuro-fetch-core`): Pure-Rust SQLite (`rusqlite` bundled WAL + `STRICT` tables + FTS5) domain engine with UniFFI-safe owned types and zero Tauri or UniFFI dependencies. Schema v7 adds `weeks.reflection_md` for the weekly reflection.
- `crates/mcp` (`kuro-fetch-mcp`): Standalone stdio JSON-RPC 2.0 MCP server exposing 44 tools over the local SQLite database (including `set_week_reflection`, and `update_settings` with `soundEffects` and the `linen` / `cedar` surfaces) with per-client actor attribution (bundled inside `Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp`).
- `crates/runtime` (`kuro-fetch-runtime`): Shared Rust runtime owning thread-safe store locks, CLI/Ollama AI planner execution and cancellation, backup rotation, and MCP command snippet generation.
- `crates/ffi` (`kuro-fetch-ffi`): UniFFI `0.33.0` static library + bindgen CLI generating Swift bindings into `Packages/KuroFetchKit/Sources/KuroFetchFFI/Generated`.
- `Packages/KuroFetchKit`: Shared Swift 6.0 UI + state + theme package (macOS 15+ and iOS 18+ targets, custom pure-SwiftUI CommonMark parser, cached mascot WebP renderer, XCTest suite).
- `apps/apple`: XcodeGen macOS desktop host (`AppDelegate`, menu bar Today popover, Carbon global hotkey with safe re-registration, EventKit sync, native panels, LaunchServices half-bounce bench recorder, headless PNG test harness).

## Quick Start

```sh
# 1. Build Rust static library, generate Swift UniFFI bindings, package XCFramework, and stage kuro-fetch-mcp
./scripts/build-apple.sh

# 2. Generate Xcode project from spec
xcodegen generate --spec apps/apple/project.yml

# 3. Run all Rust, boundary, FFI, Swift package, iOS Simulator, Host test, Release binary, and MCP gates
./scripts/verify.sh

# 4. Build Release macOS .app (or open apps/apple/KuroFetch.xcodeproj in Xcode)
xcodebuild -project apps/apple/KuroFetch.xcodeproj -scheme KuroFetch -configuration Release build

# 5. Build and run the 44-tool stdio MCP server standalone
# (defaults to ~/Library/Application Support/com.greglum.kuro-fetch/kuro-fetch.db)
cargo run -p kuro-fetch-mcp -- --db /path/to/kuro-fetch.db
```

### AI Provider & MCP Client Configuration

Open **Settings** (`Cmd+,`) in Kuro Fetch to inspect detected CLIs (`Claude Code`, `Codex`, `Antigravity`, `Grok Build`), loopback Ollama models, and copy the ready-to-run `mcp add` commands pointing at the bundled `kuro-fetch-mcp` binary:

```sh
claude mcp add --scope user kuro-fetch -- "/Applications/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp"
codex mcp add kuro-fetch -- "/Applications/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp"
agy mcp add kuro-fetch -- "/Applications/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp"
grok mcp add kuro-fetch -- "/Applications/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp"
```

Or add the JSON block manually for Claude Desktop:

```json
{
  "mcpServers": {
    "kuro-fetch": {
      "command": "/Applications/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp",
      "args": []
    }
  }
}
```

### Keyboard Shortcuts

- `Cmd+1` / `Cmd+2`: Today / Week views
- `Cmd+K`: Search palette
- `Shift+Cmd+A`: Ask Kuro
- `Shift+Cmd+H`: Activity log
- `Shift+Cmd+N`: Quick Capture
- `Cmd+Z` / `Shift+Cmd+Z`: Undo / redo (automatically yields to active text fields)
- `Cmd+,`: Settings
- `CmdOrCtrl+Alt+W`: Global Quick Capture shortcut (works while the app is in the background). Change it with the shortcut recorder in Settings. Shortcuts without a modifier and reserved macOS shortcuts such as `Cmd+Q`, `Cmd+W`, or `Cmd+Space` are rejected, and the previous shortcut stays active if a new one cannot be registered.

### MCP Server Options

- `KURO_FETCH_DB`: Environment variable that overrides the default database path for both `Kuro Fetch.app` and `kuro-fetch-mcp`.
- `--db <path>`: Database path (takes precedence over the default).
- `--actor <label>`: Fixed actor label stored as given (trimmed, max 48 characters) for activity attribution (e.g., `--actor mcp:codex`; otherwise the MCP `initialize` client name is used as `mcp:<client>`). Keep the `mcp:` prefix to preserve violet AI attribution and external-activity notices.

## Privacy

Kuro Fetch keeps your plan on your Mac and has no account, analytics, or crash reporting. [PRIVACY.md](PRIVACY.md) lists what it stores, what Ask Kuro sends to the AI app you choose, and how update checks work.

## Uninstall

1. Quit Kuro Fetch. Closing the window only hides it and the menu bar item keeps running, so choose **Quit** from the app menu (`Cmd+Q`) or right-click the menu bar item and choose **Quit**.
2. Remove Kuro Fetch from any AI app you connected it to:
   - Claude Code: `claude mcp remove --scope user kuro-fetch`
   - Claude Desktop: delete the `kuro-fetch` entry under `mcpServers` in `~/Library/Application Support/Claude/claude_desktop_config.json`, then restart Claude Desktop.
   - Codex, Antigravity, or Grok Build: remove the `kuro-fetch` server in that app's MCP settings.
3. Drag `/Applications/Kuro Fetch.app` to the Trash.
4. Delete your data. This removes your plan and every backup, so export a copy first (**Settings > Export a Copy**) if you want to keep it:

   ```sh
   rm -rf ~/Library/Application\ Support/com.greglum.kuro-fetch
   defaults delete com.greglum.kuro-fetch
   rm -f ~/Library/Preferences/com.greglum.kuro-fetch.plist
   rm -rf ~/Library/Caches/com.greglum.kuro-fetch ~/Library/HTTPStorages/com.greglum.kuro-fetch
   rm -f ~/Library/HTTPStorages/com.greglum.kuro-fetch.binarycookies
   ```

   The cache and HTTPStorages entries hold update downloads and web request data. If you used Weekmark, the app's earlier name, you can also delete its old data with `rm -rf ~/Library/Application\ Support/com.greglum.weekmark`.

5. Turn off calendar access in **System Settings > Privacy & Security > Calendars**, or reset it with `tccutil reset Calendar com.greglum.kuro-fetch`.

## Support

Report bugs and ask questions in [GitHub issues](https://github.com/greglum/kuro-fetch/issues).

## License

[MIT](LICENSE)
