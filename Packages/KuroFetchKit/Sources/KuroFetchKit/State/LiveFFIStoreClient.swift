#if os(macOS) && canImport(KuroFetchFFI)
import Foundation
import KuroFetchFFI

/// Runs synchronous UniFFI store operations on a dedicated serial queue and long-running AI calls
/// on a separate concurrent queue so AI execution never stalls edits, polling, or cancellation.
public final class LiveFFIStoreClient: KuroStoreClient, @unchecked Sendable {
    public let engine: KuroEngine
    private let storeQueue = DispatchQueue(label: "com.greglum.kurofetch.store", qos: .userInitiated)
    private let aiQueue = DispatchQueue(label: "com.greglum.kurofetch.ai", qos: .userInitiated, attributes: .concurrent)
    internal let connectorQueue = DispatchQueue(label: "com.greglum.kurofetch.connectors", qos: .userInitiated, attributes: .concurrent)

    public init(engine: KuroEngine) {
        self.engine = engine
    }

    /// Lets Notion and Linear sign-ins use the login Keychain. Only the normal app launch calls
    /// this, so tests, harness runs, and `KURO_FETCH_DB` runs never touch the real Keychain item.
    /// Release builds never attach it, so they never read those Keychain items.
    public func attachKeychain() {
        #if DEBUG
        engine.setSecretVault(vault: KeychainSecretVault())
        #endif
    }

    public static func openDefault() throws -> LiveFFIStoreClient {
        do { return LiveFFIStoreClient(engine: try KuroEngine.openDefault()) }
        catch { throw FFIMap.mapError(error) }
    }

    public static func open(dbPath: String) throws -> LiveFFIStoreClient {
        do { return LiveFFIStoreClient(engine: try KuroEngine.open(dbPath: dbPath)) }
        catch { throw FFIMap.mapError(error) }
    }

    public static func openInMemory() throws -> LiveFFIStoreClient {
        do { return LiveFFIStoreClient(engine: try KuroEngine.openInMemory()) }
        catch { throw FFIMap.mapError(error) }
    }

    internal func onStore<T: Sendable>(_ work: @escaping @Sendable (KuroEngine) throws -> T) async throws -> T {
        let eng = engine
        return try await withCheckedThrowingContinuation { cont in
            storeQueue.async {
                do { cont.resume(returning: try work(eng)) }
                catch { cont.resume(throwing: FFIMap.mapError(error)) }
            }
        }
    }

    internal func onAi<T: Sendable>(_ work: @escaping @Sendable (KuroEngine) throws -> T) async throws -> T {
        let eng = engine
        return try await withCheckedThrowingContinuation { cont in
            aiQueue.async {
                do { cont.resume(returning: try work(eng)) }
                catch { cont.resume(throwing: FFIMap.mapError(error)) }
            }
        }
    }

    internal func onConnector<T: Sendable>(_ work: @escaping @Sendable (KuroEngine) throws -> T) async throws -> T {
        let eng = engine
        return try await withCheckedThrowingContinuation { cont in
            connectorQueue.async {
                do { cont.resume(returning: try work(eng)) }
                catch { cont.resume(throwing: FFIMap.mapError(error)) }
            }
        }
    }

    public func currentWeekStartDate() -> String { currentWeekStart() }

    public func shiftWeekStartDate(_ weekStart: String, deltaWeeks: Int64) throws -> String {
        do { return try shiftWeekStart(weekStart: weekStart, deltaWeeks: deltaWeeks) }
        catch { throw FFIMap.mapError(error) }
    }

    public func validateExternalUrlString(_ url: String) throws -> String {
        do { return try validateExternalUrl(url: url) }
        catch { throw FFIMap.mapError(error) }
    }

    public func dataVersion() async throws -> Int64 { try await onStore { try $0.getDataVersion() } }
    public func readSettings() async throws -> KuroSettings { try await onStore { FFIMap.settings(try $0.readSettings()) } }
    public func getWeek(_ weekStart: String) async throws -> WeekView { try await onStore { FFIMap.weekView(try $0.getWeek(weekStart: weekStart)) } }
    public func setIntention(weekStart: String, intention: String) async throws -> String {
        try await onStore { try $0.setIntention(weekStart: weekStart, intention: intention) }
    }

