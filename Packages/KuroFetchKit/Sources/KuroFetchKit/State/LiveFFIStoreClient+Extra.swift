#if os(macOS) && canImport(KuroFetchFFI)
import Foundation
import KuroFetchFFI

extension LiveFFIStoreClient {
    public func countUnrolledPreviousTodos(targetWeekStart: String) async throws -> Int64 {
        try await onStore { try $0.countUnrolledPreviousTodos(targetWeekStart: targetWeekStart) }
    }

    public func startNextWeek(currentWeekStart: String) async throws -> RolloverSummary {
        try await onStore {
            FFIMap.rolloverSummary(try $0.startNextWeek(currentWeekStart: currentWeekStart))
        }
    }

    public func markWeekReviewed(weekStart: String, reviewed: Bool) async throws -> Bool {
        try await onStore {
            try $0.markWeekReviewed(weekStart: weekStart, reviewed: reviewed)
        }
    }

    public func listAllGoals() async throws -> [KuroGoal] {
        try await onStore { try $0.listAllGoals().map(FFIMap.goal) }
    }

    public func updateGoal(goalId: String, name: String?, hue: Int64?, archived: Bool?) async throws -> KuroGoal {
        try await onStore {
            FFIMap.goal(try $0.updateGoal(goalId: goalId, name: name, hue: hue, archived: archived))
        }
    }

    public func updateRoutine(_ input: UpdateRoutineInput) async throws -> KuroRoutine {
        let ffiInput = FFIMap.ffiUpdateRoutineInput(input)
        return try await onStore {
            FFIMap.routine(try $0.updateRoutine(input: ffiInput))
        }
    }

    public func listBackups() async throws -> [BackupEntry] {
        try await onStore { try $0.listBackups().map(FFIMap.backupEntry) }
    }

    public func restoreSqliteBackup(sourcePath: String) async throws -> BackupInfo {
        try await onStore { FFIMap.backupInfo(try $0.restoreSqliteBackup(sourcePath: sourcePath)) }
    }

    public func restoreJsonSnapshotFrom(sourcePath: String) async throws -> BackupInfo {
        try await onStore { FFIMap.backupInfo(try $0.restoreJsonSnapshotFrom(sourcePath: sourcePath)) }
    }

    public func prepMeetings(weekStart: String, eventBlockIds: [String]?, apply: Bool) async throws -> PrepMeetingsPlan {
        try await onStore {
            FFIMap.prepMeetingsPlan(try $0.prepMeetings(weekStart: weekStart, eventBlockIds: eventBlockIds, apply: apply))
        }
    }

    public func bulkUpdateBlocks(blockIds: [String], action: BulkBlockAction) async throws -> BulkBlockResult {
        let ffiAction = FFIMap.ffiBulkAction(action)
        return try await onStore {
            FFIMap.bulkResult(try $0.bulkUpdateBlocks(blockIds: blockIds, action: ffiAction))
        }
    }

    public func setWeekReflection(weekStart: String, reflectionMd: String) async throws -> String {
        try await onStore { try $0.setWeekReflection(weekStart: weekStart, reflectionMd: reflectionMd) }
    }

    public func peekWeek(weekStart: String) async throws -> WeekView? {
        try await onStore { try $0.peekWeek(weekStart: weekStart).map(FFIMap.weekView) }
    }

    public func placeBlock(_ request: PlaceBlockRequest) async throws -> KuroBlock {
        let input = FFIMap.ffiPlaceBlockInput(request)
        return try await onStore { FFIMap.block(try $0.placeBlock(input: input)) }
    }
}
#endif
