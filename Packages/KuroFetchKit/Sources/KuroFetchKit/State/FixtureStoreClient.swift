import Foundation

/// Deterministic in-memory fixture store used on non-macOS targets, SwiftUI previews, and offline visual/unit checks.
public final class FixtureStoreClient: KuroStoreClient, @unchecked Sendable {
    internal let lock = NSLock()
    internal let fixedToday: String
    internal var settings = KuroSettings()
    internal var goals: [KuroGoal]
    internal var routines: [KuroRoutine]
    internal var blocks: [KuroBlock]
    internal var intentions: [String: String]
    internal var reviewedWeeks: Set<String> = []
    internal var reflections: [String: String] = [:]
    /// Weeks a live store would hold a row for after `getWeek`; `peekWeek` reads this, never writes it.
    internal var materializedWeeks: Set<String> = []
    private var savedPlans: [SavedWorkbackPlan]
    internal var activity: [ActivityEntry]
    internal var version: Int64 = 1
    internal var connectorFixture = FixtureConnectorState()

    public init(fixedToday: String = "2026-12-09", settings: KuroSettings = KuroSettings()) {
        self.fixedToday = fixedToday
        self.settings = settings
        let thisMon = WeekDateHelpers.mondayOf(iso: fixedToday)
        let prevMon = WeekDateHelpers.addDays(thisMon, -7)
        let curId = "wk-\(thisMon)"
        let prevId = "wk-\(prevMon)"

        self.goals = [
            KuroGoal(id: "g-core", name: "Core Reliability", hue: 0, archived: false, updatedAt: "2026-12-07T08:00:00Z"),
            KuroGoal(id: "g-ux", name: "Design Craft", hue: 1, archived: false, updatedAt: "2026-12-07T08:00:00Z"),
            KuroGoal(id: "g-perf", name: "Fast Launch", hue: 2, archived: false, updatedAt: "2026-12-07T08:00:00Z"),
            KuroGoal(id: "g-ios", name: "iOS Companion", hue: 4, archived: false, updatedAt: "2026-12-07T08:00:00Z"),
        ]
        self.routines = [
            KuroRoutine(id: "rt-plan", textMd: "Review calendar capacity & top 2 priorities", days: [.mon, .wed, .fri], minutes: 15, goalId: "g-core", updatedAt: "2026-12-07T08:00:00Z")
        ]
        func mk(_ id: String, _ w: String, _ d: DayKey, _ k: BlockKind, _ t: String, _ done: Bool, _ m: Int64?, _ c: Int64, _ g: String?, _ s: String) -> KuroBlock {
            KuroBlock(id: id, weekId: w, dayKey: d, kind: k, textMd: t, done: done, minutes: m, carries: c, goalId: g, sortKey: s, updatedAt: "2026-12-09T09:00:00Z")
        }
        self.blocks = [
            mk("b-1", curId, .mon, .event, "**09:30** Architecture sync", false, 60, 0, nil, "a"),
            mk("b-2", curId, .mon, .todo, "Ship **SQLite WAL** undo log & FTS5 sync", true, 90, 0, "g-core", "b"),
            mk("b-3", curId, .mon, .todo, "Benchmark 10k block `search_blocks` latency", false, 45, 0, "g-perf", "c"),
            mk("b-4", curId, .tue, .event, "**11:00** Design critique with team", false, 60, 0, nil, "a"),
            mk("b-5", curId, .tue, .todo, "Refine Shelfwake capacity bars & schedule shelf", false, 120, 0, "g-ux", "b"),
            mk("b-6", curId, .tue, .todo, "Migrate modals to native SwiftUI `.sheet`", false, 60, 2, "g-ux", "c"),
            mk("b-7", curId, .wed, .event, "**14:00** Native EventKit & calendar sync check", false, 45, 0, nil, "a"),
            mk("b-8", curId, .wed, .todo, "Wire capacity-aware workback DAG scheduler", false, 120, 0, "g-core", "b"),
            mk("b-9", curId, .wed, .todo, "Validate WCAG AA contrast across Slate & Oceanic", false, 45, 0, "g-ux", "c"),
            mk("b-10", curId, .thu, .todo, "Profile release `.app` half-bounce startup timing", false, 90, 0, "g-perf", "a"),
            mk("b-11", curId, .fri, .todo, "Export Obsidian weekly digest & close week", false, 45, 0, "g-core", "a"),
            mk("b-12", curId, .weekend, .text, "Long trail run + sketch iOS widget cards", false, 60, 0, nil, "a"),
            mk("b-13", curId, .notes, .todo, "Triage carried backlog from last sprint", false, 30, 3, "g-core", "a"),
            mk("b-14", curId, .notes, .text, "Keep `kuro-fetch-core` shared cleanly over [UniFFI](https://mozilla.github.io/uniffi-rs/)", false, nil, 0, nil, "b"),
            mk("b-prev-1", prevId, .mon, .todo, "Scaffold pure-Rust planner core", true, 180, 0, "g-core", "a"),
            mk("b-prev-2", prevId, .thu, .todo, "Verify SQLite strict tables & FTS5", true, 120, 0, "g-core", "b"),
            mk("ice-1", "wm-icebox", .notes, .todo, "Prototype SwiftUI WidgetKit timeline provider", false, 120, 0, "g-ios", "a"),
            mk("ice-2", "wm-icebox", .notes, .todo, "Add keyboard voice capture hook", false, 90, 0, "g-ux", "b"),
        ]
        self.intentions = [
            thisMon: "Ship an objectively faster, calmer, local-first planner on macOS.",
            prevMon: "Establish core SQLite schema and EventKit parity.",
        ]
        let due = WeekDateHelpers.addDays(thisMon, 11)
        self.savedPlans = [
            SavedWorkbackPlan(
                id: "wb-1", name: "Apple Native Cutover", anchorDate: due, mode: "workback",
                updatedAt: "2026-12-09T09:00:00Z", holidayDates: [],
                steps: [
                    SavedWorkbackStep(id: "s-1", stepKey: "ffi", name: "UniFFI bridge & release skeleton", estimateHours: 6, dependsOn: [], linkedBlockId: "b-8", linkedWeekStart: thisMon, linkedDayKey: .wed, linkedDone: false),
                    SavedWorkbackStep(id: "s-2", stepKey: "kit", name: "Shared SwiftUI planner views & sheets", estimateHours: 10, dependsOn: ["ffi"], linkedBlockId: nil, linkedWeekStart: nil, linkedDayKey: nil, linkedDone: false),
                    SavedWorkbackStep(id: "s-3", stepKey: "qa", name: "Regression matrix & half-bounce proof", estimateHours: 6, dependsOn: ["kit"], linkedBlockId: nil, linkedWeekStart: nil, linkedDayKey: nil, linkedDone: false),
                ]
            )
        ]
        self.activity = [
            ActivityEntry(seq: 3, actor: "mcp:codex", label: "Schedule workback step", summary: "Wire capacity-aware workback DAG scheduler", blockCount: 1, createdAt: "2026-12-09T10:15:00Z", undone: false, reversible: true),
            ActivityEntry(seq: 2, actor: "ai:claude", label: "Apply plan batch", summary: "Balanced Tuesday capacity around Design critique", blockCount: 2, createdAt: "2026-12-09T09:40:00Z", undone: false, reversible: true),
            ActivityEntry(seq: 1, actor: "desktop", label: "Complete item", summary: "Ship **SQLite WAL** undo log & FTS5 sync", blockCount: 1, createdAt: "2026-12-09T09:12:00Z", undone: false, reversible: true),
        ]
    }

