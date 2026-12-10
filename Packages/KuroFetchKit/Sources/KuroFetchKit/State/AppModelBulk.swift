import Foundation

public extension AppModel {
    func toggleSelectionMode() {
        if selectionMode {
            clearSelection()
        } else {
            selectionMode = true
        }
    }

    func toggleBlockSelection(_ blockId: String) {
        if selectedBlockIds.contains(blockId) {
            selectedBlockIds.remove(blockId)
        } else {
            selectedBlockIds.insert(blockId)
            selectionMode = true
        }
    }

    func selectBlocks(_ ids: [String]) {
        guard !ids.isEmpty else { return }
        selectedBlockIds.formUnion(ids)
        selectionMode = true
    }

    func clearSelection() {
        selectedBlockIds.removeAll()
        selectionMode = false
    }

    func applyBulkAction(_ action: BulkBlockAction) async {
        let ids = Array(selectedBlockIds)
        guard !ids.isEmpty else { return }
        let ok = await runMutationWithToast {
            let res = try await store.bulkUpdateBlocks(blockIds: ids, action: action)
            return "\(res.undoLabel): \(KuroFormatters.countLabel(res.updatedCount, "item"))"
        }
        if ok {
            clearSelection()
        }
    }

    func scheduleSelectedToCurrentWeek(day: DayKey) async {
        let ids = Array(selectedBlockIds)
        let targetWeek = weekStart.isEmpty ? currentWeekStartIso : weekStart
        guard !ids.isEmpty else { return }
        let ok = await runMutationWithToast {
            for id in ids {
                _ = try await store.moveBlockToWeek(blockId: id, targetWeekStart: targetWeek, targetDay: day)
            }
            return "Scheduled \(KuroFormatters.countLabel(ids.count, "item")) to \(day.label)"
        }
        if ok {
            clearSelection()
        }
    }
}
