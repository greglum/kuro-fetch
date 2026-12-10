import Foundation

public extension AppModel {
    static let snoozedRolloverDefaultsKey = "kuroFetch.snoozedRolloverKey"

    var currentRolloverBannerKey: String {
        "\(weekStart):\(todayIso)"
    }

    var isRolloverSnoozedToday: Bool {
        guard !launchConfig.harnessMode else { return false }
        return snoozedRolloverKey == currentRolloverBannerKey
    }

    func snoozeRolloverToday() {
        let key = currentRolloverBannerKey
        snoozedRolloverKey = key
        if !launchConfig.harnessMode {
            UserDefaults.standard.set(key, forKey: Self.snoozedRolloverDefaultsKey)
        }
    }

    func triggerRolloverAndReview() async {
        guard let week else { return }
        let ok = await runMutation {
            let res = try await store.triggerRollover(targetWeekStart: week.startDate)
            let msg = res.carriedCount > 0
                ? "Carried \(KuroFormatters.countLabel(res.carriedCount, "unfinished item")) into Notes"
                : "No unfinished items from last week needed carryover"
            showNotice(msg)
        }
        if ok {
            activeView = .review
        }
    }

    func startNextWeek() async {
        let cur = week?.startDate ?? weekStart
        guard !cur.isEmpty else { return }
        do {
            let summary = try await store.startNextWeek(currentWeekStart: cur)
            let nextWeek = try store.shiftWeekStartDate(cur, deltaWeeks: 1)
            weekStart = nextWeek
            try await refresh(targetStart: nextWeek)
            await syncCalendarForegroundIfEnabled()
            let msg = summary.carriedCount > 0
                ? "Started next week and carried \(KuroFormatters.countLabel(summary.carriedCount, "unfinished item"))"
                : "Opened next week (\(WeekDateHelpers.formatShortDate(nextWeek)))"
            showNotice(msg)
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func setWeekReviewed(_ reviewed: Bool) async {
        guard let week else { return }
        let wasReviewed = week.reviewed
        let ok = await runMutation({
            _ = try await store.markWeekReviewed(weekStart: week.startDate, reviewed: reviewed)
        }, toast: reviewed ? "Week marked as reviewed" : "Week marked as not reviewed")
        guard ok else { return }
        if !reviewed {
            if celebratedReviewedWeekStart == week.startDate {
                celebratedReviewedWeekStart = nil
            }
        } else if !wasReviewed, celebratedReviewedWeekStart != week.startDate {
            celebratedReviewedWeekStart = week.startDate
            triggerCelebration(.weekReviewed)
        }
    }

    @discardableResult
    func setWeekReflection(_ reflectionMd: String) async -> Bool {
        let target = week?.startDate ?? weekStart
        guard !target.isEmpty else { return false }
        return await runMutation {
            _ = try await store.setWeekReflection(weekStart: target, reflectionMd: reflectionMd)
        }
    }

    /// Registers the hotkey with the host first and persists only after the host accepts it.
    /// With no `onRegisterHotkey`, falls back to save-then-`onCaptureShortcutChanged`.
    @discardableResult
    func updateCaptureShortcut(_ shortcut: String) async -> Result<String, Error> {
        let previous = week?.settings.captureShortcut
        var hostStatus: String?
        if let register = onRegisterHotkey {
            switch await register(shortcut) {
            case .failure(let error):
                showNotice(error.localizedDescription)
                return .failure(error)
            case .success(let status):
                hostStatus = status
            }
        }
        let saved: KuroSettings
        do {
            saved = try await store.updateSettings(UpdateSettingsPatch(captureShortcut: shortcut))
        } catch {
            if let register = onRegisterHotkey, let previous, previous != shortcut {
                if case .success(let status) = await register(previous) { shortcutStatus = status }
            }
            showNotice(error.localizedDescription)
            return .failure(error)
        }
        if let hostStatus {
            shortcutStatus = hostStatus
        } else if let legacy = onCaptureShortcutChanged {
            shortcutStatus = await legacy(saved.captureShortcut)
        }
        if !weekStart.isEmpty {
            do { try await refresh(targetStart: weekStart) } catch { showNotice(error.localizedDescription) }
        }
        return .success(saved.captureShortcut)
    }

    func listAllGoals() async -> [KuroGoal] {
        do {
            return try await store.listAllGoals()
        } catch {
            showNotice(error.localizedDescription)
            return week?.goals ?? []
        }
    }

    @discardableResult
    func updateGoal(goalId: String, name: String? = nil, hue: Int64? = nil, archived: Bool? = nil) async -> Bool {
        await runMutation {
            _ = try await store.updateGoal(goalId: goalId, name: name, hue: hue, archived: archived)
        }
    }

    @discardableResult
    func updateRoutine(_ input: UpdateRoutineInput) async -> Bool {
        await runMutation({
            _ = try await store.updateRoutine(input)
        }, toast: "Updated routine")
    }

    func listBackups() async -> [BackupEntry] {
        do {
            return try await store.listBackups()
        } catch {
            showNotice(error.localizedDescription)
            return []
        }
    }

    func pickRestoreFile() async -> String? {
        guard let picker = onPickRestoreFile else {
            showNotice("Backup restore picker runs inside the Kuro Fetch desktop app")
            return nil
        }
        return await picker()
    }

    @discardableResult
    func restoreFromFile(path: String) async -> Bool {
        do {
            if path.lowercased().hasSuffix(".json") {
                _ = try await store.restoreJsonSnapshotFrom(sourcePath: path)
            } else {
                _ = try await store.restoreSqliteBackup(sourcePath: path)
            }
            let target = weekStart.isEmpty ? currentWeekStartIso : weekStart
            try await refresh(targetStart: target)
            workback.dirty = false
            await loadWorkbackPlans()
            showNotice("Restored backup and saved a pre-restore safety copy")
            return true
        } catch {
            showNotice(error.localizedDescription)
            return false
        }
    }
}