    internal func sync<T>(_ work: () throws -> T) throws -> T {
        lock.lock()
        defer { lock.unlock() }
        return try work()
    }

    public func currentWeekStartDate() -> String { WeekDateHelpers.mondayOf(iso: fixedToday) }
    public func shiftWeekStartDate(_ weekStart: String, deltaWeeks: Int64) throws -> String {
        WeekDateHelpers.addDays(weekStart, Int(deltaWeeks) * 7)
    }
    public func validateExternalUrlString(_ url: String) throws -> String {
        guard let sanitized = KuroMarkdownParser.sanitizeExternalURL(url) else {
            throw KuroStoreError.validation("invalid external URL")
        }
        return sanitized.absoluteString
    }
    public func dataVersion() async throws -> Int64 { try sync { version } }
    public func readSettings() async throws -> KuroSettings { try sync { settings } }

    public func getWeek(_ weekStart: String) async throws -> WeekView {
        try sync {
            materializedWeeks.insert(WeekDateHelpers.mondayOf(iso: weekStart))
            return buildWeekViewLocked(weekStart)
        }
    }

    internal func buildWeekViewLocked(_ weekStart: String) -> WeekView {
        let norm = WeekDateHelpers.mondayOf(iso: weekStart)
        let wkId = "wk-\(norm)"
        let weekBlocks = blocks.filter { $0.weekId == wkId }
        var totalOpen: Int64 = 0
        var totalDone: Int64 = 0
        var totalPlanned: Int64 = 0
        let buckets: [DayBucket] = DayKey.all.map { dk in
            let list = weekBlocks.filter { $0.dayKey == dk }.sorted { $0.sortKey < $1.sortKey }
            let planned = list.reduce(Int64(0)) { $0 + ($1.minutes ?? 0) }
            let open = Int64(list.filter { $0.kind == .todo && !$0.done }.count)
            let done = Int64(list.filter { $0.kind == .todo && $0.done }.count)
            totalOpen += open
            totalDone += done
            if dk.isWeekday { totalPlanned += planned }
            return DayBucket(dayKey: dk, blocks: list, plannedMinutes: planned, openTodos: open, doneTodos: done)
        }
        return WeekView(
            id: wkId, startDate: norm, intention: intentions[norm] ?? "",
            reflectionMd: reflections[norm] ?? "", reviewed: reviewedWeeks.contains(norm), days: buckets,
            goals: goals, settings: settings, totalOpen: totalOpen, totalDone: totalDone,
            totalPlannedMinutes: totalPlanned, weekCapacityMinutes: settings.dayHours * 5 * 60,
            dataVersion: version
        )
    }

