#if os(macOS)
import XCTest
@testable import KuroFetchKit

final class LiveStoreIntegrationTests: XCTestCase {
    private func makeTempDBPath() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("kf_kit_tests_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("test.db")
    }

    func testCrudRolloverUndoActivityAndWorkback() async throws {
        let dbURL = try makeTempDBPath()
        defer { try? FileManager.default.removeItem(at: dbURL.deletingLastPathComponent()) }

        let store = try LiveFFIStoreClient.open(dbPath: dbURL.path)
        let weekStart = store.currentWeekStartDate()
        let prevWeek = try store.shiftWeekStartDate(weekStart, deltaWeeks: -1)

        let goal = try await store.createGoal(name: "Native Apple", hue: 4)
        let prevBlock = try await store.addBlock(
            AddBlockInput(weekStart: prevWeek, dayKey: .thu, kind: .todo, textMd: "Unfinished carry item", minutes: 45, goalId: goal.id)
        )
        XCTAssertEqual(prevBlock.goalId, goal.id)

        let rolled = try await store.triggerRollover(targetWeekStart: weekStart)
        XCTAssertGreaterThanOrEqual(rolled.carriedCount, 1)

        let added = try await store.addBlock(
            AddBlockInput(weekStart: weekStart, dayKey: .mon, kind: .todo, textMd: "Verify **SwiftUI** build", minutes: 60, goalId: goal.id)
        )
        let toggled = try await store.toggleTodo(blockId: added.id)
        XCTAssertTrue(toggled.done)

        let undoneLabel = try await store.undoLast()
        XCTAssertNotNil(undoneLabel)
        let afterUndo = try await store.getWeek(weekStart)
        let reloaded = afterUndo.bucket(for: .mon).blocks.first { $0.id == added.id }
        XCTAssertEqual(reloaded?.done, false)

        let redoneLabel = try await store.redoLast()
        XCTAssertNotNil(redoneLabel)

        let routine = try await store.addRoutine(
            AddRoutineInput(textMd: "Daily triage", days: [.mon, .wed], minutes: 15, goalId: goal.id)
        )
        let seededCount = try await store.seedWeekRoutines(weekStart: weekStart)
        XCTAssertEqual(seededCount, 2)
        try await store.deleteRoutine(routineId: routine.id)

        let iceboxItem = try await store.addIceboxItem(textMd: "Deferred idea", minutes: 30, goalId: nil)
        let iceboxList = try await store.listIcebox()
        XCTAssertTrue(iceboxList.contains { $0.id == iceboxItem.id })
        _ = try await store.moveBlockToWeek(blockId: iceboxItem.id, targetWeekStart: weekStart, targetDay: .fri)
        let iceboxAfter = try await store.listIcebox()
        XCTAssertFalse(iceboxAfter.contains { $0.id == iceboxItem.id })

        let savedPlan = try await store.saveWorkbackPlan(
            SaveWorkbackPlanInput(
                id: nil,
                name: "Ship Native",
                anchorDate: WeekDateHelpers.addDays(weekStart, 11),
                mode: "workback",
                holidayDates: [],
                steps: [
                    WorkbackTaskInput(id: "s1", name: "Core", estimateHours: 4, dependsOn: []),
                    WorkbackTaskInput(id: "s2", name: "UI", estimateHours: 8, dependsOn: ["s1"]),
                ],
                expectedUpdatedAt: nil
            )
        )
        let scheduled = try await store.scheduleWorkbackPlan(planId: savedPlan.id)
        XCTAssertEqual(scheduled.createdBlockIds.count, 2)
        try await store.deleteWorkbackPlan(planId: savedPlan.id)

        let activity = try await store.listActivity(limit: 20)
        XCTAssertFalse(activity.isEmpty)
        if let rev = activity.first(where: { $0.reversible && !$0.undone }) {
            let revertedLabel = try await store.undoActivityEntry(seq: rev.seq)
            XCTAssertFalse(revertedLabel.isEmpty)
        }
    }

