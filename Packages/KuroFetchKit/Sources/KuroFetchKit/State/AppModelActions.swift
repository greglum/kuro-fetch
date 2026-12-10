import Foundation
import SwiftUI

public extension AppModel {
    func selectView(_ view: KuroAppView) async {
        clearSelection()
        activeView = view
        if view == .today {
            await checkTodayRollover()
        }
    }

    func openModal(_ modal: KuroModalKind) {
        if modal == .capture {
            captureWeekStart = currentWeekStartIso
        }
        if modal == .activity {
            unseenAiActivityCount = 0
        }
        activeModal = modal
    }

    func closeModal(_ modal: KuroModalKind? = nil) {
        if let modal {
            if activeModal == modal { activeModal = nil }
        } else {
            activeModal = nil
        }
    }

    func toggleSearch() {
        activeModal = activeModal == .search ? nil : .search
    }

    func shiftWeek(_ deltaWeeks: Int64) async {
        guard !weekStart.isEmpty else { return }
        clearSelection()
        do {
            let next = try store.shiftWeekStartDate(weekStart, deltaWeeks: deltaWeeks)
            weekStart = next
            try await refresh(targetStart: next)
            await syncCalendarForegroundIfEnabled()
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func openWeek(_ targetStart: String) async {
        clearSelection()
        weekStart = targetStart
        activeView = .week
        do {
            try await refresh(targetStart: targetStart)
            await syncCalendarForegroundIfEnabled()
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func jumpToday() async {
        let start = currentWeekStartIso
        captureWeekStart = start
        await openWeek(start)
    }

    func toggleTheme(systemColorScheme: ColorScheme) async {
        let cur = effectiveThemeSetting
        let next = (cur == "dark" || (cur == "system" && systemColorScheme == .dark)) ? "light" : "dark"
        await updateSettings(UpdateSettingsPatch(theme: next))
    }

    func updateSettings(_ patch: UpdateSettingsPatch) async {
        await runMutation {
            let updated = try await store.updateSettings(patch)
            if patch.captureShortcut != nil, let handler = onCaptureShortcutChanged {
                shortcutStatus = await handler(updated.captureShortcut)
            }
        }
    }

    func saveIntention(_ text: String) async {
        guard let week else { return }
        await runMutation {
            _ = try await store.setIntention(weekStart: week.startDate, intention: text)
        }
    }

    func triggerRollover() async {
        guard let week else { return }
        await runMutation {
            let res = try await store.triggerRollover(targetWeekStart: week.startDate)
            let msg = res.carriedCount > 0
                ? "Carried \(KuroFormatters.countLabel(res.carriedCount, "unfinished item")) into Notes"
                : "No new unfinished weekday items to carry over"
            showNotice(msg)
        }
    }

    @discardableResult
    func addBlock(
        dayKey: DayKey,
        kind: BlockKind,
        textMd: String,
        minutes: Int64? = nil,
        goalId: String? = nil
    ) async -> Bool {
        guard let week else { return false }
        return await runMutation {
            _ = try await store.addBlock(
                AddBlockInput(
                    weekStart: week.startDate,
                    dayKey: dayKey,
                    kind: kind,
                    textMd: textMd,
                    minutes: minutes,
                    goalId: goalId
                )
            )
        }
    }

    func updateBlockText(blockId: String, textMd: String) async {
        await runMutation {
            _ = try await store.updateBlockText(blockId: blockId, textMd: textMd)
        }
    }

    func toggleTodo(blockId: String) async {
        let closesTodayTodo = isOpenTodayTodo(blockId: blockId)
        let ok = await runMutation {
            _ = try await store.toggleTodo(blockId: blockId)
        }
        if ok, closesTodayTodo { celebrateIfTodayCleared(blockId: blockId) }
    }

    @discardableResult
    func moveBlock(blockId: String, targetDay: DayKey, beforeBlockId: String? = nil) async -> Bool {
        await moveBlock(blockId: blockId, targetDay: targetDay, beforeBlockId: beforeBlockId, toast: nil)
    }

    @discardableResult
    internal func moveBlock(
        blockId: String,
        targetDay: DayKey,
        beforeBlockId: String? = nil,
        toast: String?
    ) async -> Bool {
        await runMutation({
            _ = try await store.moveBlock(blockId: blockId, targetDay: targetDay, beforeBlockId: beforeBlockId)
        }, toast: toast)
    }

    @discardableResult
    internal func submitQuickCapture(raw: String, referenceWeekStart: String, defaultDay: DayKey) async -> Bool {
        let clean = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !referenceWeekStart.isEmpty else { return false }
        let committed = await runMutationWithToast {
            let created = try await store.quickCapture(
                raw: clean,
                referenceWeekStart: referenceWeekStart,
                defaultDay: defaultDay
            )
            return "Captured to \(created.dayKey.label)"
        }
        if committed {
            closeModal(.capture)
        }
        return committed
    }

    func setBlockGoal(blockId: String, goalId: String?) async {
        await runMutation {
            _ = try await store.setBlockGoal(blockId: blockId, goalId: goalId)
        }
    }

    func setBlockMinutes(blockId: String, minutes: Int64?) async {
        await runMutation {
            _ = try await store.setBlockMinutes(blockId: blockId, minutes: minutes)
        }
    }

    func deleteBlock(blockId: String) async {
        await runMutation {
            _ = try await store.deleteBlock(blockId: blockId)
        }
    }

    func sendToBacklog(blockId: String) async {
        await runMutation({
            _ = try await store.moveBlockToWeek(blockId: blockId, targetWeekStart: "backlog", targetDay: .notes)
        }, toast: "Moved to Backlog")
    }

    func moveToToday(blockId: String) async {
        await runMutation({
            let cur = currentWeekStartIso
            _ = try await store.moveBlockToWeek(blockId: blockId, targetWeekStart: cur, targetDay: todayDayKey)
        }, toast: "Scheduled to Today")
    }

    func moveBlockToNextWeek(blockId: String) async {
        guard !weekStart.isEmpty else { return }
        do {
            let nextWeek = try store.shiftWeekStartDate(weekStart, deltaWeeks: 1)
            await runMutation({
                _ = try await store.moveBlockToWeek(blockId: blockId, targetWeekStart: nextWeek, targetDay: .mon)
            }, toast: "Moved to Next Week (\(WeekDateHelpers.formatShortDate(nextWeek)))")
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func undo() async {
        await runMutation {
            if let label = try await store.undoLast() {
                showNotice("Undid: \(label)")
            }
        }
    }

    func redo() async {
        await runMutation {
            if let label = try await store.redoLast() {
                showNotice("Redid: \(label)")
            }
        }
    }

    func syncCalendar() async {
        guard !weekStart.isEmpty, !calendarSyncInFlight else { return }
        guard let onSyncMacosCalendar else {
            showNotice("Mac Calendar sync runs inside the Kuro Fetch desktop app")
            return
        }
        calendarSyncInFlight = true
        defer { calendarSyncInFlight = false }
        do {
            let res = try await onSyncMacosCalendar(weekStart)
            calendarLastSyncedAt = Date()
            calendarLastError = nil
            try await refresh(targetStart: weekStart)
            showNotice("Calendar synced: +\(res.added) added, \(res.updated) updated, \(res.restored) restored, \(res.removedStale) removed")
        } catch {
            calendarLastError = error.localizedDescription
            showNotice(error.localizedDescription)
        }
    }

    func syncCalendarForegroundIfEnabled() async {
        guard isBooted,
              !launchConfig.harnessMode,
              week?.settings.calendarAutoSync == true,
              !weekStart.isEmpty,
              !calendarSyncInFlight,
              let handler = onSyncMacosCalendarIfAuthorized else { return }
        calendarSyncInFlight = true
        defer { calendarSyncInFlight = false }
        let targetWeek = weekStart
        do {
            guard let res = try await handler(targetWeek) else { return }
            calendarLastSyncedAt = Date()
            calendarLastError = nil
            if (res.added + res.updated + res.restored + res.removedStale) > 0, weekStart == targetWeek {
                try await refresh(targetStart: targetWeek)
            }
        } catch {
            calendarLastError = error.localizedDescription
        }
    }

    func importIcs() async {
        guard !weekStart.isEmpty, let onPickIcsFile else { return }
        guard let path = await onPickIcsFile() else { return }
        do {
            let res = try await store.importIcsFile(weekStart: weekStart, filePath: path)
            try await refresh(targetStart: weekStart)
            showNotice("Imported .ics: +\(res.added) added, \(res.updated) updated, \(res.skipped) skipped")
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func chooseObsidianVault() async {
        guard let onPickObsidianVault else {
            showNotice("Vault folder picker runs inside the Kuro Fetch desktop app.")
            return
        }
        guard let picked = await onPickObsidianVault(week?.settings.obsidianDir) else { return }
        let clean = picked.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return }
        await updateSettings(UpdateSettingsPatch(obsidianDir: clean))
    }

    func exportReview() async {
        guard !weekStart.isEmpty else { return }
        let configuredVault = (week?.settings.obsidianDir ?? "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if !configuredVault.isEmpty {
            do {
                let res = try await store.exportWeekToObsidian(weekStart: weekStart)
                let expanded = (configuredVault as NSString).expandingTildeInPath
                let vaultName = URL(fileURLWithPath: expanded).lastPathComponent
                let subdir = week?.settings.obsidianExportSubdir ?? "Kuro Fetch"
                let location = vaultName.isEmpty ? subdir : "\(vaultName)/\(subdir)"
                let noteSuffix = res.preservedNotes ? " (preserved notes below summary)" : ""
                showNotice("Saved weekly review to \(location)\(noteSuffix)")
            } catch {
                showNotice(error.localizedDescription)
            }
            return
        }
        if let onPickSaveMarkdownPath {
            let defaultName = "\(weekStart) Week Review.md"
            guard let path = await onPickSaveMarkdownPath(defaultName, nil) else { return }
            do {
                let res = try await store.exportWeekMarkdown(weekStart: weekStart, targetPath: path)
                let noteSuffix = res.preservedNotes ? " (preserved notes below summary)" : ""
                showNotice("Exported review to \(URL(fileURLWithPath: res.path).lastPathComponent)\(noteSuffix)")
            } catch {
                showNotice(error.localizedDescription)
            }
        } else {
            do {
                let digest = try await store.mineWeekDigest(weekStart: weekStart)
                showNotice("Preview digest ready (\(digest.count) chars)")
            } catch {
                showNotice(error.localizedDescription)
            }
        }
    }

    func createBackup() async {
        do {
            let info = try await store.createBackup()
            let kb = max(1, Int((Double(info.bytes) / 1024.0).rounded()))
            showNotice("Backup saved (\(kb) KB)")
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func exportJson() async {
        do {
            if let onPickSaveJsonPath {
                let name = "kuro-fetch-snapshot-\(weekStart.isEmpty ? "export" : weekStart).json"
                guard let path = await onPickSaveJsonPath(name) else { return }
                let res = try await store.exportJsonSnapshotTo(targetPath: path)
                showNotice("Exported JSON snapshot to \(res.path) (\(res.bytes) bytes)")
            } else {
                let json = try await store.exportJsonSnapshot()
                showNotice("Snapshot ready (\(json.utf8.count) bytes)")
            }
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func openSafeURL(_ url: URL) {
        do {
            let valid = try store.validateExternalUrlString(url.absoluteString)
            guard let parsed = URL(string: valid) else { return }
            onOpenExternalURL?(parsed)
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func startFocus(block: KuroBlock, defaultMinutes: Int = 25) {
        let mins = KuroFormatters.clampedFocusMinutes(block.minutes ?? Int64(defaultMinutes))
        let totalSeconds = mins * 60
        focus.blockId = block.id
        focus.blockTitle = KuroMarkdownParser.plainText(from: block.textMd)
        focus.plannedMinutes = mins
        focus.remainingSeconds = totalSeconds
        focus.running = true
        focus.completedAt = nil
        focusRunStartInstant = focusNow()
        focusRunStartRemainingSeconds = totalSeconds
        startFocusTimerLoop()
    }

    func pauseFocus() {
        reconcileFocusTimer()
        focus.running = false
        focusRunStartInstant = nil
        focusRunStartRemainingSeconds = focus.remainingSeconds
        stopFocusTimerLoop()
    }

    func resumeFocus() {
        guard focus.blockId != nil, focus.remainingSeconds > 0 else { return }
        if focus.running {
            reconcileFocusTimer()
            return
        }
        focus.running = true
        focus.completedAt = nil
        focusRunStartInstant = focusNow()
        focusRunStartRemainingSeconds = focus.remainingSeconds
        startFocusTimerLoop()
    }

    func stopFocus() {
        focus = FocusTimerState()
        focusRunStartInstant = nil
        focusRunStartRemainingSeconds = 0
        stopFocusTimerLoop()
    }

    func resetFocus(minutes: Int) {
        let safe = KuroFormatters.clampedFocusMinutes(minutes)
        let totalSeconds = safe * 60
        focus.plannedMinutes = safe
        focus.remainingSeconds = totalSeconds
        focus.completedAt = nil
        focusRunStartRemainingSeconds = totalSeconds
        if focus.running {
            focusRunStartInstant = focusNow()
            startFocusTimerLoop()
        } else {
            focusRunStartInstant = nil
        }
    }
}