    public func setIntention(weekStart: String, intention: String) async throws -> String {
        try sync { intentions[weekStart] = intention; version += 1; return intention }
    }

    public func addBlock(_ input: AddBlockInput) async throws -> KuroBlock {
        try sync {
            let trimmed = input.textMd.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { throw KuroStoreError.validation("block text cannot be empty") }
            let blk = KuroBlock(id: UUID().uuidString, weekId: "wk-\(input.weekStart)", dayKey: input.dayKey, kind: input.kind, textMd: trimmed, done: false, minutes: input.minutes, carries: 0, goalId: input.goalId, sortKey: "z\(blocks.count)", updatedAt: "2026-12-09T12:00:00Z")
            blocks.append(blk)
            version += 1
            return blk
        }
    }

    public func updateBlockText(blockId: String, textMd: String) async throws -> KuroBlock {
        try sync {
            guard let idx = blocks.firstIndex(where: { $0.id == blockId }) else { throw KuroStoreError.notFound(blockId) }
            blocks[idx].textMd = textMd
            version += 1
            return blocks[idx]
        }
    }

    public func toggleTodo(blockId: String) async throws -> KuroBlock {
        try sync {
            guard let idx = blocks.firstIndex(where: { $0.id == blockId }) else { throw KuroStoreError.notFound(blockId) }
            blocks[idx].done.toggle()
            version += 1
            return blocks[idx]
        }
    }

