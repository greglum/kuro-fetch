import XCTest
import Shelfwake
@testable import KuroFetchKit

final class WorkbackAndViewLogicTests: XCTestCase {
    func testLaunchConfigParseAndDatabaseIsolationGuard() throws {
        let cfg = KuroLaunchConfig.parse(arguments: [
            "KuroFetch",
            "--harness",
            "--seed-fixture",
            "--view", "icebox",
            "--modal", "settings",
            "--surface", "oceanic",
            "--theme", "dark",
            "--density", "compact",
            "--high-contrast",
            "--size", "900x700",
            "--fixed-date", "2026-12-09",
            "--snapshot-out", "/tmp/kf_test.png",
            "--close-day-preview",
            "--settings-section", "ai",
        ])
        XCTAssertTrue(cfg.harnessMode)
        XCTAssertTrue(cfg.seedFixture)
        XCTAssertEqual(cfg.initialView, .backlog)
        XCTAssertEqual(cfg.initialModal, .settings)
        XCTAssertEqual(cfg.surfaceOverride, .oceanic)
        XCTAssertEqual(cfg.themeOverride, "dark")
        XCTAssertEqual(cfg.densityOverride, "compact")
        XCTAssertTrue(cfg.highContrastOverride)
        XCTAssertEqual(cfg.windowSize, CGSize(width: 900, height: 700))
        XCTAssertEqual(cfg.fixedDateIso, "2026-12-09")
        XCTAssertEqual(cfg.snapshotOut, "/tmp/kf_test.png")
        XCTAssertTrue(cfg.closeDayPreviewSample)
        XCTAssertEqual(cfg.settingsSection, "ai")

        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: [:]))
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": "   "]))
        let prodPath = (NSHomeDirectory() as NSString)
            .appendingPathComponent("Library/Application Support/com.greglum.kuro-fetch/kuro-fetch.db")
        let weekmarkPath = (NSHomeDirectory() as NSString)
            .appendingPathComponent("Library/Application Support/com.greglum.weekmark/weekmark.db")
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": prodPath]))
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": weekmarkPath]))

        let linkDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("kf_symlink_guard_\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: linkDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: linkDir) }
        let appSupportTarget = (NSHomeDirectory() as NSString)
            .appendingPathComponent("Library/Application Support/com.greglum.weekmark")
        let symlinkURL = linkDir.appendingPathComponent("alias")
        try FileManager.default.createSymbolicLink(atPath: symlinkURL.path, withDestinationPath: appSupportTarget)
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": symlinkURL.appendingPathComponent("weekmark.db").path]))

        let missingTarget = (NSHomeDirectory() as NSString)
            .appendingPathComponent("Library/Application Support/com.greglum.kuro-fetch-nonexistent-\(UUID().uuidString)")
        let danglingLink = linkDir.appendingPathComponent("dangling")
        try FileManager.default.createSymbolicLink(atPath: danglingLink.path, withDestinationPath: missingTarget)
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": danglingLink.appendingPathComponent("test.db").path]))

        let loopA = linkDir.appendingPathComponent("loopA")
        let loopB = linkDir.appendingPathComponent("loopB")
        try FileManager.default.createSymbolicLink(atPath: loopA.path, withDestinationPath: loopB.path)
        try FileManager.default.createSymbolicLink(atPath: loopB.path, withDestinationPath: loopA.path)
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": loopA.appendingPathComponent("loop.db").path]))

        let caseVariantPath = (NSHomeDirectory() as NSString)
            .appendingPathComponent("library/application support/com.greglum.kuro-fetch/kuro-fetch.db")
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": caseVariantPath]))

        var liveHarness = KuroLaunchConfig()
        liveHarness.harnessMode = true
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: liveHarness, env: [:]))
        XCTAssertTrue(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": "/tmp/kf_isolated/test.db"]))
        XCTAssertTrue(KuroLaunchConfig.parse(arguments: ["KuroFetch", "--fixed-date", "2026-12-09"]).harnessMode)

        let safeDb = "/tmp/kf_isolated/bench.db"
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: [:]))

        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_BENCH_LOG": "/tmp/bench.log"]))
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_BENCH_LOG": "/tmp/bench.log", "KURO_FETCH_DB": prodPath]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_BENCH_LOG": "/tmp/bench.log", "KURO_FETCH_DB": safeDb]))

        var seededConfig = KuroLaunchConfig()
        seededConfig.seedFixture = true
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: seededConfig, env: ["KURO_FETCH_BENCH_LOG": "/tmp/bench.log"]))
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: seededConfig, env: ["KURO_FETCH_BENCH_LOG": "/tmp/bench.log", "KURO_FETCH_DB": prodPath]))

        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_BENCH_EXIT": "1"]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_BENCH_EXIT": "1", "KURO_FETCH_DB": safeDb]))

        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": "1"]))
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": "true"]))
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": " 1 "]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": "0"]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": "false"]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": "1", "KURO_FETCH_DB": safeDb]))

        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["XCTestConfigurationFilePath": "/tmp/test.xctestconfiguration"]))
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["XCTestConfigurationFilePath": "/tmp/test.xctestconfiguration", "KURO_FETCH_DB": prodPath]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["XCTestConfigurationFilePath": "/tmp/test.xctestconfiguration", "KURO_FETCH_DB": safeDb]))
    }

    @MainActor
    func testWorkbackStateLifecyclePreservesDirtyDraftAndRejectsNonFiniteHours() async {
        let store = FixtureStoreClient()
        let model = AppModel(store: store, launchConfig: KuroLaunchConfig())
        await model.boot()
        await model.loadWorkbackPlans()
        XCTAssertNotNil(model.workback.computed)

        let beforeCount = model.workback.tasks.count
        for bad in ["inf", "nan", "1e30", "0", "1000"] {
            model.workback.newName = "Should stay in draft"
            model.workback.newHours = bad
            await model.addWorkbackTask()
            XCTAssertEqual(model.workback.tasks.count, beforeCount)
            XCTAssertEqual(model.workback.newName, "Should stay in draft")
        }

        model.workback.newName = "Final QA pass"
        model.workback.newHours = "4"
        await model.addWorkbackTask()
        XCTAssertEqual(model.workback.tasks.count, beforeCount + 1)
        XCTAssertTrue(model.workback.dirty)

        // Revisiting Workback while dirty must not overwrite unsaved steps.
        let dirtyCount = model.workback.tasks.count
        await model.loadWorkbackPlans()
        XCTAssertTrue(model.workback.dirty)
        XCTAssertEqual(model.workback.tasks.count, dirtyCount)

        let saved = await model.persistCurrentWorkbackPlan()
        XCTAssertNotNil(saved)
        XCTAssertFalse(model.workback.dirty)

        let badSave = await model.runMutation {
            throw KuroStoreError.validation("Simulated SQLite write failure")
        }
        XCTAssertFalse(badSave)
        model.shutdown()
    }

    @MainActor
    func testTop5CapacityLabelsActivityFiltersAndMcpProbe() async throws {
        let store = FixtureStoreClient()
        var cfg = KuroLaunchConfig()
        cfg.fixedDateIso = "2026-12-09"
        let model = AppModel(store: store, launchConfig: cfg)
        await model.boot()

        let thuLabel = MoveBlockCapacity.destinationLabel(for: .thu, week: model.week, todayIso: model.todayIso)
        XCTAssertTrue(thuLabel.contains("Thu Dec 10"), thuLabel)
        XCTAssertTrue(thuLabel.contains("6h30m free"), thuLabel)

        let wedLabel = MoveBlockCapacity.destinationLabel(for: .wed, week: model.week, todayIso: model.todayIso)
        XCTAssertTrue(wedLabel.contains("Today"), wedLabel)

        let mcpList = try await store.listActivityFiltered(limit: 5, actorFilter: "mcp", sinceSeq: nil)
        XCTAssertEqual(mcpList.count, 1)
        XCTAssertEqual(mcpList[0].actor, "mcp:codex")

        let probe = try await store.probeMcpServer()
        XCTAssertTrue(probe.ok)
        XCTAssertEqual(probe.toolCount, 44)

        await model.updateSettings(UpdateSettingsPatch(calendarAutoSync: true))
        XCTAssertEqual(model.week?.settings.calendarAutoSync, true)
        model.shutdown()
    }

    @MainActor
    func testRunMutationReturnsTrueAndSurfacesNoticeWhenRefreshFails() async throws {
        let store = RefreshFailingStoreWrapper(base: FixtureStoreClient())
        let model = AppModel(store: store, launchConfig: KuroLaunchConfig())
        await model.boot()
        XCTAssertTrue(model.isBooted)

        store.setFailGetWeek(true)
        let ok = await model.addBlock(dayKey: .mon, kind: .todo, textMd: "Committed before refresh failure")
        XCTAssertTrue(ok)
        XCTAssertEqual(model.notice, "Simulated refresh failure")

        let okWithToast = await model.runMutation({
            _ = try await store.addBlock(AddBlockInput(
                weekStart: model.weekStart,
                dayKey: .tue,
                kind: .todo,
                textMd: "Second commit",
                minutes: nil,
                goalId: nil
            ))
        }, toast: "Saved ok")
        XCTAssertTrue(okWithToast)
        XCTAssertEqual(model.notice, "Simulated refresh failure")

        store.setFailGetWeek(false)
        let persisted = try await store.getWeek(model.weekStart)
        XCTAssertTrue(persisted.bucket(for: .mon).blocks.contains(where: { $0.textMd == "Committed before refresh failure" }))
        XCTAssertTrue(persisted.bucket(for: .tue).blocks.contains(where: { $0.textMd == "Second commit" }))
        model.shutdown()
    }

    @MainActor
    func testCaptureAndMovePreserveRefreshErrorsAndRetainDraftOnWriteFailure() async throws {
        let store = RefreshFailingStoreWrapper(base: FixtureStoreClient())
        let model = AppModel(store: store, launchConfig: KuroLaunchConfig())
        await model.boot()
        XCTAssertTrue(model.isBooted)

        // 1. Capture commits, refresh fails -> dismissed sheet, 1 capture, error preserved.
        store.setFailGetWeek(true)
        model.openModal(.capture)
        XCTAssertEqual(model.activeModal, .capture)
        let capturedOnRefreshFail = await model.submitQuickCapture(
            raw: "Committed capture",
            referenceWeekStart: model.weekStart,
            defaultDay: .tue
        )
        XCTAssertTrue(capturedOnRefreshFail)
        XCTAssertNil(model.activeModal)
        XCTAssertEqual(store.quickCaptureCount(), 1)
        XCTAssertEqual(model.notice, "Simulated refresh failure")

        // 2. Write fails -> sheet remains open (draft retained), no extra capture.
        store.setFailGetWeek(false)
        store.setFailQuickCapture(true)
        model.openModal(.capture)
        let capturedOnWriteFail = await model.submitQuickCapture(
            raw: "Draft should stay",
            referenceWeekStart: model.weekStart,
            defaultDay: .wed
        )
        XCTAssertFalse(capturedOnWriteFail)
        XCTAssertEqual(model.activeModal, .capture)
        XCTAssertEqual(store.quickCaptureCount(), 1)
        XCTAssertEqual(model.notice, "Simulated capture write failure")

        // 3. Normal capture succeeds -> dismissed sheet + destination toast.
        store.setFailQuickCapture(false)
        let capturedOk = await model.submitQuickCapture(
            raw: "Normal capture",
            referenceWeekStart: model.weekStart,
            defaultDay: .thu
        )
        XCTAssertTrue(capturedOk)
        XCTAssertNil(model.activeModal)
        XCTAssertEqual(model.notice, "Captured to Thursday")

        // 4. Move with refresh failure preserves refresh error notice.
        let monBlock = try XCTUnwrap(model.week?.bucket(for: .mon).blocks.first)
        store.setFailGetWeek(true)
        let movedOnRefreshFail = await model.moveBlock(
            blockId: monBlock.id,
            targetDay: .fri,
            toast: "Moved to Friday"
        )
        XCTAssertTrue(movedOnRefreshFail)
        XCTAssertEqual(model.notice, "Simulated refresh failure")

        // 5. Move with healthy refresh shows destination toast.
        store.setFailGetWeek(false)
        let movedOk = await model.moveBlock(
            blockId: monBlock.id,
            targetDay: .wed,
            toast: "Moved to Wednesday"
        )
        XCTAssertTrue(movedOk)
        XCTAssertEqual(model.notice, "Moved to Wednesday")
        model.shutdown()
    }

    @MainActor
    func testMonotonicFocusTimerLifecycleAndMaxDurationClamping() async {
        let store = FixtureStoreClient()
        let model = AppModel(store: store, launchConfig: KuroLaunchConfig())
        var clockNow = ContinuousClock.now
        model.focusNow = { clockNow }

        let task = KuroBlock(
            id: "focus-1", weekId: "wk-2026-12-07", dayKey: .mon, kind: .todo,
            textMd: "Deep **Work**", done: false, minutes: 25, carries: 0,
            goalId: nil, sortKey: "a", updatedAt: "2026-12-09T09:00:00Z"
        )
        model.startFocus(block: task)
        XCTAssertTrue(model.focus.running)
        XCTAssertEqual(model.focus.plannedMinutes, 25)
        XCTAssertEqual(model.focus.remainingSeconds, 1500)

        // Delayed wake subtracts full elapsed monotonic duration.
        clockNow = clockNow.advanced(by: .seconds(12))
        model.reconcileFocusTimer()
        XCTAssertEqual(model.focus.remainingSeconds, 1488)
        XCTAssertTrue(model.focus.running)

        // Pause reconciles first, then excludes paused duration.
        clockNow = clockNow.advanced(by: .seconds(8))
        model.pauseFocus()
        XCTAssertFalse(model.focus.running)
        XCTAssertEqual(model.focus.remainingSeconds, 1480)
        clockNow = clockNow.advanced(by: .seconds(300))
        model.reconcileFocusTimer()
        XCTAssertEqual(model.focus.remainingSeconds, 1480)

        // Resume restarts baseline from remaining seconds.
        model.resumeFocus()
        XCTAssertTrue(model.focus.running)
        clockNow = clockNow.advanced(by: .seconds(10))
        model.reconcileFocusTimer()
        XCTAssertEqual(model.focus.remainingSeconds, 1470)

        // Reset while running restarts baseline with new duration.
        model.resetFocus(minutes: 1)
        XCTAssertTrue(model.focus.running)
        XCTAssertEqual(model.focus.plannedMinutes, 1)
        XCTAssertEqual(model.focus.remainingSeconds, 60)
        clockNow = clockNow.advanced(by: .seconds(15))
        model.reconcileFocusTimer()
        XCTAssertEqual(model.focus.remainingSeconds, 45)

        // Post-expiry wake completes exactly once.
        clockNow = clockNow.advanced(by: .seconds(120))
        model.reconcileFocusTimer()
        XCTAssertFalse(model.focus.running)
        XCTAssertEqual(model.focus.remainingSeconds, 0)
        XCTAssertNotNil(model.focus.completedAt)
        XCTAssertEqual(model.notice, "Focus session finished: Deep Work")

        model.notice = nil
        clockNow = clockNow.advanced(by: .seconds(5))
        model.reconcileFocusTimer()
        XCTAssertNil(model.notice)

        // Maximum Int64 / Int durations clamp safely and stay consistent.
        let hugeTask = KuroBlock(
            id: "focus-huge", weekId: "wk-2026-12-07", dayKey: .mon, kind: .todo,
            textMd: "Huge task", done: false, minutes: Int64.max, carries: 0,
            goalId: nil, sortKey: "b", updatedAt: "2026-12-09T09:00:00Z"
        )
        model.startFocus(block: hugeTask)
        let expectedMaxMins = Int.max / 60
        XCTAssertEqual(model.focus.plannedMinutes, expectedMaxMins)
        XCTAssertEqual(model.focus.remainingSeconds, expectedMaxMins * 60)
        clockNow = clockNow.advanced(by: .seconds(5))
        model.reconcileFocusTimer()
        XCTAssertEqual(model.focus.remainingSeconds, expectedMaxMins * 60 - 5)

        model.resetFocus(minutes: Int.max)
        XCTAssertEqual(model.focus.plannedMinutes, expectedMaxMins)
        XCTAssertEqual(model.focus.remainingSeconds, expectedMaxMins * 60)
        model.shutdown()
    }
}

