import Foundation

extension FixtureStoreClient {
    public func countUnrolledPreviousTodos(targetWeekStart: String) async throws -> Int64 {
        try sync {
            let norm = WeekDateHelpers.mondayOf(iso: targetWeekStart)
            let prevId = "wk-\(WeekDateHelpers.addDays(norm, -7))"
            let targetId = "wk-\(norm)"
            let existingTexts = Set(blocks.filter { $0.weekId == targetId }.map(\.textMd))
            return Int64(blocks.filter {
                $0.weekId == prevId
                    && $0.kind == .todo
                    && !$0.done
                    && !$0.id.hasPrefix("rt-")
                    && !existingTexts.contains($0.textMd)
            }.count)
        }
    }

    public func startNextWeek(currentWeekStart: String) async throws -> RolloverSummary {
        try sync {
            let curNorm = WeekDateHelpers.mondayOf(iso: currentWeekStart)
            let nextNorm = WeekDateHelpers.addDays(curNorm, 7)
            let fromId = "wk-\(curNorm)"
            let toId = "wk-\(nextNorm)"
            let existingTexts = Set(blocks.filter { $0.weekId == toId }.map(\.textMd))
            var carried: Int64 = 0
            var skipped: Int64 = 0
            let openTodos = blocks.filter {
                $0.weekId == fromId && $0.kind == .todo && !$0.done && !$0.id.hasPrefix("rt-")
            }
            for item in openTodos {
                if existingTexts.contains(item.textMd) {
                    skipped += 1
                    continue
                }
                blocks.append(KuroBlock(
                    id: "carry-\(item.id)-\(nextNorm)",
                    weekId: toId,
                    dayKey: .notes,
                    kind: .todo,
                    textMd: item.textMd,
                    done: false,
                    minutes: item.minutes,
                    carries: item.carries + 1,
                    goalId: item.goalId,
                    sortKey: "z\(blocks.count)",
                    updatedAt: "2026-12-09T12:00:00Z"
                ))
                carried += 1
            }
            if carried > 0 { version += 1 }
            return RolloverSummary(fromWeekStart: curNorm, toWeekStart: nextNorm, carriedCount: carried, skippedExisting: skipped)
        }
    }

    public func markWeekReviewed(weekStart: String, reviewed: Bool) async throws -> Bool {
        try sync {
            let norm = WeekDateHelpers.mondayOf(iso: weekStart)
            if reviewed { reviewedWeeks.insert(norm) } else { reviewedWeeks.remove(norm) }
            version += 1
            return reviewed
        }
    }

    public func listAllGoals() async throws -> [KuroGoal] {
        try sync { goals }
    }

    public func updateGoal(goalId: String, name: String?, hue: Int64?, archived: Bool?) async throws -> KuroGoal {
        try sync {
            guard let idx = goals.firstIndex(where: { $0.id == goalId }) else { throw KuroStoreError.notFound(goalId) }
            if let name {
                let clean = name.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !clean.isEmpty else { throw KuroStoreError.validation("goal name cannot be empty") }
                goals[idx].name = clean
            }
            if let hue { goals[idx].hue = ((hue % 6) + 6) % 6 }
            if let archived { goals[idx].archived = archived }
            version += 1
            return goals[idx]
        }
    }

    public func updateRoutine(_ input: UpdateRoutineInput) async throws -> KuroRoutine {
        try sync {
            guard let idx = routines.firstIndex(where: { $0.id == input.id }) else {
                throw KuroStoreError.notFound(input.id)
            }
            let clean = input.textMd.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !clean.isEmpty else { throw KuroStoreError.validation("routine text cannot be empty") }
            guard !input.days.isEmpty, !input.days.contains(.notes) else {
                throw KuroStoreError.validation("routines require Mon-Fri or Weekend days")
            }
            let updated = KuroRoutine(
                id: input.id, textMd: clean, days: input.days, minutes: input.minutes,
                goalId: input.goalId, updatedAt: "2026-12-09T12:00:00Z"
            )
            routines[idx] = updated
            version += 1
            return updated
        }
    }

    public func listBackups() async throws -> [BackupEntry] {
        [BackupEntry(path: "/tmp/kuro-fetch-2026-12-09.db", filename: "kuro-fetch-2026-12-09.db", bytes: 32768, modifiedAt: "2026-12-09T09:00:00Z")]
    }

