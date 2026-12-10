# Kuro Fetch Product Backlog

Items deferred beyond the current Top 5 roadmap (`agent-setup-verification`, `foreground-calendar-refresh`, `today-week-task-moves`, `agent-activity-review`, `workback-schedule-preview`). Zero em dashes, grounded against the Apple-native SwiftUI + Rust/UniFFI architecture.

## Medium

- **Apple App Intents, Shortcuts & WidgetKit (`apps/apple/Sources/`, `Packages/KuroFetchKit/Sources/`)**
  Add App Intents (`QuickCaptureIntent`, `TodaySummaryIntent`, `SyncCalendarIntent`) backed by `kuro-fetch-core` so users can capture tasks via Spotlight, Siri, and Apple Shortcuts without spawning an external CLI.
- **iOS companion target & sync story (`Packages/KuroFetchKit/Package.swift`, `crates/runtime/src/lib.rs (KuroRuntime::open)`)**
  `KuroFetchKit` already builds for iOS Simulator (Gate 9 in `scripts/verify.sh`). Add the iOS app target in `apps/apple/project.yml`, guard macOS-only EventKit/hotkey surfaces cleanly, and evaluate iCloud Drive or local LAN sync for the single SQLite database.

## Minor

- **Routine recurrence cadence (`Packages/KuroFetchKit/Sources/KuroFetchKit/Modals/RoutinesSheet.swift`, `crates/core/src/routines.rs`)**
  In-place routine editing has shipped. Add optional biweekly and monthly weekday cadences on top of the existing day mask.
- **Workback step dependency graph hints & custom key edit (`Packages/KuroFetchKit/Sources/KuroFetchKit/Views/WorkbackView.swift`)**
  Display downstream dependent count on each step and allow renaming custom `stepKey` slugs for cleaner Markdown/Obsidian task references.
- **Obsidian weekly review template options (`Packages/KuroFetchKit/Sources/KuroFetchKit/State/AppModelActions.swift`, `Packages/KuroFetchKit/Sources/KuroFetchKit/Views/ReviewView.swift`)**
  Allow choosing Markdown section ordering (Completed, Carried/Stale, Goal Balance) and frontmatter tags before writing to the configured Obsidian vault folder.

## Nitpicks

- **Persist last-used Ask Kuro preset (`Packages/KuroFetchKit/Sources/KuroFetchKit/Modals/AskKuroSheet.swift`)**
  Remember the most recently used Ask Kuro preset (`rebalance`, `triage`, `backlog`) across modal reopens.
- **Empty-state & accessibility copy polish (`Packages/KuroFetchKit/Sources/KuroFetchKit/Modals/SearchPaletteSheet.swift`, `Packages/KuroFetchKit/Sources/KuroFetchKit/Views/ArchiveView.swift`)**
  Add VoiceOver focus announcements after clipboard copy (`Copied ...`) and subtle keyboard-hint captions on Search/Archive empty cards.
- **Automated GUI runner for `KuroFetchUITests` (`apps/apple/UITests/KuroFetchUITests.swift (testNavigationModalUndoAndAccessibilityAudit)`)**
  Wire `xcodebuild test -scheme KuroFetchUI` into a dedicated GUI-unlocked CI runner so Accessibility Audit and XCUITest keyboard navigation run end-to-end alongside headless unit and Fixture tests.

## Shipped (removed from the backlog)

- Atomic SQLite backup restore (`crates/core/src/backup_restore.rs`, Settings restore flow).
- Goal restore and unarchive with named palette tooltips (`GoalsSheet` Archived Goals section).
- In-place routine editing (`update_routine`).
- Menu bar Today popover (`apps/apple/Sources/MenuBarTodayPopoverView.swift`, `StatusBarController.swift`).
- Today inline title editing and quick-add preview chips.
- Typed cross-surface drag-and-drop through guarded `place_block` moves.
- Interactive hotkey recorder with safe Carbon re-registration and suspension while recording.
- Week Grid keyboard navigation across day columns.

## Evaluated and Rejected (Jedi Council)

These ideas were reviewed and rejected. Each entry names what would change the decision.

- **`blocks.notes_md` per-task notes column.** Rejected: `kind='text'` blocks and inline links already hold notes next to tasks, and a second prose field would need its own merge, rollover, search, and export rules. Flip condition: a confirmed, recurring need for per-task prose that must travel with the task through rollover, beyond what `kind='text'` notes and links cover.
- **Backlog `triage_status` column.** Rejected: it duplicates the manual `sort_key` ordering users already set in Backlog, and two sources of priority would drift apart.
- **Single-level or nested subtasks.** Rejected: they add schema, undo, rollover, and UI scope that work against short, focused daily tasks. Split larger work into separate tasks or a Workback plan instead.
- **Social media content calendar.** Rejected: domain-specific scope that does not fit a general weekly planner and would bloat the data model and UI.
