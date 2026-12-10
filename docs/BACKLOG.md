# Kuro Fetch Product Backlog

Items deferred beyond the current Top 5 roadmap (`agent-setup-verification`, `foreground-calendar-refresh`, `today-week-task-moves`, `agent-activity-review`, `workback-schedule-preview`). Zero em dashes, grounded against the Apple-native SwiftUI + Rust/UniFFI architecture.

## Medium

- **Menu bar popover & Today summary (`apps/apple/Sources/StatusBarController.swift:5-66`)**
  Upgrade the `NSMenu` bar status item into a compact `NSPopover` showing Today's open tasks, remaining daily capacity, active Focus Timer progress, and one-click Quick Capture / toggle Done without bringing forward the main window.
- **Apple App Intents, Shortcuts & WidgetKit (`apps/apple/Sources/`, `Packages/KuroFetchKit/Sources/`)**
  Add App Intents (`QuickCaptureIntent`, `TodaySummaryIntent`, `SyncCalendarIntent`) backed by `kuro-fetch-core` so users can capture tasks via Spotlight, Siri, and Apple Shortcuts without spawning an external CLI.
- **Atomic SQLite backup restore flow (`crates/core/src/backup.rs:30`, `crates/ffi/src/lib.rs:375`, `Packages/KuroFetchKit/Sources/KuroFetchKit/Modals/SettingsSheet.swift:149-160`)**
  Currently Settings exposes **Create SQLite Backup** and **Export JSON Snapshot** without an in-app restore flow. Add safe restore from `.sqlite` / rotating backups (close store handles, stage verified SQLite backup copy + WAL cleanup, reopen cleanly, and prompt for app refresh).
- **iOS companion target & sync story (`Packages/KuroFetchKit/Package.swift`, `crates/runtime/src/lib.rs:296-306`)**
  `KuroFetchKit` already builds for iOS Simulator (`./scripts/verify.sh:95-97`). Add the iOS app target in `apps/apple/project.yml`, guard macOS-only EventKit/hotkey surfaces cleanly, and evaluate iCloud Drive or local LAN sync for the single SQLite database.
- **Quick Capture parser preview & Today inline editing (`Packages/KuroFetchKit/Sources/KuroFetchKit/Modals/QuickCaptureSheet.swift:167`, `Packages/KuroFetchKit/Sources/KuroFetchKit/Views/TodayView.swift:257-344`)**
  Allow double-clicking Today task titles inline (`BlockRowView` already supports inline edit) and show live parsed goal/duration chips before submit in Today quick-add (`TodayView.swift:246-250`).
- **Cross-week drag-and-drop moves (`Packages/KuroFetchKit/Sources/KuroFetchKit/Views/DayCardView.swift:94-96`, `Packages/KuroFetchKit/Sources/KuroFetchKit/Views/BacklogView.swift:36`)**
  Support dragging tasks from `BacklogView` onto week day columns or Week Grid navigation targets (`Prev` / `Next` week pills).

## Minor

- **Interactive hotkey recorder (`Packages/KuroFetchKit/Sources/KuroFetchKit/Modals/SettingsSheet.swift:161-177`)**
  Replace the plain text field (`CmdOrCtrl+Alt+W`) with a keyboard shortcut recorder button that validates Carbon modifier + key combos before registering via `GlobalHotkeyManager`.
- **Cross-column keyboard navigation in Week Grid (`Packages/KuroFetchKit/Sources/KuroFetchKit/Views/WeekGridView.swift:43-50`, `Packages/KuroFetchKit/Sources/KuroFetchKit/Views/BlockRowView.swift:120-132`)**
  Extend `Option+Up/Down` row reordering with left/right day-column focus traversal and single-key `e` / `x` / `m` shortcuts matching Today focus speed.
- **Goal restore / unarchive & palette labels (`Packages/KuroFetchKit/Sources/KuroFetchKit/Modals/GoalsSheet.swift:42-96`)**
  Add an **Archived Goals** collapsible section in `GoalsSheet` with one-click unarchive/restore and named palette tooltips on hue swatches.
- **Routine editing & recurrence cadence (`Packages/KuroFetchKit/Sources/KuroFetchKit/Modals/RoutinesSheet.swift:56-93`)**
  Support editing existing routines (title, duration, day mask, goal) in place instead of delete-and-recreate, plus optional biweekly/monthly weekday cadences.
- **Workback step dependency graph hints & custom key edit (`Packages/KuroFetchKit/Sources/KuroFetchKit/Views/WorkbackView.swift:365-386`)**
  Display downstream dependent count on each step and allow renaming custom `stepKey` slugs for cleaner Markdown/Obsidian task references.
- **Obsidian weekly review template options (`Packages/KuroFetchKit/Sources/KuroFetchKit/State/AppModelActions.swift:212`, `Packages/KuroFetchKit/Sources/KuroFetchKit/Views/ReviewView.swift`)**
  Allow choosing Markdown section ordering (Completed, Carried/Stale, Goal Balance) and frontmatter tags before writing to the configured Obsidian vault folder.

## Nitpicks

- **Persist last-used Ask Kuro preset (`Packages/KuroFetchKit/Sources/KuroFetchKit/Modals/AskKuroSheet.swift:11-29`)**
  Remember the most recently used Ask Kuro preset (`rebalance`, `triage`, `backlog`) across modal reopens.
- **Empty-state & accessibility copy polish (`Packages/KuroFetchKit/Sources/KuroFetchKit/Modals/SearchPaletteSheet.swift:60-80`, `Packages/KuroFetchKit/Sources/KuroFetchKit/Views/ArchiveView.swift:60-74`)**
  Add VoiceOver focus announcements after clipboard copy (`Copied ...`) and subtle keyboard-hint captions on Search/Archive empty cards.
- **Automated GUI runner for `KuroFetchUITests` (`apps/apple/UITests/KuroFetchUITests.swift:14-53`)**
  Wire `xcodebuild test -scheme KuroFetchUI` into a dedicated GUI-unlocked CI runner so Accessibility Audit and XCUITest keyboard navigation run end-to-end alongside headless unit and Fixture tests.
