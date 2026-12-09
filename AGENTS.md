# Kuro Fetch Agent Guide

- Authoritative architecture and boundaries: [docs/architecture.md](docs/architecture.md) (Apple SwiftUI design contract: [docs/DESIGN.md](docs/DESIGN.md)).
- `crates/core` MUST remain strictly free of Tauri and UniFFI and expose only owned, UniFFI-safe types (no lifetimes, generics, or `serde_json::Value` in public signatures).
- `crates/runtime` MUST remain strictly free of Tauri.
- All SQLite writes must be field-scoped, update `field_clocks`, and execute inside `BEGIN IMMEDIATE` transactions with `journal_mode = WAL` and `busy_timeout = 5000`.
- Keep source files focused (150-400 lines target, 500 hard cap enforced by `./scripts/verify.sh` across `crates/`, `Packages/KuroFetchKit/Sources/` excluding `Generated/`, and `apps/apple/Sources/`).
- Zero WebKit or unsafe text sinks in Swift sources (`WKWebView`, `import WebKit`, `NSAttributedString` HTML, stock `AttributedString(markdown:)`); render inline CommonMark via `Packages/KuroFetchKit/Sources/KuroFetchKit/Text/InlineMarkdown.swift`.
- Never launch tests, benchmarks, or `--harness` runs against live `~/Library/Application Support/com.greglum.kuro-fetch` or `~/Library/Application Support/com.greglum.weekmark`; isolate every automated run with `KURO_FETCH_DB=/tmp/...` or `--seed-fixture`.
- Run `./scripts/verify.sh` before committing.