    public func restoreSqliteBackup(sourcePath: String) async throws -> BackupInfo {
        try sync {
            version += 1
            return BackupInfo(path: sourcePath, bytes: 32768, prunedCount: 0)
        }
    }

    public func restoreJsonSnapshotFrom(sourcePath: String) async throws -> BackupInfo {
        try sync {
            version += 1
            return BackupInfo(path: sourcePath, bytes: 4096, prunedCount: 0)
        }
    }

    public func prepMeetings(weekStart: String, eventBlockIds: [String]?, apply: Bool) async throws -> PrepMeetingsPlan {
        try sync {
            let norm = WeekDateHelpers.mondayOf(iso: weekStart)
            let wkId = "wk-\(norm)"
            let events = blocks.filter { $0.weekId == wkId && $0.kind == .event && $0.dayKey != .notes }
            let items: [PrepMeetingItem] = events.map { ev in
                let title = KuroFormatters.displayBlockText(ev.textMd, kind: .event, hideMeetingTimes: true)
                let prepDay: DayKey = switch ev.dayKey {
                case .mon: .mon
                case .tue: .mon
                case .wed: .tue
                case .thu: .wed
                case .fri: .thu
                case .weekend: .fri
                case .notes: .notes
                }
                let text = "Prep: \(title)"
                let hasExisting = blocks.contains { $0.weekId == wkId && $0.textMd == text }
                return PrepMeetingItem(
                    eventBlockId: ev.id, eventTitle: title, dayKey: ev.dayKey,
                    suggestedPrepDay: prepDay, suggestedText: text, suggestedMinutes: 15,
                    alreadyHasPrep: hasExisting
                )
            }
            var created: [String] = []
            if apply {
                let selectedSet = eventBlockIds.map(Set.init)
                for item in items where !item.alreadyHasPrep && (selectedSet?.contains(item.eventBlockId) ?? true) {
                    let id = "prep-\(UUID().uuidString.prefix(6))"
                    blocks.append(KuroBlock(
                        id: id, weekId: wkId, dayKey: item.suggestedPrepDay, kind: .todo,
                        textMd: item.suggestedText, done: false, minutes: item.suggestedMinutes,
                        carries: 0, goalId: nil, sortKey: "z\(blocks.count)", updatedAt: "2026-12-09T12:00:00Z"
                    ))
                    created.append(id)
                }
                if !created.isEmpty { version += 1 }
            }
            return PrepMeetingsPlan(weekStart: norm, items: items, createdBlockIds: created, applied: apply)
        }
    }

    public func bulkUpdateBlocks(blockIds: [String], action: BulkBlockAction) async throws -> BulkBlockResult {
        try sync {
            let undoLabel: String
            switch action {
            case .moveToDay: undoLabel = "Bulk move items"
            case .moveToBacklog: undoLabel = "Bulk move to backlog"
            case .setDone(true): undoLabel = "Bulk complete items"
            case .setDone(false): undoLabel = "Bulk reopen items"
            case .setGoal: undoLabel = "Bulk assign goal"
            case .delete: undoLabel = "Bulk delete items"
            }
            var updated: Int64 = 0
            var skipped: Int64 = 0
            var seen: Set<String> = []
            for rawId in blockIds where seen.insert(rawId).inserted {
                guard let idx = blocks.firstIndex(where: { $0.id == rawId }) else {
                    skipped += 1
                    continue
                }
                switch action {
                case .moveToDay(let dayKey):
                    if blocks[idx].weekId == "wm-icebox" {
                        skipped += 1
                        continue
                    }
                    blocks[idx].dayKey = dayKey
                case .moveToBacklog:
                    if blocks[idx].weekId == "wm-icebox" && blocks[idx].dayKey == .notes {
                        skipped += 1
                        continue
                    }
                    blocks[idx].weekId = "wm-icebox"
                    blocks[idx].dayKey = .notes
                case .setDone(let done):
                    guard blocks[idx].kind == .todo else {
                        skipped += 1
                        continue
                    }
                    blocks[idx].done = done
                case .setGoal(let goalId):
                    blocks[idx].goalId = goalId
                case .delete:
                    blocks.remove(at: idx)
                }
                updated += 1
            }
            if updated > 0 { version += 1 }
            return BulkBlockResult(updatedCount: updated, skippedCount: skipped, undoLabel: undoLabel)
        }
    }
}
