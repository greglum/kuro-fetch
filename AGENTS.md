# Kuro Fetch

- Read [architecture](docs/architecture.md) for Rust, FFI, and storage changes. Read [design](docs/DESIGN.md) for SwiftUI changes.
- When editing clocked records, change only the operation's fields and preserve unrelated field clocks.
- For automated runs, use a fresh temporary database (`KURO_FETCH_DB` or MCP `--db`) or the app's `--seed-fixture`. Never open the live Kuro Fetch or Weekmark database.
- Run `./scripts/verify.sh` before committing.