    public func addBlock(_ input: AddBlockInput) async throws -> KuroBlock {
        try await onStore {
            FFIMap.block(try $0.addBlock(input: FfiAddBlockInput(
                weekStart: input.weekStart, dayKey: FFIMap.ffiDayKey(input.dayKey),
                kind: FFIMap.ffiBlockKind(input.kind), textMd: input.textMd,
                minutes: input.minutes, goalId: input.goalId
            )))
        }
    }

    public func updateBlockText(blockId: String, textMd: String) async throws -> KuroBlock {
        try await onStore { FFIMap.block(try $0.updateBlockText(blockId: blockId, textMd: textMd)) }
    }

    public func toggleTodo(blockId: String) async throws -> KuroBlock {
        try await onStore { FFIMap.block(try $0.toggleTodo(blockId: blockId)) }
    }

    public func moveBlock(blockId: String, targetDay: DayKey, beforeBlockId: String?) async throws -> KuroBlock {
        try await onStore { FFIMap.block(try $0.moveBlock(blockId: blockId, targetDay: FFIMap.ffiDayKey(targetDay), beforeBlockId: beforeBlockId)) }
    }

    public func setBlockGoal(blockId: String, goalId: String?) async throws -> KuroBlock {
        try await onStore { FFIMap.block(try $0.setBlockGoal(blockId: blockId, goalId: goalId)) }
    }

    public func setBlockMinutes(blockId: String, minutes: Int64?) async throws -> KuroBlock {
        try await onStore { FFIMap.block(try $0.setBlockMinutes(blockId: blockId, minutes: minutes)) }
    }

    public func deleteBlock(blockId: String) async throws {
        try await onStore { try $0.deleteBlock(blockId: blockId) }
    }

    public func createGoal(name: String, hue: Int64) async throws -> KuroGoal {
        try await onStore { FFIMap.goal(try $0.createGoal(name: name, hue: hue)) }
    }

    public func archiveGoal(goalId: String) async throws {
        try await onStore { try $0.archiveGoal(goalId: goalId) }
    }

    public func updateSettings(_ patch: UpdateSettingsPatch) async throws -> KuroSettings {
        let ffiPatch = FfiUpdateSettingsInput(
            theme: patch.theme, density: patch.density, surface: patch.surface,
            dayHours: patch.dayHours, captureShortcut: patch.captureShortcut, obsidianDir: patch.obsidianDir,
            obsidianExportSubdir: patch.obsidianExportSubdir,
            aiProvider: patch.aiProvider, aiModel: patch.aiModel, aiOllamaUrl: patch.aiOllamaUrl,
            calendarAutoSync: patch.calendarAutoSync, hideMeetingTimes: patch.hideMeetingTimes,
            soundEffects: patch.soundEffects
        )
        return try await onStore { FFIMap.settings(try $0.updateSettings(input: ffiPatch)) }
    }

    public func triggerRollover(targetWeekStart: String) async throws -> RolloverSummary {
        try await onStore {
            let r = try $0.triggerRollover(targetWeekStart: targetWeekStart)
            return RolloverSummary(fromWeekStart: r.fromWeekStart, toWeekStart: r.toWeekStart, carriedCount: r.carriedCount, skippedExisting: r.skippedExisting)
        }
    }

    public func searchBlocks(query: String, limit: Int64) async throws -> [SearchHit] {
        try await onStore {
            try $0.searchBlocks(query: query, limit: limit).map {
                SearchHit(blockId: $0.blockId, weekStart: $0.weekStart, dayKey: FFIMap.dayKey($0.dayKey), kind: FFIMap.blockKind($0.kind), textMd: $0.textMd, done: $0.done, goalId: $0.goalId)
            }
        }
    }

