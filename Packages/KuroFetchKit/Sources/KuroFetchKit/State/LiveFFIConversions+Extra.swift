#if os(macOS) && canImport(KuroFetchFFI)
import Foundation
import KuroFetchFFI

extension FFIMap {
    static func rolloverSummary(_ r: FfiRolloverSummary) -> RolloverSummary {
        RolloverSummary(
            fromWeekStart: r.fromWeekStart,
            toWeekStart: r.toWeekStart,
            carriedCount: r.carriedCount,
            skippedExisting: r.skippedExisting
        )
    }

    static func routine(_ r: FfiRoutine) -> KuroRoutine {
        KuroRoutine(
            id: r.id,
            textMd: r.textMd,
            days: r.days.map(dayKey),
            minutes: r.minutes,
            goalId: r.goalId,
            updatedAt: r.updatedAt
        )
    }

    static func ffiUpdateRoutineInput(_ input: UpdateRoutineInput) -> FfiUpdateRoutineInput {
        FfiUpdateRoutineInput(
            id: input.id,
            textMd: input.textMd,
            days: input.days.map(ffiDayKey),
            minutes: input.minutes,
            goalId: input.goalId
        )
    }

    static func backupEntry(_ e: FfiBackupEntry) -> BackupEntry {
        BackupEntry(path: e.path, filename: e.filename, bytes: e.bytes, modifiedAt: e.modifiedAt)
    }

    static func backupInfo(_ b: FfiBackupInfo) -> BackupInfo {
        BackupInfo(path: b.path, bytes: b.bytes, prunedCount: b.prunedCount)
    }

    static func prepMeetingsPlan(_ p: FfiPrepMeetingsPlan) -> PrepMeetingsPlan {
        PrepMeetingsPlan(
            weekStart: p.weekStart,
            items: p.items.map {
                PrepMeetingItem(
                    eventBlockId: $0.eventBlockId,
                    eventTitle: $0.eventTitle,
                    dayKey: dayKey($0.dayKey),
                    suggestedPrepDay: dayKey($0.suggestedPrepDay),
                    suggestedText: $0.suggestedText,
                    suggestedMinutes: $0.suggestedMinutes,
                    alreadyHasPrep: $0.alreadyHasPrep
                )
            },
            createdBlockIds: p.createdBlockIds,
            applied: p.applied
        )
    }

    static func ffiBulkAction(_ a: BulkBlockAction) -> FfiBulkBlockAction {
        switch a {
        case .moveToDay(let dayKey): return .moveToDay(dayKey: ffiDayKey(dayKey))
        case .moveToBacklog: return .moveToBacklog
        case .setDone(let done): return .setDone(done: done)
        case .setGoal(let goalId): return .setGoal(goalId: goalId)
        case .delete: return .delete
        }
    }

    static func ffiPlaceBlockInput(_ r: PlaceBlockRequest) -> FfiPlaceBlockInput {
        FfiPlaceBlockInput(
            blockId: r.blockId,
            expectedWeekId: r.expectedWeekId,
            expectedDayKey: ffiDayKey(r.expectedDayKey),
            targetWeekStart: r.targetWeekStart,
            targetDay: ffiDayKey(r.targetDay),
            beforeBlockId: r.beforeBlockId
        )
    }

    static func bulkResult(_ r: FfiBulkBlockResult) -> BulkBlockResult {
        BulkBlockResult(updatedCount: r.updatedCount, skippedCount: r.skippedCount, undoLabel: r.undoLabel)
    }
}
#endif