private final class RefreshFailingStoreWrapper: KuroStoreClient, @unchecked Sendable {
    private let base: FixtureStoreClient
    private let lock = NSLock()
    private var failGetWeek = false
    private var failQuickCapture = false
    private var captureCount = 0

    init(base: FixtureStoreClient) { self.base = base }

    func setFailGetWeek(_ fail: Bool) {
        lock.withLock { failGetWeek = fail }
    }

    func setFailQuickCapture(_ fail: Bool) {
        lock.withLock { failQuickCapture = fail }
    }

    func quickCaptureCount() -> Int {
        lock.withLock { captureCount }
    }

    func currentWeekStartDate() -> String { base.currentWeekStartDate() }
    func shiftWeekStartDate(_ weekStart: String, deltaWeeks: Int64) throws -> String { try base.shiftWeekStartDate(weekStart, deltaWeeks: deltaWeeks) }
    func validateExternalUrlString(_ url: String) throws -> String { try base.validateExternalUrlString(url) }
    func dataVersion() async throws -> Int64 { try await base.dataVersion() }
    func readSettings() async throws -> KuroSettings { try await base.readSettings() }
    func getWeek(_ weekStart: String) async throws -> WeekView {
        if lock.withLock({ failGetWeek }) { throw KuroStoreError.validation("Simulated refresh failure") }
        return try await base.getWeek(weekStart)
    }
    func setIntention(weekStart: String, intention: String) async throws -> String { try await base.setIntention(weekStart: weekStart, intention: intention) }
    func addBlock(_ input: AddBlockInput) async throws -> KuroBlock { try await base.addBlock(input) }
    func updateBlockText(blockId: String, textMd: String) async throws -> KuroBlock { try await base.updateBlockText(blockId: blockId, textMd: textMd) }
    func toggleTodo(blockId: String) async throws -> KuroBlock { try await base.toggleTodo(blockId: blockId) }
    func moveBlock(blockId: String, targetDay: DayKey, beforeBlockId: String?) async throws -> KuroBlock { try await base.moveBlock(blockId: blockId, targetDay: targetDay, beforeBlockId: beforeBlockId) }
    func setBlockGoal(blockId: String, goalId: String?) async throws -> KuroBlock { try await base.setBlockGoal(blockId: blockId, goalId: goalId) }
    func setBlockMinutes(blockId: String, minutes: Int64?) async throws -> KuroBlock { try await base.setBlockMinutes(blockId: blockId, minutes: minutes) }
    func deleteBlock(blockId: String) async throws { try await base.deleteBlock(blockId: blockId) }
    func createGoal(name: String, hue: Int64) async throws -> KuroGoal { try await base.createGoal(name: name, hue: hue) }
    func archiveGoal(goalId: String) async throws { try await base.archiveGoal(goalId: goalId) }
    func updateSettings(_ patch: UpdateSettingsPatch) async throws -> KuroSettings { try await base.updateSettings(patch) }
    func triggerRollover(targetWeekStart: String) async throws -> RolloverSummary { try await base.triggerRollover(targetWeekStart: targetWeekStart) }
    func searchBlocks(query: String, limit: Int64) async throws -> [SearchHit] { try await base.searchBlocks(query: query, limit: limit) }
    func importCalendarEvents(weekStart: String, events: [CalendarEventInput], reconcileSourcePrefix: String?) async throws -> CalendarImportSummary { try await base.importCalendarEvents(weekStart: weekStart, events: events, reconcileSourcePrefix: reconcileSourcePrefix) }
    func importIcsFile(weekStart: String, filePath: String) async throws -> CalendarImportSummary { try await base.importIcsFile(weekStart: weekStart, filePath: filePath) }
    func exportWeekMarkdown(weekStart: String, targetPath: String) async throws -> ExportResult { try await base.exportWeekMarkdown(weekStart: weekStart, targetPath: targetPath) }
    func undoLast() async throws -> String? { try await base.undoLast() }
    func redoLast() async throws -> String? { try await base.redoLast() }
    func getUndoStatus() async throws -> UndoStatus { try await base.getUndoStatus() }
    func listRoutines() async throws -> [KuroRoutine] { try await base.listRoutines() }
    func addRoutine(_ input: AddRoutineInput) async throws -> KuroRoutine { try await base.addRoutine(input) }
    func deleteRoutine(routineId: String) async throws { try await base.deleteRoutine(routineId: routineId) }
    func seedWeekRoutines(weekStart: String) async throws -> Int64 { try await base.seedWeekRoutines(weekStart: weekStart) }
    func listIcebox() async throws -> [KuroBlock] { try await base.listIcebox() }
    func addIceboxItem(textMd: String, minutes: Int64?, goalId: String?) async throws -> KuroBlock { try await base.addIceboxItem(textMd: textMd, minutes: minutes, goalId: goalId) }
    func moveBlockToWeek(blockId: String, targetWeekStart: String, targetDay: DayKey) async throws -> KuroBlock { try await base.moveBlockToWeek(blockId: blockId, targetWeekStart: targetWeekStart, targetDay: targetDay) }
    func listArchivedWeeks(currentWeekStart: String) async throws -> [ArchiveWeekSummary] { try await base.listArchivedWeeks(currentWeekStart: currentWeekStart) }
    func goalBalance(weekStart: String) async throws -> [GoalBalanceRow] { try await base.goalBalance(weekStart: weekStart) }
    func getStaleItems(minCarries: Int64) async throws -> [StaleItem] { try await base.getStaleItems(minCarries: minCarries) }
    func closeDay(weekStart: String, fromDay: DayKey, toDay: DayKey, blockIds: [String]?) async throws -> CloseDayPlan { try await base.closeDay(weekStart: weekStart, fromDay: fromDay, toDay: toDay, blockIds: blockIds) }
    func mineWeekDigest(weekStart: String) async throws -> String { try await base.mineWeekDigest(weekStart: weekStart) }
    func planWorkback(tasks: [WorkbackTaskInput], anchorDate: String, mode: String, holidayDates: [String], planId: String?) async throws -> WorkbackPlan { try await base.planWorkback(tasks: tasks, anchorDate: anchorDate, mode: mode, holidayDates: holidayDates, planId: planId) }
    func listWorkbackPlans() async throws -> [SavedWorkbackPlan] { try await base.listWorkbackPlans() }
    func saveWorkbackPlan(_ input: SaveWorkbackPlanInput) async throws -> SavedWorkbackPlan { try await base.saveWorkbackPlan(input) }
    func deleteWorkbackPlan(planId: String) async throws { try await base.deleteWorkbackPlan(planId: planId) }
    func scheduleWorkbackPlan(planId: String) async throws -> SchedulePlanResult { try await base.scheduleWorkbackPlan(planId: planId) }
    func listActivity(limit: Int64) async throws -> [ActivityEntry] { try await base.listActivity(limit: limit) }
    func listActivityFiltered(limit: Int64, actorFilter: String?, sinceSeq: Int64?) async throws -> [ActivityEntry] { try await base.listActivityFiltered(limit: limit, actorFilter: actorFilter, sinceSeq: sinceSeq) }
    func undoActivityEntry(seq: Int64) async throws -> String { try await base.undoActivityEntry(seq: seq) }
    func previewQuickCapture(raw: String, referenceWeekStart: String, defaultDay: DayKey) async throws -> ParsedCapture { try await base.previewQuickCapture(raw: raw, referenceWeekStart: referenceWeekStart, defaultDay: defaultDay) }
    func quickCapture(raw: String, referenceWeekStart: String, defaultDay: DayKey) async throws -> KuroBlock {
        if lock.withLock({ failQuickCapture }) {
            throw KuroStoreError.validation("Simulated capture write failure")
        }
        let created = try await base.quickCapture(raw: raw, referenceWeekStart: referenceWeekStart, defaultDay: defaultDay)
        lock.withLock { captureCount += 1 }
        return created
    }
    func createBackup() async throws -> BackupInfo { try await base.createBackup() }
    func exportJsonSnapshot() async throws -> String { try await base.exportJsonSnapshot() }
    func exportJsonSnapshotTo(targetPath: String) async throws -> BackupInfo { try await base.exportJsonSnapshotTo(targetPath: targetPath) }
    func detectAiProviders(ollamaUrl: String?) async throws -> [AiProviderStatus] { try await base.detectAiProviders(ollamaUrl: ollamaUrl) }
    func getMcpConnectInfo() async throws -> McpConnectInfo { try await base.getMcpConnectInfo() }
    func probeMcpServer() async throws -> McpProbeResult { try await base.probeMcpServer() }
    func runAiPlan(weekStart: String, provider: String, model: String?, preset: String, userPrompt: String) async throws -> PlanProposalView { try await base.runAiPlan(weekStart: weekStart, provider: provider, model: model, preset: preset, userPrompt: userPrompt) }
    func cancelAiPlan() { base.cancelAiPlan() }
    func shutdownAi() { base.shutdownAi() }
    func applyAiPlan(weekStart: String, provider: String, label: String, mutations: [ProposalMutationView]) async throws -> ApplyPlanBatchResult { try await base.applyAiPlan(weekStart: weekStart, provider: provider, label: label, mutations: mutations) }
    func discoverStdioMcpServers() async throws -> [DiscoveredMcpServer] { try await base.discoverStdioMcpServers() }
    func inspectMcpServerTools(sourceClient: String, serverName: String, expectedConnectorId: String) async throws -> McpInspectResult { try await base.inspectMcpServerTools(sourceClient: sourceClient, serverName: serverName, expectedConnectorId: expectedConnectorId) }
    func pullMcpServerTool(sourceClient: String, serverName: String, expectedConnectorId: String, toolName: String, argumentsJson: String) async throws -> McpPullResult { try await base.pullMcpServerTool(sourceClient: sourceClient, serverName: serverName, expectedConnectorId: expectedConnectorId, toolName: toolName, argumentsJson: argumentsJson) }
    func scanObsidianDrafts(vaultDirOverride: String?) async throws -> ObsidianPullResult { try await base.scanObsidianDrafts(vaultDirOverride: vaultDirOverride) }
    func scanObsidianOutline(relPath: String, vaultDirOverride: String?) async throws -> [WorkbackTaskInput] { try await base.scanObsidianOutline(relPath: relPath, vaultDirOverride: vaultDirOverride) }
    func importExternalItems(weekStart: String, label: String, actor: String, items: [ExternalImportItem]) async throws -> ExternalImportResult { try await base.importExternalItems(weekStart: weekStart, label: label, actor: actor, items: items) }
    func listExternalLinksForWeek(weekStart: String) async throws -> [ExternalLinkInfo] { try await base.listExternalLinksForWeek(weekStart: weekStart) }
    func cancelConnectorRun() { base.cancelConnectorRun() }
    func runAiPlanWithContext(weekStart: String, provider: String, model: String?, preset: String, userPrompt: String, externalContext: [ExternalContextSnippet]) async throws -> PlanProposalView { try await base.runAiPlanWithContext(weekStart: weekStart, provider: provider, model: model, preset: preset, userPrompt: userPrompt, externalContext: externalContext) }
    func countUnrolledPreviousTodos(targetWeekStart: String) async throws -> Int64 { try await base.countUnrolledPreviousTodos(targetWeekStart: targetWeekStart) }
    func startNextWeek(currentWeekStart: String) async throws -> RolloverSummary { try await base.startNextWeek(currentWeekStart: currentWeekStart) }
    func markWeekReviewed(weekStart: String, reviewed: Bool) async throws -> Bool { try await base.markWeekReviewed(weekStart: weekStart, reviewed: reviewed) }
    func listAllGoals() async throws -> [KuroGoal] { try await base.listAllGoals() }
    func updateGoal(goalId: String, name: String?, hue: Int64?, archived: Bool?) async throws -> KuroGoal { try await base.updateGoal(goalId: goalId, name: name, hue: hue, archived: archived) }
    func updateRoutine(_ input: UpdateRoutineInput) async throws -> KuroRoutine { try await base.updateRoutine(input) }
    func listBackups() async throws -> [BackupEntry] { try await base.listBackups() }
    func restoreSqliteBackup(sourcePath: String) async throws -> BackupInfo { try await base.restoreSqliteBackup(sourcePath: sourcePath) }
    func restoreJsonSnapshotFrom(sourcePath: String) async throws -> BackupInfo { try await base.restoreJsonSnapshotFrom(sourcePath: sourcePath) }
    func prepMeetings(weekStart: String, eventBlockIds: [String]?, apply: Bool) async throws -> PrepMeetingsPlan { try await base.prepMeetings(weekStart: weekStart, eventBlockIds: eventBlockIds, apply: apply) }
    func bulkUpdateBlocks(blockIds: [String], action: BulkBlockAction) async throws -> BulkBlockResult { try await base.bulkUpdateBlocks(blockIds: blockIds, action: action) }
    func setWeekReflection(weekStart: String, reflectionMd: String) async throws -> String { try await base.setWeekReflection(weekStart: weekStart, reflectionMd: reflectionMd) }
    func peekWeek(weekStart: String) async throws -> WeekView? { try await base.peekWeek(weekStart: weekStart) }
    func placeBlock(_ request: PlaceBlockRequest) async throws -> KuroBlock { try await base.placeBlock(request) }
}
