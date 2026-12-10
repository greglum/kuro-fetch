import Foundation

public extension AppModel {
    /// Re-reads the current week without creating it. Nil means the week has no row yet.
    /// Keeps the last snapshot on read errors; the next refresh retries.
    func refreshTodaySnapshot() async {
        todaySnapshotSeq += 1
        let seq = todaySnapshotSeq
        let target = currentWeekStartIso
        let snapshot: WeekView?
        do {
            snapshot = try await store.peekWeek(weekStart: target)
        } catch {
            return
        }
        guard seq == todaySnapshotSeq, target == currentWeekStartIso else { return }
        todaySnapshot = snapshot
        reconcileTodayCelebration(in: snapshot)
    }

    /// Adds a todo to today in the current week, whatever week is on screen. Kind prefixes and
    /// day words stay literal; only a trailing duration and one `#goal` tag are parsed.
    @discardableResult
    func addTodayTask(raw: String) async -> Bool {
        let goals = todaySnapshot?.goals ?? week?.goals ?? []
        let parsed = TodayQuickParse.parse(raw, goals: goals)
        guard !parsed.isEmpty else { return false }
        let target = currentWeekStartIso
        let day = todayDayKey
        return await runMutation {
            _ = try await store.addBlock(AddBlockInput(
                weekStart: target,
                dayKey: day,
                kind: .todo,
                textMd: parsed.cleanedText,
                minutes: parsed.minutes,
                goalId: parsed.goalId
            ))
        }
    }
}
