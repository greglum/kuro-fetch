import Foundation
import SwiftUI
import Shelfwake

public struct WorkbackEditorState: Sendable {
    public static let defaultSteps: [WorkbackTaskInput] = [
        WorkbackTaskInput(id: "spec", name: "Spec & scope", estimateHours: 4, dependsOn: []),
        WorkbackTaskInput(id: "core", name: "Core engine", estimateHours: 8, dependsOn: ["spec"]),
        WorkbackTaskInput(id: "ui", name: "UI & verification", estimateHours: 6, dependsOn: ["core"]),
    ]

    public var plans: [SavedWorkbackPlan] = []
    public var activeId: String?
    public var planName: String = "New Release Plan"
    public var mode: String = "workback"
    public var anchorDate: String = ""
    public var holidaysRaw: String = ""
    public var tasks: [WorkbackTaskInput] = WorkbackEditorState.defaultSteps
    public var computed: WorkbackPlan?
    public var newName: String = ""
    public var newHours: String = "4"
    public var newDep: String = ""
    public var busy: Bool = false
    public var dirty: Bool = false
    public var loadedUpdatedAt: String?

    public init() {}

    public var holidayDates: [String] {
        holidaysRaw
            .split(separator: ",")
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { s in
                let parts = s.split(separator: "-")
                return parts.count == 3 && parts[0].count == 4 && parts[1].count == 2 && parts[2].count == 2
            }
    }

    public var activeSaved: SavedWorkbackPlan? {
        guard let activeId else { return nil }
        return plans.first { $0.id == activeId }
    }

    public var stepByKey: [String: SavedWorkbackStep] {
        Dictionary(uniqueKeysWithValues: (activeSaved?.steps ?? []).map { ($0.stepKey, $0) })
    }

    public var timelineBounds: (minIso: String, spanDays: Int)? {
        guard let computed, let first = computed.tasks.first else { return nil }
        var minIso = first.startDate
        var maxIso = first.endDate
        for task in computed.tasks {
            if task.startDate < minIso { minIso = task.startDate }
            if task.endDate > maxIso { maxIso = task.endDate }
        }
        return (minIso, max(1, WeekDateHelpers.diffDays(minIso, maxIso) + 1))
    }
}

public struct FocusTimerState: Sendable {
    public var blockId: String?
    public var blockTitle: String = ""
    public var plannedMinutes: Int = 25
    public var remainingSeconds: Int = 25 * 60
    public var running: Bool = false
    public var completedAt: Date?

    public init() {}
}

@MainActor
@Observable
public final class AppModel {
    public let store: any KuroStoreClient
    public let launchConfig: KuroLaunchConfig
    public let pupCoordinator = PupVisibilityCoordinator()

    public var activeView: KuroAppView
    public var activeModal: KuroModalKind?
    public var notice: String?
    public var shortcutStatus: String = "Active"

    public var weekStart: String = ""
    public var captureWeekStart: String = ""
    public var todayIso: String
    public var week: WeekView?
    public var loadError: String?
    public var undoStatus = UndoStatus(canUndo: false, canRedo: false, lastLabel: nil)
    public var routinesCount: Int64 = 0
    public var iceboxCount: Int64 = 0
    public var uiRevision: Int64 = 0
    public var unseenAiActivityCount: Int = 0
    public var isBooted: Bool = false
    public var calendarSyncInFlight: Bool = false
    public var calendarLastSyncedAt: Date?
    public var calendarLastError: String?

    public var workback = WorkbackEditorState()
    public var focus = FocusTimerState()

    public var surfaceOverride: ShelfwakeSurface?
    public var themeOverride: String?
    public var densityOverride: String?
    public var highContrastOverride: Bool

