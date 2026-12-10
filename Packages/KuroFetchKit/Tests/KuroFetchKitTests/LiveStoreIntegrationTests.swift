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
        let rev = try XCTUnwrap(activity.first(where: { $0.reversible && !$0.undone }))
        let revertedLabel = try await store.undoActivityEntry(seq: rev.seq)
        XCTAssertFalse(revertedLabel.isEmpty)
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

        do {
            _ = try await store.getWeek("not-a-date")
            XCTFail("expected invalidDate")
        } catch let err as KuroStoreError {
            guard case .invalidDate = err else {
                XCTFail("unexpected error: \(err)")
                return
            }
        }

        do {
            _ = try await store.toggleTodo(blockId: "missing-block-id")
            XCTFail("expected notFound")
        } catch let err as KuroStoreError {
            guard case .notFound = err else {
                XCTFail("unexpected error: \(err)")
                return
            }
        }

        store.shutdownAi()
        do {
            _ = try await store.runAiPlan(weekStart: weekStart, provider: "ollama", model: nil, preset: "rebalance", userPrompt: "")
            XCTFail("expected cancelled after shutdownAi")
        } catch KuroStoreError.cancelled {
        }
    }
}
#endif