    public func moveBlock(blockId: String, targetDay: DayKey, beforeBlockId: String?) async throws -> KuroBlock {
        try sync {
            guard let idx = blocks.firstIndex(where: { $0.id == blockId }) else { throw KuroStoreError.notFound(blockId) }
            blocks[idx].dayKey = targetDay
            if let bid = beforeBlockId, let bIdx = blocks.firstIndex(where: { $0.id == bid }) {
                blocks[idx].sortKey = String(blocks[bIdx].sortKey.dropLast()) + "0"
            } else {
                blocks[idx].sortKey = "z\(version)"
            }
            version += 1
            return blocks[idx]
        }
    }

    public func setBlockGoal(blockId: String, goalId: String?) async throws -> KuroBlock {
        try sync {
            guard let idx = blocks.firstIndex(where: { $0.id == blockId }) else { throw KuroStoreError.notFound(blockId) }
            blocks[idx].goalId = goalId
            version += 1
            return blocks[idx]
        }
    }

    public func setBlockMinutes(blockId: String, minutes: Int64?) async throws -> KuroBlock {
        try sync {
            guard let idx = blocks.firstIndex(where: { $0.id == blockId }) else { throw KuroStoreError.notFound(blockId) }
            blocks[idx].minutes = minutes
            version += 1
            return blocks[idx]
        }
    }

    public func deleteBlock(blockId: String) async throws {
        try sync {
            recordConnectorDeletionLocked(blockId: blockId)
            blocks.removeAll { $0.id == blockId }
            version += 1
        }
    }

    public func createGoal(name: String, hue: Int64) async throws -> KuroGoal {
        try sync {
            let g = KuroGoal(id: "g-\(UUID().uuidString.prefix(6))", name: name, hue: hue, archived: false, updatedAt: "2026-12-09T12:00:00Z")
            goals.append(g)
            version += 1
            return g
        }
    }

    public func archiveGoal(goalId: String) async throws {
        try sync {
            if let idx = goals.firstIndex(where: { $0.id == goalId }) { goals[idx].archived = true; version += 1 }
        }
    }

    public func updateSettings(_ patch: UpdateSettingsPatch) async throws -> KuroSettings {
        try sync {
            if let v = patch.theme { settings.theme = v }
            if let v = patch.density { settings.density = v }
            if let v = patch.surface { settings.surface = v }
            if let v = patch.dayHours { settings.dayHours = v }
            if let v = patch.captureShortcut { settings.captureShortcut = v }
            if let v = patch.obsidianDir { settings.obsidianDir = v.isEmpty ? nil : v }
            if let v = patch.obsidianExportSubdir {
                let clean = v.trimmingCharacters(in: .whitespacesAndNewlines).trimmingCharacters(in: CharacterSet(charactersIn: "/"))
                settings.obsidianExportSubdir = clean.isEmpty ? "Kuro Fetch" : clean
            }
            if let v = patch.aiProvider { settings.aiProvider = v.isEmpty ? nil : v }
            if let v = patch.aiModel { settings.aiModel = v.isEmpty ? nil : v }
            if let v = patch.aiOllamaUrl { settings.aiOllamaUrl = v.isEmpty ? nil : v }
            if let v = patch.calendarAutoSync { settings.calendarAutoSync = v }
            if let v = patch.hideMeetingTimes { settings.hideMeetingTimes = v }
            if let v = patch.soundEffects { settings.soundEffects = v }
            version += 1
            return settings
        }
    }

    public func triggerRollover(targetWeekStart: String) async throws -> RolloverSummary {
        RolloverSummary(fromWeekStart: WeekDateHelpers.addDays(targetWeekStart, -7), toWeekStart: targetWeekStart, carriedCount: 0, skippedExisting: 0)
    }

    public func searchBlocks(query: String, limit: Int64) async throws -> [SearchHit] {
        try sync {
            let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            guard !q.isEmpty else { return [] }
            return blocks.filter { $0.textMd.lowercased().contains(q) }.prefix(Int(limit)).map {
                let ws = $0.weekId == "wm-icebox" ? "1970-01-05" : String($0.weekId.dropFirst(3))
                return SearchHit(blockId: $0.id, weekStart: ws, dayKey: $0.dayKey, kind: $0.kind, textMd: $0.textMd, done: $0.done, goalId: $0.goalId)
            }
        }
    }

