import Foundation
import XCTest
@testable import KuroFetchKit

final class WaveUpgradesTests: XCTestCase {
    func testDisplayBlockTextHideMeetingTimes() {
        XCTAssertEqual(
            KuroFormatters.displayBlockText("**09:30** Design critique", kind: .event, hideMeetingTimes: true),
            "Design critique"
        )
        XCTAssertEqual(
            KuroFormatters.displayBlockText("**9:30 AM** Standup", kind: .event, hideMeetingTimes: true),
            "Standup"
        )
        XCTAssertEqual(
            KuroFormatters.displayBlockText("**All day** Offsite", kind: .event, hideMeetingTimes: true),
            "Offsite"
        )
        XCTAssertEqual(
            KuroFormatters.displayBlockText("**Q4** Planning", kind: .event, hideMeetingTimes: true),
            "**Q4** Planning"
        )
        XCTAssertEqual(
            KuroFormatters.displayBlockText("**09:30** Design critique", kind: .event, hideMeetingTimes: false),
            "**09:30** Design critique"
        )
        XCTAssertEqual(
            KuroFormatters.displayBlockText("**09:30** Follow up", kind: .todo, hideMeetingTimes: true),
            "**09:30** Follow up"
        )
    }

    @MainActor
    func testWorkbackMultiDepCycleGuardAndObsidianOutlineImport() async {
        let model = AppModel(store: FixtureStoreClient())
        await model.boot()
        await model.loadWorkbackPlans()

        model.workback.tasks = [
            WorkbackTaskInput(id: "a", name: "Spec", estimateHours: 4, dependsOn: []),
            WorkbackTaskInput(id: "b", name: "Core", estimateHours: 6, dependsOn: ["a"]),
            WorkbackTaskInput(id: "c", name: "Ship", estimateHours: 4, dependsOn: ["b"]),
        ]

        XCTAssertTrue(AppModel.wouldCreateWorkbackCycle(taskId: "a", candidateDepId: "c", tasks: model.workback.tasks))
        XCTAssertFalse(AppModel.wouldCreateWorkbackCycle(taskId: "c", candidateDepId: "a", tasks: model.workback.tasks))

        // Multi-dep addition succeeds when acyclic; cyclic addition is rejected cleanly.
        await model.toggleWorkbackTaskDep(id: "c", depId: "a")
        XCTAssertEqual(model.workback.tasks[2].dependsOn, ["b", "a"])

        await model.toggleWorkbackTaskDep(id: "a", depId: "c")
        XCTAssertEqual(model.workback.tasks[0].dependsOn, [])

        await model.renameWorkbackTask(id: "a", name: "API Contract")
        XCTAssertEqual(model.workback.tasks[0].name, "API Contract")

        model.workback.planName = "Untitled Plan"
        await model.importWorkbackFromObsidian(relativePath: "Projects/Launch.md")
        XCTAssertEqual(model.workback.tasks.count, 2)
        XCTAssertEqual(model.workback.tasks[0].id, "obs-1")
        XCTAssertEqual(model.workback.tasks[1].dependsOn, ["obs-1"])
        XCTAssertEqual(model.workback.planName, "Launch")
    }

    @MainActor
    func testRolloverSnoozeAndBulkSelectionClearing() async {
        defer { UserDefaults.standard.removeObject(forKey: AppModel.snoozedRolloverDefaultsKey) }
        UserDefaults.standard.removeObject(forKey: AppModel.snoozedRolloverDefaultsKey)

        var desktopConfig = KuroLaunchConfig()
        desktopConfig.fixedDateIso = "2026-12-09"
        desktopConfig.harnessMode = false
        let model = AppModel(
            store: FixtureStoreClient(),
            launchConfig: desktopConfig
        )
        await model.boot()
        XCTAssertFalse(model.isRolloverSnoozedToday)
        model.snoozeRolloverToday()
        XCTAssertTrue(model.isRolloverSnoozedToday)

        var harnessConfig = KuroLaunchConfig()
        harnessConfig.fixedDateIso = "2026-12-09"
        harnessConfig.harnessMode = true
        let harnessModel = AppModel(
            store: FixtureStoreClient(),
            launchConfig: harnessConfig
        )
        await harnessModel.boot()
        XCTAssertFalse(harnessModel.isRolloverSnoozedToday)
        harnessModel.snoozeRolloverToday()
        XCTAssertFalse(harnessModel.isRolloverSnoozedToday)

        model.toggleBlockSelection("b-2")
        XCTAssertTrue(model.selectionMode)
        XCTAssertEqual(model.selectedBlockIds, ["b-2"])

        await model.selectView(.review)
        XCTAssertFalse(model.selectionMode)
        XCTAssertTrue(model.selectedBlockIds.isEmpty)

        await model.selectView(.week)
        model.toggleBlockSelection("b-3")
        XCTAssertTrue(model.selectionMode)
        await model.shiftWeek(1)
        XCTAssertFalse(model.selectionMode)
        XCTAssertTrue(model.selectedBlockIds.isEmpty)
    }