    public func importCalendarEvents(weekStart: String, events: [CalendarEventInput], reconcileSourcePrefix: String?) async throws -> CalendarImportSummary {
        let ffiEvents = events.map {
            FfiCalendarEventInput(sourcePrefix: $0.sourcePrefix, eventId: $0.eventId, occurrenceStart: $0.occurrenceStart, localDate: $0.localDate, startTimeLabel: $0.startTimeLabel, title: $0.title, minutes: $0.minutes, allDay: $0.allDay, busy: $0.busy, cancelled: $0.cancelled, declined: $0.declined)
        }
        return try await onStore {
            let s = try $0.importCalendarEvents(weekStart: weekStart, events: ffiEvents, reconcileSourcePrefix: reconcileSourcePrefix)
            return CalendarImportSummary(weekStart: s.weekStart, added: s.added, updated: s.updated, restored: s.restored, skipped: s.skipped, removedStale: s.removedStale)
        }
    }

    public func importIcsFile(weekStart: String, filePath: String) async throws -> CalendarImportSummary {
        try await onStore {
            let s = try $0.importIcsFile(weekStart: weekStart, filePath: filePath)
            return CalendarImportSummary(weekStart: s.weekStart, added: s.added, updated: s.updated, restored: s.restored, skipped: s.skipped, removedStale: s.removedStale)
        }
    }

    public func exportWeekMarkdown(weekStart: String, targetPath: String) async throws -> ExportResult {
        try await onStore {
            let r = try $0.exportWeekMarkdown(weekStart: weekStart, targetPath: targetPath)
            return ExportResult(path: r.path, weekStart: r.weekStart, preservedNotes: r.preservedNotes)
        }
    }

    public func undoLast() async throws -> String? { try await onStore { try $0.undoLast() } }
    public func redoLast() async throws -> String? { try await onStore { try $0.redoLast() } }

    public func getUndoStatus() async throws -> UndoStatus {
        try await onStore {
            let s = try $0.getUndoStatus()
            return UndoStatus(canUndo: s.canUndo, canRedo: s.canRedo, lastLabel: s.lastLabel)
        }
    }

    public func listRoutines() async throws -> [KuroRoutine] {
        try await onStore {
            try $0.listRoutines().map {
                KuroRoutine(id: $0.id, textMd: $0.textMd, days: $0.days.map(FFIMap.dayKey), minutes: $0.minutes, goalId: $0.goalId, updatedAt: $0.updatedAt)
            }
        }
    }

    public func addRoutine(_ input: AddRoutineInput) async throws -> KuroRoutine {
        try await onStore {
            let r = try $0.addRoutine(input: FfiAddRoutineInput(textMd: input.textMd, days: input.days.map(FFIMap.ffiDayKey), minutes: input.minutes, goalId: input.goalId))
            return KuroRoutine(id: r.id, textMd: r.textMd, days: r.days.map(FFIMap.dayKey), minutes: r.minutes, goalId: r.goalId, updatedAt: r.updatedAt)
        }
    }

    public func deleteRoutine(routineId: String) async throws { try await onStore { try $0.deleteRoutine(routineId: routineId) } }
    public func seedWeekRoutines(weekStart: String) async throws -> Int64 { try await onStore { try $0.seedWeekRoutines(weekStart: weekStart) } }
    public func listIcebox() async throws -> [KuroBlock] { try await onStore { try $0.listIcebox().map(FFIMap.block) } }
    public func addIceboxItem(textMd: String, minutes: Int64?, goalId: String?) async throws -> KuroBlock {
        try await onStore { FFIMap.block(try $0.addIceboxItem(textMd: textMd, minutes: minutes, goalId: goalId)) }
    }
    public func moveBlockToWeek(blockId: String, targetWeekStart: String, targetDay: DayKey) async throws -> KuroBlock {
        try await onStore { FFIMap.block(try $0.moveBlockToWeek(blockId: blockId, targetWeekStart: targetWeekStart, targetDay: FFIMap.ffiDayKey(targetDay))) }
    }

    public func listArchivedWeeks(currentWeekStart: String) async throws -> [ArchiveWeekSummary] {
        try await onStore {
            try $0.listArchivedWeeks(currentWeekStart: currentWeekStart).map {
                ArchiveWeekSummary(weekId: $0.weekId, startDate: $0.startDate, intention: $0.intention, doneCount: $0.doneCount, openCount: $0.openCount, plannedMinutes: $0.plannedMinutes)
            }
        }
    }

