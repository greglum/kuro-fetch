# Kuro Fetch Agent Guide

- Authoritative architecture and boundaries: `docs/architecture.md` (desktop visual design contract: `apps/desktop/DESIGN.md`).
- `crates/core` MUST remain strictly Tauri-free and expose only owned, UniFFI-safe types (no lifetimes, generics, or `serde_json::Value` in public signatures).
- All SQLite writes must be field-scoped, update `field_clocks`, and execute inside `BEGIN IMMEDIATE` transactions with `journal_mode = WAL` and `busy_timeout = 5000`.
- Keep source files focused (150-400 lines target, 500 hard cap enforced by `./scripts/verify.sh`).
- Never use `dangerouslySetInnerHTML` or `innerHTML` in `apps/desktop`; render inline CommonMark via `src/components/markdown.ts`.
- Run `./scripts/verify.sh` before committing, and `CHROME_PATH=... pnpm --dir apps/desktop ui:matrix` for UI changes.