    // MARK: - Wave B2a

    private static let fixtureGoals = [
        KuroGoal(id: "g-core", name: "Core Reliability", hue: 0, archived: false, updatedAt: "2026-12-07T08:00:00Z"),
        KuroGoal(id: "g-ux", name: "Design Craft", hue: 1, archived: false, updatedAt: "2026-12-07T08:00:00Z"),
    ]

    @MainActor
    private func makeModel(harness: Bool) async -> AppModel {
        var config = KuroLaunchConfig()
        config.fixedDateIso = "2026-12-09"
        config.harnessMode = harness
        let model = AppModel(store: FixtureStoreClient(), launchConfig: config)
        await model.boot()
        return model
    }

    @MainActor
    func testTodayQuickParseKeepsDayWordsAndPrefixesLiteralAndSavesWhatItPreviews() async throws {
        let goals = Self.fixtureGoals
        let full = TodayQuickParse.parse("Ship spec #core 45m", goals: goals)
        XCTAssertEqual(full.cleanedText, "Ship spec")
        XCTAssertEqual(full.minutes, 45)
        XCTAssertEqual(full.goalId, "g-core")
        XCTAssertEqual(full.goalHue, 0)

        let dayWord = TodayQuickParse.parse("tomorrow Draft notes 1h30", goals: goals)
        XCTAssertEqual(dayWord.cleanedText, "tomorrow Draft notes")
        XCTAssertEqual(dayWord.minutes, 90)
        XCTAssertNil(dayWord.goalId)

        let event = TodayQuickParse.parse("@ fri Design sync #design", goals: goals)
        XCTAssertEqual(event.cleanedText, "@ fri Design sync")
        XCTAssertEqual(event.goalId, "g-ux")

        let unknown = TodayQuickParse.parse("- Review PR #unknown", goals: goals)
        XCTAssertEqual(unknown.cleanedText, "- Review PR #unknown")
        XCTAssertNil(unknown.goalId)

        XCTAssertNil(TodayQuickParse.parse("45m", goals: goals).minutes, "A bare duration stays as the title")
        XCTAssertNil(TodayQuickParse.parse("Call vendor 45min", goals: goals).minutes)
        XCTAssertTrue(TodayQuickParse.parse("  #core  ", goals: goals).isEmpty)

        let model = await makeModel(harness: true)
        let saved = await model.addTodayTask(raw: "Ship spec #core 45m")
        XCTAssertTrue(saved)
        let today = try XCTUnwrap(model.todaySnapshot?.bucket(for: model.todayDayKey))
        let block = try XCTUnwrap(today.blocks.first { $0.textMd == "Ship spec" })
        XCTAssertEqual(block.kind, .todo)
        XCTAssertEqual(block.minutes, 45)
        XCTAssertEqual(block.goalId, "g-core")
        model.shutdown()
    }