    public func importCalendarEvents(weekStart: String, events: [CalendarEventInput], reconcileSourcePrefix: String?) async throws -> CalendarImportSummary {
        CalendarImportSummary(weekStart: weekStart, added: 0, updated: 0, restored: 0, skipped: Int64(events.count), removedStale: 0)
    }
    public func importIcsFile(weekStart: String, filePath: String) async throws -> CalendarImportSummary {
        CalendarImportSummary(weekStart: weekStart, added: 0, updated: 0, restored: 0, skipped: 0, removedStale: 0)
    }
    public func exportWeekMarkdown(weekStart: String, targetPath: String) async throws -> ExportResult {
        ExportResult(path: targetPath, weekStart: weekStart, preservedNotes: true)
    }
    public func exportWeekToObsidian(weekStart: String) async throws -> ExportResult {
        try sync {
            guard let dir = settings.obsidianDir?.trimmingCharacters(in: .whitespacesAndNewlines), !dir.isEmpty else {
                throw KuroStoreError.validation("Choose your Obsidian vault in Settings to export weekly reviews.")
            }
            let expanded = (dir as NSString).expandingTildeInPath
            let subdir = settings.obsidianExportSubdir.trimmingCharacters(in: .whitespacesAndNewlines)
            let folder = subdir.isEmpty ? "Kuro Fetch" : subdir
            let dest = URL(fileURLWithPath: expanded).appendingPathComponent(folder).appendingPathComponent("\(weekStart) Week Review.md").path
            return ExportResult(path: dest, weekStart: weekStart, preservedNotes: false)
        }
    }
    public func undoLast() async throws -> String? { nil }
    public func redoLast() async throws -> String? { nil }
    public func getUndoStatus() async throws -> UndoStatus { UndoStatus(canUndo: false, canRedo: false, lastLabel: nil) }
    public func listRoutines() async throws -> [KuroRoutine] { try sync { routines } }
    public func addRoutine(_ input: AddRoutineInput) async throws -> KuroRoutine {
        try sync {
            let r = KuroRoutine(id: UUID().uuidString, textMd: input.textMd, days: input.days, minutes: input.minutes, goalId: input.goalId, updatedAt: "2026-12-09T12:00:00Z")
            routines.append(r)
            return r
        }
    }
    public func deleteRoutine(routineId: String) async throws { try sync { routines.removeAll { $0.id == routineId } } }
    public func seedWeekRoutines(weekStart: String) async throws -> Int64 { 0 }
    public func listIcebox() async throws -> [KuroBlock] { try sync { blocks.filter { $0.weekId == "wm-icebox" } } }
    public func addIceboxItem(textMd: String, minutes: Int64?, goalId: String?) async throws -> KuroBlock {
        try sync {
            let blk = KuroBlock(id: "ice-\(UUID().uuidString.prefix(6))", weekId: "wm-icebox", dayKey: .notes, kind: .todo, textMd: textMd, done: false, minutes: minutes, carries: 0, goalId: goalId, sortKey: "z", updatedAt: "2026-12-09T12:00:00Z")
            blocks.append(blk)
            version += 1
            return blk
        }
    }
    public func moveBlockToWeek(blockId: String, targetWeekStart: String, targetDay: DayKey) async throws -> KuroBlock {
        try sync {
            guard let idx = blocks.firstIndex(where: { $0.id == blockId }) else { throw KuroStoreError.notFound(blockId) }
            blocks[idx].weekId = targetWeekStart == "backlog" ? "wm-icebox" : "wk-\(targetWeekStart)"
            blocks[idx].dayKey = targetDay
            version += 1
            return blocks[idx]
        }
    }
    public func listArchivedWeeks(currentWeekStart: String) async throws -> [ArchiveWeekSummary] {
        try sync {
            let prev = WeekDateHelpers.addDays(currentWeekStart, -7)
            return [ArchiveWeekSummary(weekId: "wk-\(prev)", startDate: prev, intention: intentions[prev] ?? "", doneCount: 2, openCount: 0, plannedMinutes: 300)]
        }
    }
    public func goalBalance(weekStart: String) async throws -> [GoalBalanceRow] {
        try sync {
            let weekBlocks = blocks.filter { $0.weekId == "wk-\(weekStart)" }
            return goals.filter { !$0.archived }.map { g in
                let owned = weekBlocks.filter { $0.goalId == g.id }
                let done = owned.filter(\.done)
                let open = owned.filter { !$0.done }
                return GoalBalanceRow(
                    goalId: g.id, goalName: g.name, hue: g.hue,
                    doneMinutes: done.reduce(0) { $0 + ($1.minutes ?? 0) },
                    openMinutes: open.reduce(0) { $0 + ($1.minutes ?? 0) },
                    doneCount: Int64(done.count), openCount: Int64(open.count)
                )
            }
        }
    }
    public func getStaleItems(minCarries: Int64) async throws -> [StaleItem] {
        try sync {
            blocks.filter { !$0.done && $0.carries >= minCarries }.map {
                StaleItem(blockId: $0.id, weekStart: String($0.weekId.dropFirst(3)), dayKey: $0.dayKey, textMd: $0.textMd, carries: $0.carries, minutes: $0.minutes, goalId: $0.goalId)
            }
        }
    }
    public func closeDay(weekStart: String, fromDay: DayKey, toDay: DayKey, blockIds: [String]?) async throws -> CloseDayPlan {
        try sync {
            let open = blocks.filter { $0.weekId == "wk-\(weekStart)" && $0.dayKey == fromDay && $0.kind == .todo && !$0.done }
            if let ids = blockIds {
                for id in ids {
                    if let idx = blocks.firstIndex(where: { $0.id == id }) { blocks[idx].dayKey = toDay }
                }
                version += 1
                return CloseDayPlan(weekStart: weekStart, fromDay: fromDay, toDay: toDay, openBlockIds: ids, openTitles: open.map(\.textMd), applied: true)
            }
            return CloseDayPlan(weekStart: weekStart, fromDay: fromDay, toDay: toDay, openBlockIds: open.map(\.id), openTitles: open.map(\.textMd), applied: false)
        }
    }
    public func mineWeekDigest(weekStart: String) async throws -> String {
        "# Week of \(weekStart)\n\n- Completed **SQLite WAL** undo log & FTS5 sync (1h30m)\n- Active focus on Core Reliability and Design Craft"
    }
    public func planWorkback(tasks: [WorkbackTaskInput], anchorDate: String, mode: String, holidayDates: [String], planId: String? = nil) async throws -> WorkbackPlan {
        try sync {
            let dayH = max(1, Int(settings.dayHours))
            var cur = anchorDate
            let forward = mode == "forward"
            let stepDir = forward ? 1 : -1
            let ordered = forward ? tasks : tasks.reversed()
            var out: [ScheduledTask] = []
            for t in ordered {
                let days = max(1, (Int(t.estimateHours) + dayH - 1) / dayH)
                let first = cur
                var last = cur
                for _ in 1..<days { cur = WeekDateHelpers.addDays(cur, stepDir); last = cur }
                let s = forward ? first : last
                let e = forward ? last : first
                out.append(ScheduledTask(id: t.id, name: t.name, startDate: s, endDate: e, estimateHours: t.estimateHours, workingDaysUsed: Int64(days), late: !forward && s < fixedToday, dependsOn: t.dependsOn))
                cur = WeekDateHelpers.addDays(cur, stepDir)
            }
            let normalized = forward ? out : out.reversed()
            let fin = forward ? (normalized.last?.endDate ?? anchorDate) : (normalized.first?.startDate ?? anchorDate)
            return WorkbackPlan(anchorDate: anchorDate, mode: mode, finishDate: fin, tasks: normalized, lateTasks: normalized.filter(\.late).map(\.id))
        }
    }
    public func listWorkbackPlans() async throws -> [SavedWorkbackPlan] { try sync { savedPlans } }
    public func saveWorkbackPlan(_ input: SaveWorkbackPlanInput) async throws -> SavedWorkbackPlan {
        try sync {
            let plan = SavedWorkbackPlan(
                id: input.id ?? UUID().uuidString, name: input.name, anchorDate: input.anchorDate, mode: input.mode,
                updatedAt: "2026-12-09T12:00:00Z", holidayDates: input.holidayDates,
                steps: input.steps.map { SavedWorkbackStep(id: $0.id, stepKey: $0.id, name: $0.name, estimateHours: $0.estimateHours, dependsOn: $0.dependsOn, linkedBlockId: nil, linkedWeekStart: nil, linkedDayKey: nil, linkedDone: false) }
            )
            if let idx = savedPlans.firstIndex(where: { $0.id == plan.id }) { savedPlans[idx] = plan } else { savedPlans.append(plan) }
            return plan
        }
    }
    public func deleteWorkbackPlan(planId: String) async throws { try sync { savedPlans.removeAll { $0.id == planId } } }
    public func scheduleWorkbackPlan(planId: String) async throws -> SchedulePlanResult {
        let p = try sync { savedPlans.first { $0.id == planId } } ?? savedPlans[0]
        let computed = try await planWorkback(tasks: p.steps.map { WorkbackTaskInput(id: $0.stepKey, name: $0.name, estimateHours: $0.estimateHours, dependsOn: $0.dependsOn) }, anchorDate: p.anchorDate, mode: p.mode, holidayDates: p.holidayDates, planId: p.id)
        return SchedulePlanResult(plan: p, computed: computed, createdBlockIds: [], skippedAlreadyScheduled: Int64(p.steps.count))
    }
    public func listActivity(limit: Int64) async throws -> [ActivityEntry] {
        try await listActivityFiltered(limit: limit, actorFilter: nil, sinceSeq: nil)
    }