    func testWalDataVersionAdvancesAcrossTwoClients() async throws {
        let dbURL = try makeTempDBPath()
        defer { try? FileManager.default.removeItem(at: dbURL.deletingLastPathComponent()) }

        let reader = try LiveFFIStoreClient.open(dbPath: dbURL.path)
        let writer = try LiveFFIStoreClient.open(dbPath: dbURL.path)
        let v0 = try await reader.dataVersion()
        let weekStart = writer.currentWeekStartDate()

        _ = try await writer.addBlock(
            AddBlockInput(weekStart: weekStart, dayKey: .tue, kind: .todo, textMd: "External writer edit", minutes: 30, goalId: nil)
        )
        let v1 = try await reader.dataVersion()
        XCTAssertNotEqual(v0, v1)
    }

    func testLockFreeAiCancellationDoesNotStallStoreQueue() async throws {
        let dbURL = try makeTempDBPath()
        defer { try? FileManager.default.removeItem(at: dbURL.deletingLastPathComponent()) }

        let store = try LiveFFIStoreClient.open(dbPath: dbURL.path)
        let weekStart = store.currentWeekStartDate()

        store.cancelAiPlan()
        let week = try await store.getWeek(weekStart)
        XCTAssertEqual(week.startDate, weekStart)
        store.shutdownAi()
    }

    @MainActor
    func testReflectionReadOnlyPeekAndStalePlacementAgainstCore() async throws {
        let dbURL = try makeTempDBPath()
        defer { try? FileManager.default.removeItem(at: dbURL.deletingLastPathComponent()) }

        let store = try LiveFFIStoreClient.open(dbPath: dbURL.path)
        let weekStart = store.currentWeekStartDate()

        // Reflection is normalized by core and read back on the week.
        let saved = try await store.setWeekReflection(weekStart: weekStart, reflectionMd: "\n\n**Shipped** the grid\nKept focus\r\n\n")
        XCTAssertEqual(saved, "**Shipped** the grid\nKept focus")
        let reloaded = try await store.getWeek(weekStart)
        XCTAssertEqual(reloaded.reflectionMd, saved)

        // Peeking a week that does not exist never creates it, even with routines to seed.
        _ = try await store.addRoutine(AddRoutineInput(textMd: "Weekly triage", days: [.mon], minutes: 15, goalId: nil))
        let farWeek = try store.shiftWeekStartDate(weekStart, deltaWeeks: 30)
        let firstPeek = try await store.peekWeek(weekStart: farWeek)
        XCTAssertNil(firstPeek)
        let secondPeek = try await store.peekWeek(weekStart: farWeek)
        XCTAssertNil(secondPeek, "A peek that inserted a row would make the second peek non-nil")
        _ = try await store.getWeek(farWeek)
        let afterCreate = try await store.peekWeek(weekStart: farWeek)
        XCTAssertEqual(afterCreate?.startDate, farWeek)

        // Guarded placement: a stale source is a conflict the app treats as "refresh and retry".
        let block = try await store.addBlock(
            AddBlockInput(weekStart: weekStart, dayKey: .mon, kind: .todo, textMd: "Drag me", minutes: nil, goalId: nil)
        )
        let original = KuroBlockDragPayload(block: block)
        let moved = try await store.placeBlock(original.placeRequest(targetWeekStart: weekStart, targetDay: .fri))
        XCTAssertEqual(moved.dayKey, .fri)
        do {
            _ = try await store.placeBlock(original.placeRequest(targetWeekStart: weekStart, targetDay: .tue))
            XCTFail("A placement from the old day must be rejected")
        } catch {
            XCTAssertTrue(AppModel.isStalePlacementError(error), "Unexpected error: \(error)")
        }
        XCTAssertFalse(AppModel.isStalePlacementError(KuroStoreError.invalidDate("bad")))

        let model = AppModel(store: store, launchConfig: KuroLaunchConfig())
        await model.boot()
        let placed = await model.placeBlock(original.placeRequest(targetWeekStart: weekStart, targetDay: .wed))
        XCTAssertFalse(placed)
        XCTAssertEqual(model.notice, AppModel.stalePlacementNotice)
        XCTAssertEqual(model.week?.bucket(for: .fri).blocks.contains { $0.id == block.id }, true)
        model.shutdown()
    }
}
#endif
