import Foundation

public extension AppModel {
    /// Shows the overlay (not in harness mode) and plays the matching sound and haptic cue.
    func triggerCelebration(_ kind: KuroCelebrationKind) {
        if !launchConfig.harnessMode {
            activeCelebration = KuroCelebrationEvent(kind: kind)
        }
        KuroFeedbackPlayer.play(
            kind: kind,
            soundEffectsEnabled: week?.settings.soundEffects ?? false,
            harnessMode: launchConfig.harnessMode
        )
    }

    /// Clears only the event the overlay finished, so a newer celebration is not cut short.
    func clearCelebration(id: UUID) {
        if activeCelebration?.id == id {
            activeCelebration = nil
        }
    }
}

extension AppModel {
    /// True when `blockId` is an open todo in today's bucket of the current week, so toggling it
    /// could be the move that clears today.
    func isOpenTodayTodo(blockId: String) -> Bool {
        guard let bucket = currentTodayBucket() else { return false }
        return bucket.blocks.contains { $0.id == blockId && $0.kind == .todo && !$0.done }
    }

    /// Clears the per-day celebration latch once Today has open work again or rotates to a new day.
    func reconcileTodayCelebration(in snapshot: WeekView?) {
        let currentStart = currentWeekStartIso
        guard let snapshot, snapshot.startDate == currentStart else {
            if celebratedTodayDoneIso != todayIso {
                celebratedTodayDoneIso = nil
            }
            return
        }
        if Self.openTodoCount(snapshot.bucket(for: todayDayKey)) > 0 {
            celebratedTodayDoneIso = nil
        }
    }

    /// Celebrates only when transitioning into a cleared Today with no open todos left.
    /// A stale, missing, or already-celebrated snapshot never fires twice.
    func celebrateIfTodayCleared(blockId: String) {
        guard celebratedTodayDoneIso != todayIso,
              let bucket = currentTodayBucket(),
              bucket.blocks.contains(where: { $0.id == blockId && $0.kind == .todo && $0.done }),
              Self.openTodoCount(bucket) == 0 else { return }
        celebratedTodayDoneIso = todayIso
        triggerCelebration(.todayComplete)
    }

    static func openTodoCount(_ bucket: DayBucket) -> Int {
        bucket.blocks.filter { $0.kind == .todo && !$0.done }.count
    }

    private func currentTodayBucket() -> DayBucket? {
        guard let snapshot = todaySnapshot, snapshot.startDate == currentWeekStartIso else { return nil }
        return snapshot.bucket(for: todayDayKey)
    }
}