    public var onCaptureShortcutChanged: ((String) async -> String)?
    public var onSyncMacosCalendar: ((String) async throws -> CalendarImportSummary)?
    public var onSyncMacosCalendarIfAuthorized: ((String) async throws -> CalendarImportSummary?)?
    public var onPickIcsFile: (() async -> String?)?
    public var onPickSaveMarkdownPath: ((String, String?) async -> String?)?
    public var onPickSaveJsonPath: ((String) async -> String?)?
    public var onOpenExternalURL: ((URL) -> Void)?
    public var onFirstDataPaint: (() -> Void)?

    internal var storedDataVersion: Int64 = 0
    internal var refreshSeq: Int = 0
    internal var lastSeenAiSeq: Int64?
    internal var versionPollInFlight = false
    internal var didReportFirstPaint = false
    internal var workbackEditSeq: Int = 0
    internal var workbackTaskSeq: Int = 0
    internal var lastSyncedWorkbackRevision: Int64 = -1

    private var pollTask: Task<Void, Never>?
    private var noticeTask: Task<Void, Never>?
    private var focusTask: Task<Void, Never>?

    public init(store: any KuroStoreClient, launchConfig: KuroLaunchConfig = KuroLaunchConfig()) {
        self.store = store
        self.launchConfig = launchConfig
        self.activeView = launchConfig.initialView
        self.activeModal = launchConfig.initialModal
        self.surfaceOverride = launchConfig.surfaceOverride
        self.themeOverride = launchConfig.themeOverride
        self.densityOverride = launchConfig.densityOverride
        self.highContrastOverride = launchConfig.highContrastOverride
        self.todayIso = WeekDateHelpers.todayIso(fixedIso: launchConfig.fixedDateIso)
    }

    public var effectiveSurface: ShelfwakeSurface {
        if let surfaceOverride { return surfaceOverride }
        if let raw = week?.settings.surface, let s = ShelfwakeSurface(rawValue: raw) { return s }
        return .slate
    }

    public var effectiveThemeSetting: String {
        themeOverride ?? week?.settings.theme ?? "system"
    }

    public var effectiveDensity: String {
        densityOverride ?? week?.settings.density ?? "comfortable"
    }

    public var preferredColorScheme: ColorScheme? {
        switch effectiveThemeSetting {
        case "light": return .light
        case "dark": return .dark
        default: return nil
        }
    }

    public func resolvedTheme(colorScheme: ColorScheme, contrast: ColorSchemeContrast) -> KuroTheme {
        let effectiveScheme = preferredColorScheme ?? colorScheme
        let effectiveContrast: ColorSchemeContrast = highContrastOverride ? .increased : contrast
        return KuroTheme(
            surface: effectiveSurface,
            colorScheme: effectiveScheme,
            contrast: effectiveContrast,
            density: effectiveDensity
        )
    }

    public var currentWeekStartIso: String {
        if let fixed = launchConfig.fixedDateIso, !fixed.isEmpty {
            return WeekDateHelpers.mondayOf(iso: fixed)
        }
        return store.currentWeekStartDate()
    }

    public var todayDayKey: DayKey {
        WeekDateHelpers.todayDayKey(fixedIso: launchConfig.fixedDateIso)
    }

    public var isViewingCurrentWeek: Bool {
        !weekStart.isEmpty && weekStart == captureWeekStart
    }