    @MainActor
    func testBlockDragPayloadRoundTripRejectsForeignTextAndRoutesNavigationDrops() {
        let payload = KuroBlockDragPayload(blockId: "b-1", sourceWeekId: "wk-2026-12-07", sourceDayKey: .tue)
        let encoded = payload.encodedString()
        XCTAssertTrue(encoded.hasPrefix(KuroBlockDragPayload.prefix))
        XCTAssertEqual(KuroBlockDragPayload.decode(encoded), payload)

        XCTAssertNil(KuroBlockDragPayload.decode("b-1"), "A bare block id from another app is not a payload")
        XCTAssertNil(KuroBlockDragPayload.decode("Buy milk"))
        XCTAssertNil(KuroBlockDragPayload.decode(KuroBlockDragPayload.prefix + "{not json"))
        XCTAssertNil(KuroBlockDragPayload.decode(KuroBlockDragPayload.prefix + #"{"blockId":" ","sourceWeekId":"wk","sourceDayKey":"mon"}"#))
        XCTAssertNil(KuroBlockDragPayload.decode(encoded + String(repeating: " ", count: KuroBlockDragPayload.maxEncodedBytes)))

        let request = payload.placeRequest(targetWeekStart: "2026-12-14", targetDay: .fri, beforeBlockId: "b-9")
        XCTAssertEqual(request.expectedWeekId, "wk-2026-12-07")
        XCTAssertEqual(request.expectedDayKey, .tue)
        XCTAssertEqual(request.beforeBlockId, "b-9")

        // Prev/Next keep the day; Backlog items have no day and land in Notes.
        XCTAssertEqual(KuroDropRouting.adjacentWeek(payload, targetWeekStart: "2026-12-14")?.targetDay, .tue)
        let parked = KuroBlockDragPayload(blockId: "i-1", sourceWeekId: "wm-icebox", sourceDayKey: .notes)
        XCTAssertEqual(KuroDropRouting.adjacentWeek(parked, targetWeekStart: "2026-12-14")?.targetDay, .notes)
        XCTAssertNil(KuroDropRouting.backlog(parked), "Backlog onto Backlog is a no-op")
        XCTAssertEqual(KuroDropRouting.backlog(payload)?.targetWeekStart, "icebox")
        XCTAssertNil(KuroDropRouting.thisWeek(payload, currentWeekStart: "2026-12-07", currentWeekId: "wk-2026-12-07"))
        XCTAssertEqual(
            KuroDropRouting.thisWeek(parked, currentWeekStart: "2026-12-07", currentWeekId: "wk-2026-12-07")?.targetDay,
            .notes
        )
    }

    @MainActor
    func testRevealBlockHighlightsFoundBlocksAndReportsMissingOnes() async throws {
        let model = await makeModel(harness: true)
        await model.selectView(.today)
        let week = try XCTUnwrap(model.week)
        let target = try XCTUnwrap(week.days.flatMap(\.blocks).first)

        await model.revealBlock(weekStart: week.startDate, dayKey: target.dayKey, blockId: target.id)
        XCTAssertEqual(model.activeView, .week)
        XCTAssertEqual(model.highlightedBlockId, target.id)

        await model.revealBlock(weekStart: week.startDate, dayKey: .mon, blockId: "gone")
        XCTAssertNil(model.highlightedBlockId)
        XCTAssertEqual(model.notice, AppModel.revealMissingNotice)

        let parked = try await model.store.addIceboxItem(textMd: "Parked idea", minutes: nil, goalId: nil)
        await model.revealBlock(weekStart: "icebox", dayKey: .notes, blockId: parked.id)
        XCTAssertEqual(model.activeView, .backlog)
        XCTAssertEqual(model.highlightedBlockId, parked.id)
        XCTAssertTrue(model.iceboxItems.contains { $0.id == parked.id })
        model.shutdown()
    }

    @MainActor
    func testTodaySnapshotStaysOnCurrentWeekWhileBrowsingAnotherWeek() async throws {
        let model = await makeModel(harness: true)
        let current = model.currentWeekStartIso
        await model.shiftWeek(1)
        XCTAssertNotEqual(model.week?.startDate, current)
        XCTAssertEqual(model.todaySnapshot?.startDate, current)

        let saved = await model.addTodayTask(raw: "Added while browsing 30m")
        XCTAssertTrue(saved)
        let todayBlocks = model.todaySnapshot?.bucket(for: model.todayDayKey).blocks ?? []
        XCTAssertTrue(todayBlocks.contains { $0.textMd == "Added while browsing" && $0.minutes == 30 })
        let browsed = model.week?.days.flatMap(\.blocks) ?? []
        XCTAssertFalse(browsed.contains { $0.textMd == "Added while browsing" })

        await model.selectView(.today)
        XCTAssertNotEqual(model.week?.startDate, current, "Entering Today preserves the browsed historical week")
        XCTAssertEqual(model.todaySnapshot?.startDate, current)
        model.shutdown()
    }

    @MainActor
    func testCelebrationsFireOnlyForTheirMilestones() async throws {
        let model = await makeModel(harness: false)
        let todayKey = model.todayDayKey
        _ = await model.addTodayTask(raw: "Last open task")
        let todayTodos = { (model.todaySnapshot?.bucket(for: todayKey).blocks ?? []).filter { $0.kind == .todo } }
        let open = todayTodos().filter { !$0.done }
        XCTAssertFalse(open.isEmpty)

        // A todo on another day never clears today.
        if let other = model.week?.days.first(where: { $0.dayKey != todayKey })?.blocks.first(where: { $0.kind == .todo }) {
            await model.toggleTodo(blockId: other.id)
            XCTAssertNil(model.activeCelebration)
        }
        for block in open.dropLast() {
            await model.toggleTodo(blockId: block.id)
            XCTAssertNil(model.activeCelebration, "Open todos remain, so no celebration yet")
        }
        await model.toggleTodo(blockId: try XCTUnwrap(open.last).id)
        let cleared = try XCTUnwrap(model.activeCelebration)
        XCTAssertEqual(cleared.kind, .todayComplete)

        model.clearCelebration(id: UUID())
        XCTAssertNotNil(model.activeCelebration, "Clearing another event leaves the current one")
        model.clearCelebration(id: cleared.id)
        XCTAssertNil(model.activeCelebration)

        // Reopening a task is not a milestone.
        await model.toggleTodo(blockId: try XCTUnwrap(open.last).id)
        XCTAssertNil(model.activeCelebration)

        await model.setWeekReviewed(true)
        XCTAssertEqual(model.activeCelebration?.kind, .weekReviewed)
        model.activeCelebration = nil
        await model.setWeekReviewed(true)
        XCTAssertNil(model.activeCelebration, "Re-marking a reviewed week does not celebrate again")
        await model.setWeekReviewed(false)
        XCTAssertNil(model.activeCelebration)
        await model.setWeekReviewed(true)
        XCTAssertEqual(model.activeCelebration?.kind, .weekReviewed, "Unreviewing and re-reviewing fires once on the new transition")
        model.activeCelebration = nil

        var clockNow = ContinuousClock.now
        model.focusNow = { clockNow }
        model.startFocus(block: try XCTUnwrap(open.first), defaultMinutes: 1)
        clockNow = clockNow.advanced(by: .seconds(10))
        model.reconcileFocusTimer()
        XCTAssertNil(model.activeCelebration)
        model.resetFocus(minutes: 1)
        clockNow = clockNow.advanced(by: .seconds(120))
        model.reconcileFocusTimer()
        XCTAssertEqual(model.activeCelebration?.kind, .focusFinished)
        model.shutdown()

        let harness = await makeModel(harness: true)
        await harness.setWeekReviewed(true)
        XCTAssertNil(harness.activeCelebration, "Harness runs never show the overlay")
        harness.shutdown()
    }

    @MainActor
    func testCaptureShortcutRegistersWithHostBeforeSavingAndKeepsOldOnRejection() async throws {
        final class Calls {
            var shortcuts: [String] = []
            var persistedAtRegister: [String] = []
        }
        struct Rejected: LocalizedError { var errorDescription: String? { "Shortcut is taken" } }
        let model = await makeModel(harness: true)
        let calls = Calls()
        model.onRegisterHotkey = { [weak model] shortcut in
            calls.shortcuts.append(shortcut)
            calls.persistedAtRegister.append(model?.week?.settings.captureShortcut ?? "")
            return shortcut == "Cmd+Alt+Z" ? .failure(Rejected()) : .success("active (\(shortcut))")
        }

        let accepted = await model.updateCaptureShortcut("Cmd+Ctrl+K")
        XCTAssertEqual(try accepted.get(), "Cmd+Ctrl+K")
        XCTAssertEqual(model.week?.settings.captureShortcut, "Cmd+Ctrl+K")
        XCTAssertEqual(model.shortcutStatus, "active (Cmd+Ctrl+K)")

        let rejected = await model.updateCaptureShortcut("Cmd+Alt+Z")
        XCTAssertThrowsError(try rejected.get())
        XCTAssertEqual(model.week?.settings.captureShortcut, "Cmd+Ctrl+K", "A host rejection never persists")
        XCTAssertEqual(model.notice, "Shortcut is taken")
        XCTAssertEqual(calls.shortcuts, ["Cmd+Ctrl+K", "Cmd+Alt+Z"])
        XCTAssertEqual(calls.persistedAtRegister, ["CmdOrCtrl+Alt+W", "Cmd+Ctrl+K"], "The host registers before anything is saved")

        typealias Rules = HotkeyCaptureRules
        XCTAssertEqual(Rules.evaluate(key: "escape", command: false, option: false, control: false, shift: false), .cancel)
        XCTAssertEqual(Rules.evaluate(key: "w", command: true, option: true, control: false, shift: false), .accept("Cmd+Alt+W"))
        XCTAssertEqual(Rules.evaluate(key: "space", command: false, option: false, control: true, shift: true), .accept("Ctrl+Shift+Space"))
        XCTAssertEqual(Rules.evaluate(key: "comma", command: true, option: true, control: false, shift: false), .accept("Cmd+Alt+Comma"))
        XCTAssertEqual(Rules.evaluate(key: "k", command: true, option: false, control: false, shift: true), .accept("Cmd+Shift+K"))
        for (key, cmd, shift) in [("w", false, false), ("k", false, true), ("q", true, false), ("comma", true, false), ("period", true, false), ("tab", true, false), ("space", true, false)] {
            guard case .reject = Rules.evaluate(key: key, command: cmd, option: false, control: false, shift: shift) else {
                return XCTFail("Expected \(key) cmd=\(cmd) shift=\(shift) to be rejected")
            }
        }
        guard case .reject = Rules.evaluate(key: "escape", command: true, option: false, control: false, shift: false),
              case .reject = Rules.evaluate(key: nil, command: true, option: true, control: false, shift: false) else {
            return XCTFail("Escape with modifiers and unsupported keys must be rejected")
        }
        model.shutdown()
    }
}