    public func goalBalance(weekStart: String) async throws -> [GoalBalanceRow] {
        try await onStore {
            try $0.goalBalance(weekStart: weekStart).map {
                GoalBalanceRow(goalId: $0.goalId, goalName: $0.goalName, hue: $0.hue, doneMinutes: $0.doneMinutes, openMinutes: $0.openMinutes, doneCount: $0.doneCount, openCount: $0.openCount)
            }
        }
    }

    public func getStaleItems(minCarries: Int64) async throws -> [StaleItem] {
        try await onStore {
            try $0.getStaleItems(minCarries: minCarries).map {
                StaleItem(blockId: $0.blockId, weekStart: $0.weekStart, dayKey: FFIMap.dayKey($0.dayKey), textMd: $0.textMd, carries: $0.carries, minutes: $0.minutes, goalId: $0.goalId)
            }
        }
    }

    public func closeDay(weekStart: String, fromDay: DayKey, toDay: DayKey, blockIds: [String]?) async throws -> CloseDayPlan {
        try await onStore {
            let c = try $0.closeDay(weekStart: weekStart, fromDay: FFIMap.ffiDayKey(fromDay), toDay: FFIMap.ffiDayKey(toDay), blockIds: blockIds)
            return CloseDayPlan(weekStart: c.weekStart, fromDay: FFIMap.dayKey(c.fromDay), toDay: FFIMap.dayKey(c.toDay), openBlockIds: c.openBlockIds, openTitles: c.openTitles, applied: c.applied)
        }
    }

    public func mineWeekDigest(weekStart: String) async throws -> String { try await onStore { try $0.mineWeekDigest(weekStart: weekStart) } }

    public func planWorkback(tasks: [WorkbackTaskInput], anchorDate: String, mode: String, holidayDates: [String], planId: String? = nil) async throws -> WorkbackPlan {
        let ffiTasks = tasks.map { FfiWorkbackTaskInput(id: $0.id, name: $0.name, estimateHours: $0.estimateHours, dependsOn: $0.dependsOn) }
        return try await onStore { FFIMap.workbackPlan(try $0.planWorkback(planId: planId, tasks: ffiTasks, anchorDate: anchorDate, mode: mode, holidayDates: holidayDates, extraBookedMinutes: nil)) }
    }

    public func listWorkbackPlans() async throws -> [SavedWorkbackPlan] {
        try await onStore { try $0.listWorkbackPlans().map(FFIMap.savedWorkbackPlan) }
    }

    public func saveWorkbackPlan(_ input: SaveWorkbackPlanInput) async throws -> SavedWorkbackPlan {
        let ffiInput = FfiSaveWorkbackPlanInput(
            id: input.id, name: input.name, anchorDate: input.anchorDate, mode: input.mode,
            holidayDates: input.holidayDates,
            steps: input.steps.map { FfiWorkbackTaskInput(id: $0.id, name: $0.name, estimateHours: $0.estimateHours, dependsOn: $0.dependsOn) },
            expectedUpdatedAt: input.expectedUpdatedAt
        )
        return try await onStore { FFIMap.savedWorkbackPlan(try $0.saveWorkbackPlan(input: ffiInput)) }
    }

    public func deleteWorkbackPlan(planId: String) async throws { try await onStore { try $0.deleteWorkbackPlan(planId: planId) } }

    public func scheduleWorkbackPlan(planId: String) async throws -> SchedulePlanResult {
        try await onStore {
            let r = try $0.scheduleWorkbackPlan(planId: planId)
            return SchedulePlanResult(plan: FFIMap.savedWorkbackPlan(r.plan), computed: FFIMap.workbackPlan(r.computed), createdBlockIds: r.createdBlockIds, skippedAlreadyScheduled: r.skippedAlreadyScheduled)
        }
    }

    public func listActivity(limit: Int64) async throws -> [ActivityEntry] {
        try await listActivityFiltered(limit: limit, actorFilter: nil, sinceSeq: nil)
    }

