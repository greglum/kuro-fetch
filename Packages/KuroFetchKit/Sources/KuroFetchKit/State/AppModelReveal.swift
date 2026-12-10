import Foundation

public extension AppModel {
    static let revealHighlightDuration: Duration = .milliseconds(2400)
    static let revealMissingNotice = "Item moved or is no longer in that view"

    static func isIceboxWeekStart(_ raw: String) -> Bool {
        let key = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return key == "icebox" || key == "wm-icebox" || key == "backlog" || key == "1970-01-05"
    }

    /// Opens the view that holds a search hit and briefly highlights it. A newer call supersedes
    /// an older one. If the block is gone from that view, says so instead of highlighting.
    func revealBlock(weekStart target: String, dayKey: DayKey, blockId: String) async {
        highlightGeneration += 1
        let generation = highlightGeneration
        revealTask?.cancel()
        revealTask = nil
        highlightedBlockId = nil

        let found: Bool
        if Self.isIceboxWeekStart(target) {
            await selectView(.backlog)
            guard generation == highlightGeneration else { return }
            do {
                let icebox = try await store.listIcebox()
                guard generation == highlightGeneration else { return }
                iceboxItems = icebox
                iceboxCount = Int64(icebox.count)
                found = icebox.contains { $0.id == blockId }
            } catch {
                guard generation == highlightGeneration else { return }
                showNotice(error.localizedDescription)
                return
            }
        } else {
            await openWeek(target)
            guard generation == highlightGeneration else { return }
            let monday = WeekDateHelpers.mondayOf(iso: target)
            found = week.map { loaded in
                loaded.startDate == monday && loaded.days.contains { $0.blocks.contains { $0.id == blockId } }
            } ?? false
        }

        guard found else {
            highlightedBlockId = nil
            showNotice(Self.revealMissingNotice)
            return
        }
        highlightedBlockId = blockId
        // Harness runs keep the highlight so snapshots are deterministic.
        guard !launchConfig.harnessMode else { return }
        revealTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: AppModel.revealHighlightDuration)
            guard let self, !Task.isCancelled, self.highlightGeneration == generation else { return }
            self.highlightedBlockId = nil
        }
    }
}