    public func listActivityFiltered(limit: Int64, actorFilter: String?, sinceSeq: Int64?) async throws -> [ActivityEntry] {
        try sync {
            let maxCount = max(1, min(Int(limit), 100))
            let filter = actorFilter?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            var out: [ActivityEntry] = []
            for entry in activity {
                if let sinceSeq, entry.seq <= sinceSeq { break }
                let actor = entry.actor.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                let matches: Bool
                switch filter {
                case nil, "", "all": matches = true
                case "desktop": matches = actor == "desktop"
                case "mcp": matches = actor == "mcp" || actor.hasPrefix("mcp:")
                case "ai": matches = actor == "mcp" || actor.hasPrefix("mcp:") || actor == "ai" || actor.hasPrefix("ai:")
                case "connector", "connectors": matches = actor == "connector" || actor.hasPrefix("connector:")
                default: matches = actor == filter
                }
                if matches { out.append(entry) }
                if out.count >= maxCount { break }
            }
            return out
        }
    }
    public func undoActivityEntry(seq: Int64) async throws -> String { "Reverted entry" }
    public func previewQuickCapture(raw: String, referenceWeekStart: String, defaultDay: DayKey) async throws -> ParsedCapture {
        ParsedCapture(weekStart: referenceWeekStart, dayKey: defaultDay, kind: .todo, textMd: raw.trimmingCharacters(in: .whitespaces), minutes: nil, goalId: nil, goalName: nil)
    }
    public func quickCapture(raw: String, referenceWeekStart: String, defaultDay: DayKey) async throws -> KuroBlock {
        try await addBlock(AddBlockInput(weekStart: referenceWeekStart, dayKey: defaultDay, kind: .todo, textMd: raw))
    }
    public func createBackup() async throws -> BackupInfo { BackupInfo(path: "/tmp/fixture-backup.db", bytes: 4096, prunedCount: 0) }
    public func exportJsonSnapshot() async throws -> String { "{\"schemaVersion\":3}" }
    public func exportJsonSnapshotTo(targetPath: String) async throws -> BackupInfo { BackupInfo(path: targetPath, bytes: 19, prunedCount: 0) }
    public func detectAiProviders(ollamaUrl: String?) async throws -> [AiProviderStatus] {
        [
            AiProviderStatus(id: "claude", label: "Claude Code", kind: "cli", installed: true, loggedIn: true, ready: true, version: "2.1.0", detail: "Signed in via CLI login", models: []),
            AiProviderStatus(id: "codex", label: "Codex", kind: "cli", installed: true, loggedIn: true, ready: true, version: "0.24.0", detail: "Logged in", models: []),
            AiProviderStatus(id: "agy", label: "Antigravity", kind: "cli", installed: true, loggedIn: false, ready: false, version: "1.8.0", detail: "CLI found (uses native agy login; auth not checked)", models: []),
            AiProviderStatus(id: "grok", label: "Grok Build", kind: "cli", installed: true, loggedIn: false, ready: false, version: "0.9.4", detail: "CLI found (uses native grok login; auth not checked)", models: []),
            AiProviderStatus(id: "ollama", label: "Local Ollama", kind: "local", installed: true, loggedIn: true, ready: true, version: nil, detail: "2 local models ready", models: ["qwen4:35b-a3b-nvfp4", "qwen3.6:35b-a3b-coding-nvfp4"]),
        ]
    }
    public func getMcpConnectInfo() async throws -> McpConnectInfo {
        let mcpPath = "/Applications/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp"
        let qBin = "'/Applications/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp'"
        return McpConnectInfo(
            mcpBinPath: mcpPath,
            mcpBinExists: true, translocated: false, dbPath: "/tmp/fixture.db", customDbEnv: false,
            clients: [
                McpClientCommand(id: "claude", label: "Claude Code", command: "claude mcp add --scope user kuro-fetch -- \(qBin)", note: "Uses --scope user so external sessions work in any folder."),
                McpClientCommand(id: "codex", label: "Codex", command: "codex mcp add kuro-fetch -- \(qBin)", note: "Registers kuro-fetch cleanly in ~/.codex/config.toml."),
                McpClientCommand(id: "agy", label: "Antigravity", command: "agy mcp add kuro-fetch -- \(qBin)", note: "Adds kuro-fetch as a stdio MCP tool server for `agy`."),
                McpClientCommand(id: "grok", label: "Grok Build", command: "grok mcp add kuro-fetch -- \(qBin)", note: "Adds kuro-fetch to `~/.grok` / Cursor MCP config."),
            ],
            desktopConfigJson: "{\"mcpServers\":{\"kuro-fetch\":{\"command\":\"\(mcpPath)\",\"args\":[]}}}",
            promptRecipes: [PromptRecipe(id: "rebalance", title: "Plan this week around meetings", prompt: "Inspect my current week via `get_week`.")]
        )
    }
    public func probeMcpServer() async throws -> McpProbeResult {
        McpProbeResult(ok: true, binaryPath: "/Applications/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp", toolCount: 44, detail: "Verified 44 MCP tools on isolated temp DB")
    }
    public func runAiPlan(weekStart: String, provider: String, model: String?, preset: String, userPrompt: String) async throws -> PlanProposalView {
        PlanProposalView(provider: provider, model: model, summary: "Sample rebalance plan", baseDataVersion: version, staleWarning: false, droppedCount: 0, mutations: [])
    }
    public func cancelAiPlan() {}
    public func shutdownAi() {}
    public func applyAiPlan(weekStart: String, provider: String, label: String, mutations: [ProposalMutationView]) async throws -> ApplyPlanBatchResult {
        ApplyPlanBatchResult(applied: Int64(mutations.count), skipped: 0, skippedReasons: [], undoLabel: label)
    }
}