    public func listActivityFiltered(limit: Int64, actorFilter: String?, sinceSeq: Int64?) async throws -> [ActivityEntry] {
        try await onStore {
            try $0.listActivityFiltered(limit: limit, actorFilter: actorFilter, sinceSeq: sinceSeq).map {
                ActivityEntry(seq: $0.seq, actor: $0.actor, label: $0.label, summary: $0.summary, blockCount: $0.blockCount, createdAt: $0.createdAt, undone: $0.undone, reversible: $0.reversible)
            }
        }
    }

    public func undoActivityEntry(seq: Int64) async throws -> String { try await onStore { try $0.undoActivityEntry(seq: seq) } }

    public func previewQuickCapture(raw: String, referenceWeekStart: String, defaultDay: DayKey) async throws -> ParsedCapture {
        try await onStore {
            let p = try $0.previewQuickCapture(raw: raw, referenceWeekStart: referenceWeekStart, defaultDay: FFIMap.ffiDayKey(defaultDay))
            return ParsedCapture(weekStart: p.weekStart, dayKey: FFIMap.dayKey(p.dayKey), kind: FFIMap.blockKind(p.kind), textMd: p.textMd, minutes: p.minutes, goalId: p.goalId, goalName: p.goalName)
        }
    }

    public func quickCapture(raw: String, referenceWeekStart: String, defaultDay: DayKey) async throws -> KuroBlock {
        try await onStore { FFIMap.block(try $0.quickCapture(raw: raw, referenceWeekStart: referenceWeekStart, defaultDay: FFIMap.ffiDayKey(defaultDay))) }
    }

    public func createBackup() async throws -> BackupInfo {
        try await onStore {
            let b = try $0.createBackup(keepDays: 7)
            return BackupInfo(path: b.path, bytes: b.bytes, prunedCount: b.prunedCount)
        }
    }

    public func exportJsonSnapshot() async throws -> String { try await onStore { try $0.exportJsonSnapshot() } }

    public func exportJsonSnapshotTo(targetPath: String) async throws -> BackupInfo {
        try await onStore {
            let b = try $0.exportJsonSnapshotTo(targetPath: targetPath)
            return BackupInfo(path: b.path, bytes: b.bytes, prunedCount: b.prunedCount)
        }
    }

    public func detectAiProviders(ollamaUrl: String?) async throws -> [AiProviderStatus] {
        try await onAi {
            try $0.detectAiProviders(ollamaUrl: ollamaUrl).map {
                AiProviderStatus(id: $0.id, label: $0.label, kind: $0.kind, installed: $0.installed, loggedIn: $0.loggedIn, ready: $0.ready, version: $0.version, detail: $0.detail, models: $0.models)
            }
        }
    }

    public func getMcpConnectInfo() async throws -> McpConnectInfo {
        try await onStore { FFIMap.mcpInfo($0.getMcpConnectInfo()) }
    }

    public func probeMcpServer() async throws -> McpProbeResult {
        try await onAi { FFIMap.mcpProbe($0.probeMcpServer()) }
    }

    public func runAiPlan(weekStart: String, provider: String, model: String?, preset: String, userPrompt: String) async throws -> PlanProposalView {
        // Reserve ticket synchronously before async dispatch so cancel/shutdown cannot be overtaken.
        let ticketSeq: UInt64
        do {
            ticketSeq = try engine.reserveAiRun()
        } catch {
            throw FFIMap.mapError(error)
        }
        return try await onAi {
            FFIMap.proposal(try $0.runAiPlan(ticketSeq: ticketSeq, weekStart: weekStart, provider: provider, model: model, preset: preset, userPrompt: userPrompt))
        }
    }

    public func cancelAiPlan() { engine.cancelAiPlan() }
    public func shutdownAi() { engine.shutdownAi() }

    public func applyAiPlan(weekStart: String, provider: String, label: String, mutations: [ProposalMutationView]) async throws -> ApplyPlanBatchResult {
        let ffiMuts = FFIMap.ffiMutations(mutations)
        return try await onStore {
            let r = try $0.applyAiPlan(weekStart: weekStart, provider: provider, label: label, mutations: ffiMuts)
            return ApplyPlanBatchResult(applied: r.applied, skipped: r.skipped, skippedReasons: r.skippedReasons, undoLabel: r.undoLabel)
        }
    }
}
#endif
