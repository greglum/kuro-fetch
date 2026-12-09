# Kuro Fetch

Local-first macOS weekly planner and headless MCP server built on a shared pure-Rust SQLite core (`kuro-fetch-core`), a Tauri 2 desktop app (`apps/desktop`), and a 32-tool stdio MCP server (`kuro-fetch-mcp`).

Human edits and AI agent edits write through the same field-scoped SQLite WAL engine (`PRAGMA data_version`, Hybrid Logical Clocks, and `BEGIN IMMEDIATE` transactions) so desktop views refresh cleanly alongside agent workflows. See [docs/architecture.md](docs/architecture.md) for the architecture contract and [apps/desktop/DESIGN.md](apps/desktop/DESIGN.md) for the design system.

## Highlights

- **Two-band week workspace:** Five weekday columns paired with a Notes & Carry-ins and Weekend shelf, per-day capacity meters separating scheduled meetings from planned tasks, and an explicit weekly objective.
- **Today focus cockpit:** Dedicated Today view with a session timer, quick duration pills (`15m`, `30m`, `1h`, `2h`), keyboard navigation (`j`/`k`/`x`/`f`/`t`/`a`), and preview-and-confirm Close Day triage.
- **Persisted Workback planner:** Capacity-aware dependency graphs stored in SQLite (`workback_plans` and `workback_steps`) that schedule around existing calendar events and link directly to week blocks.
- **Live Human + MCP Activity Log:** Tracks desktop and MCP mutations with conflict-guarded selective undo and redo.
- **Smart Quick Capture & search:** Inline shorthand (`today`, `tomorrow`, `next <day>`, `#goal`, trailing durations like `1h30`, and kind prefixes), full-text FTS5 search, EventKit/.ics import, and Obsidian-compatible Markdown export.
- **Shelfwake UI (`@greglum/shelfwake` v0.1.0):** `slate` workbench surface by default with an optional `oceanic` toggle, Light/System/Dark modes, Comfortable/Compact density, and zero `innerHTML`.

## Workspace Layout

- `crates/core` (`kuro-fetch-core`): Pure-Rust SQLite (`rusqlite` bundled WAL + `STRICT` tables + FTS5) domain engine with UniFFI-safe owned types and zero Tauri dependencies.
- `crates/mcp` (`kuro-fetch-mcp`): Standalone stdio JSON-RPC 2.0 MCP server exposing 32 tools over the local SQLite database.
- `apps/desktop`: Tauri 2 + React 19 + Vite macOS desktop client with EventKit calendar sync, `.ics` import, collision-safe Markdown export, and an in-memory browser fixture for automated accessibility testing.

## Quick Start

```sh
# Install desktop dependencies
pnpm --dir apps/desktop install

# Run all Rust, TypeScript, lint, line-cap, and boundary gates
./scripts/verify.sh

# Run the desktop app in development
pnpm --dir apps/desktop tauri dev

# Build and run the 32-tool stdio MCP server
# (defaults to ~/Library/Application Support/com.greglum.kuro-fetch/kuro-fetch.db)
cargo run -p kuro-fetch-mcp -- --db /path/to/kuro-fetch.db

# Run the headless Chromium UI & axe-core matrix (64 cells)
CHROME_PATH=/path/to/chromium pnpm --dir apps/desktop ui:matrix

# Build the macOS .app bundle (see linker note below)
DEVELOPER_DIR=/Library/Developer/CommandLineTools pnpm --dir apps/desktop tauri build --bundles app
```

### MCP Client Configuration

```json
{
  "mcpServers": {
    "kuro-fetch": {
      "command": "/path/to/kuro-fetch-mcp",
      "args": ["--db", "/path/to/kuro-fetch.db"]
    }
  }
}
```

### macOS Linker Note (Xcode 27)

Xcode 27's `ld-27106.1` can emit binaries rejected by `dyld` when `MACOSX_DEPLOYMENT_TARGET >= 12.0` (used by `tauri build` for bundled `.app` targets). Building bundles with `DEVELOPER_DIR=/Library/Developer/CommandLineTools` uses the working Command Line Tools linker (`ld-1267`). Plain `cargo` builds and `./scripts/verify.sh` are unaffected.

## License

[MIT](LICENSE)
