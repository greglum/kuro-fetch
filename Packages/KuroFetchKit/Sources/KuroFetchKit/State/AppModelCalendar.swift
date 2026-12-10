import Foundation

public struct MacCalendarChoice: Identifiable, Equatable, Sendable {
    public let id: String
    public let name: String
    public let account: String

    public init(id: String, name: String, account: String) {
        self.id = id
        self.name = name
        self.account = account
    }
}

public enum MacCalendarAccess: Equatable, Sendable {
    case unavailable
    case notAsked
    case denied
    case granted([MacCalendarChoice])
}

public extension AppModel {
    func refreshMacCalendarAccess() async {
        guard let onReadMacCalendarAccess else { return }
        let next = await onReadMacCalendarAccess()
        if case .granted = next, calendarAccess == .denied {
            calendarLastError = nil
        }
        calendarAccess = next
    }

    func requestMacCalendarAccess() async {
        guard !calendarSetupInFlight, !calendarSyncInFlight, let onRequestMacCalendarAccess else { return }
        calendarSetupInFlight = true
        defer { calendarSetupInFlight = false }
        _ = await askForMacCalendarAccess(onRequestMacCalendarAccess)
    }

    func setMacCalendarAutoSync(_ enabled: Bool) async {
        guard !calendarSetupInFlight, !calendarSyncInFlight, let onRequestMacCalendarAccess else { return }
        calendarSetupInFlight = true
        let canEnable = enabled ? await askForMacCalendarAccess(onRequestMacCalendarAccess) : false
        if !enabled || canEnable {
            await updateSettings(UpdateSettingsPatch(calendarAutoSync: enabled))
        }
        calendarSetupInFlight = false
        if canEnable { await syncCalendarForegroundIfEnabled() }
    }

    func setMacCalendar(_ id: String, selected: Bool) async {
        guard !calendarSyncInFlight, !calendarSetupInFlight,
              case let .granted(calendars) = calendarAccess,
              let onSaveMacCalendarSelection else { return }
        var ids = selectedMacCalendarIDs ?? Set(calendars.map(\.id))
        if selected {
            ids.insert(id)
        } else {
            ids.remove(id)
        }
        onSaveMacCalendarSelection(ids)
        selectedMacCalendarIDs = ids
        await syncCalendarForegroundIfEnabled()
    }

    private func askForMacCalendarAccess(_ request: () async throws -> Void) async -> Bool {
        do {
            try await request()
            await refreshMacCalendarAccess()
            calendarLastError = nil
            return true
        } catch {
            await refreshMacCalendarAccess()
            calendarLastError = error.localizedDescription
            return false
        }
    }

    func syncCalendar() async {
        guard !weekStart.isEmpty, !calendarSyncInFlight, !calendarSetupInFlight else { return }
        guard let onSyncMacosCalendar else {
            showNotice("Mac Calendar is unavailable in this session.")
            return
        }
        calendarSyncInFlight = true
        defer { calendarSyncInFlight = false }
        let targetWeek = weekStart
        do {
            let res = try await onSyncMacosCalendar(targetWeek)
            calendarLastSyncedAt = Date()
            calendarLastError = nil
            if weekStart == targetWeek { try await refresh(targetStart: targetWeek) }
            showNotice("Calendar synced. \(res.added) added, \(res.updated) updated, \(res.restored) restored, \(res.removedStale) removed.")
        } catch {
            calendarLastError = error.localizedDescription
            showNotice(error.localizedDescription)
        }
        await refreshMacCalendarAccess()
    }

    func syncCalendarForegroundIfEnabled() async {
        if activeModal == .settings { await refreshMacCalendarAccess() }
        guard isBooted,
              !launchConfig.harnessMode,
              week?.settings.calendarAutoSync == true,
              !weekStart.isEmpty,
              !calendarSyncInFlight,
              !calendarSetupInFlight,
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
}