    public func showNotice(_ message: String) {
        notice = message
        noticeTask?.cancel()
        noticeTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .seconds(4.2))
            guard let self, !Task.isCancelled else { return }
            self.notice = nil
        }
    }

    public func boot() async {
        loadError = nil
        do {
            let start = currentWeekStartIso
            weekStart = start
            captureWeekStart = start
            todayIso = WeekDateHelpers.todayIso(fixedIso: launchConfig.fixedDateIso)
            try await refresh(targetStart: start)
            do {
                let recentMcp = try await store.listActivityFiltered(limit: 1, actorFilter: "mcp", sinceSeq: nil)
                lastSeenAiSeq = recentMcp.first?.seq ?? 0
            } catch {
                lastSeenAiSeq = 0
            }
            isBooted = true
            startPolling()
        } catch {
            let msg = error.localizedDescription
            loadError = msg
            showNotice(msg)
        }
    }

    public func refresh(targetStart: String) async throws {
        refreshSeq += 1
        let seq = refreshSeq
        weekStart = targetStart
        async let wReq = store.getWeek(targetStart)
        async let uReq = store.getUndoStatus()
        async let rReq = store.listRoutines()
        async let iReq = store.listIcebox()
        let (data, uStatus, routines, icebox) = try await (wReq, uReq, rReq, iReq)
        guard seq == refreshSeq, weekStart == data.startDate else { return }
        storedDataVersion = data.dataVersion
        loadError = nil
        week = data
        uiRevision += 1
        undoStatus = uStatus
        routinesCount = Int64(routines.count)
        iceboxCount = Int64(icebox.count)
    }

    public func reportPaintIfNeeded() {
        guard !didReportFirstPaint, week != nil else { return }
        didReportFirstPaint = true
        onFirstDataPaint?()
    }

    public func checkDataVersion() async {
        guard !weekStart.isEmpty, let seenBaseline = lastSeenAiSeq, !versionPollInFlight else { return }
        versionPollInFlight = true
        defer { versionPollInFlight = false }
        do {
            let next = try await store.dataVersion()
            if next != storedDataVersion {
                try await refresh(targetStart: weekStart)
                if let mcpNew = try? await store.listActivityFiltered(limit: 20, actorFilter: "mcp", sinceSeq: seenBaseline),
                   let newestAi = mcpNew.first {
                    let activeNew = mcpNew.filter { !$0.undone }
                    lastSeenAiSeq = max(seenBaseline, newestAi.seq)
                    if !activeNew.isEmpty {
                        if activeModal != .activity {
                            unseenAiActivityCount += activeNew.count
                        }
                        showNotice("Recorded \(KuroFormatters.formatActorLabel(activeNew[0].actor)) activity (⇧⌘H to review)")
                    }
                }
            }
        } catch {
            // Retry on next interval.
        }
    }

    public func checkTodayRollover() async {
        todayIso = WeekDateHelpers.todayIso(fixedIso: launchConfig.fixedDateIso)
        let cur = currentWeekStartIso
        captureWeekStart = cur
        if activeView == .today && cur != weekStart {
            weekStart = cur
            try? await refresh(targetStart: cur)
        }
    }

    @discardableResult
    public func runMutation(_ work: () async throws -> Void, toast: String? = nil) async -> Bool {
        do {
            try await work()
            if !weekStart.isEmpty {
                try await refresh(targetStart: weekStart)
            }
            if let toast {
                showNotice(toast)
            }
            return true
        } catch {
            showNotice(error.localizedDescription)
            return false
        }
    }

    public func shutdown() {
        pollTask?.cancel()
        pollTask = nil
        noticeTask?.cancel()
        noticeTask = nil
        focusTask?.cancel()
        focusTask = nil
        store.shutdownAi()
    }

    internal func startFocusTimerLoop() {
        focusTask?.cancel()
        focusTask = Task { @MainActor [weak self] in
            while let self, !Task.isCancelled, self.focus.running {
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled, self.focus.running else { break }
                if self.focus.remainingSeconds > 0 {
                    self.focus.remainingSeconds -= 1
                }
                if self.focus.remainingSeconds == 0 {
                    self.focus.running = false
                    self.focus.completedAt = Date()
                    self.showNotice("Focus session finished: \(self.focus.blockTitle)")
                    break
                }
            }
        }
    }

    internal func stopFocusTimerLoop() {
        focusTask?.cancel()
        focusTask = nil
    }

    private func startPolling() {
        pollTask?.cancel()
        guard !launchConfig.harnessMode else { return }
        pollTask = Task { @MainActor [weak self] in
            var tickCount = 0
            while let self, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1.5))
                guard !Task.isCancelled else { break }
                await self.checkDataVersion()
                tickCount += 1
                if tickCount % 40 == 0 {
                    await self.checkTodayRollover()
                }
            }
        }
    }
}
