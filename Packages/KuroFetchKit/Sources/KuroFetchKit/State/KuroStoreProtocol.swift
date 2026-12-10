import Foundation

public protocol KuroStoreClient: Sendable {
    func currentWeekStartDate() -> String
    func shiftWeekStartDate(_ weekStart: String, deltaWeeks: Int64) throws -> String
    func validateExternalUrlString(_ url: String) throws -> String

    func dataVersion() async throws -> Int64
    func readSettings() async throws -> KuroSettings
    func getWeek(_ weekStart: String) async throws -> WeekView
    func setIntention(weekStart: String, intention: String) async throws -> String
    func addBlock(_ input: AddBlockInput) async throws -> KuroBlock
    func updateBlockText(blockId: String, textMd: String) async throws -> KuroBlock
    func toggleTodo(blockId: String) async throws -> KuroBlock
    func moveBlock(blockId: String, targetDay: DayKey, beforeBlockId: String?) async throws -> KuroBlock
    func setBlockGoal(blockId: String, goalId: String?) async throws -> KuroBlock
    func setBlockMinutes(blockId: String, minutes: Int64?) async throws -> KuroBlock
    func deleteBlock(blockId: String) async throws
    func createGoal(name: String, hue: Int64) async throws -> KuroGoal
    func archiveGoal(goalId: String) async throws
    func updateSettings(_ patch: UpdateSettingsPatch) async throws -> KuroSettings
    func triggerRollover(targetWeekStart: String) async throws -> RolloverSummary
    func searchBlocks(query: String, limit: Int64) async throws -> [SearchHit]
    func importCalendarEvents(weekStart: String, events: [CalendarEventInput], reconcileSourcePrefix: String?) async throws -> CalendarImportSummary
    func importIcsFile(weekStart: String, filePath: String) async throws -> CalendarImportSummary
    func exportWeekMarkdown(weekStart: String, targetPath: String) async throws -> ExportResult
    func exportWeekToObsidian(weekStart: String) async throws -> ExportResult
    func undoLast() async throws -> String?
    func redoLast() async throws -> String?
    func getUndoStatus() async throws -> UndoStatus
    func listRoutines() async throws -> [KuroRoutine]
    func addRoutine(_ input: AddRoutineInput) async throws -> KuroRoutine
    func deleteRoutine(routineId: String) async throws
    func seedWeekRoutines(weekStart: String) async throws -> Int64
    func listIcebox() async throws -> [KuroBlock]
    func addIceboxItem(textMd: String, minutes: Int64?, goalId: String?) async throws -> KuroBlock
    func moveBlockToWeek(blockId: String, targetWeekStart: String, targetDay: DayKey) async throws -> KuroBlock
    func listArchivedWeeks(currentWeekStart: String) async throws -> [ArchiveWeekSummary]
    func goalBalance(weekStart: String) async throws -> [GoalBalanceRow]
    func getStaleItems(minCarries: Int64) async throws -> [StaleItem]
    func closeDay(weekStart: String, fromDay: DayKey, toDay: DayKey, blockIds: [String]?) async throws -> CloseDayPlan
    func mineWeekDigest(weekStart: String) async throws -> String
    func planWorkback(tasks: [WorkbackTaskInput], anchorDate: String, mode: String, holidayDates: [String], planId: String?) async throws -> WorkbackPlan
    func listWorkbackPlans() async throws -> [SavedWorkbackPlan]
    func saveWorkbackPlan(_ input: SaveWorkbackPlanInput) async throws -> SavedWorkbackPlan
    func deleteWorkbackPlan(planId: String) async throws
    func scheduleWorkbackPlan(planId: String) async throws -> SchedulePlanResult
    func listActivity(limit: Int64) async throws -> [ActivityEntry]
    func listActivityFiltered(limit: Int64, actorFilter: String?, sinceSeq: Int64?) async throws -> [ActivityEntry]
    func undoActivityEntry(seq: Int64) async throws -> String
    func previewQuickCapture(raw: String, referenceWeekStart: String, defaultDay: DayKey) async throws -> ParsedCapture
    func quickCapture(raw: String, referenceWeekStart: String, defaultDay: DayKey) async throws -> KuroBlock
    func createBackup() async throws -> BackupInfo
    func exportJsonSnapshot() async throws -> String
    func exportJsonSnapshotTo(targetPath: String) async throws -> BackupInfo
    func detectAiProviders(ollamaUrl: String?) async throws -> [AiProviderStatus]
    func getMcpConnectInfo() async throws -> McpConnectInfo
    func probeMcpServer() async throws -> McpProbeResult
    func runAiPlan(weekStart: String, provider: String, model: String?, preset: String, userPrompt: String) async throws -> PlanProposalView
    func cancelAiPlan()
    func shutdownAi()
    func applyAiPlan(weekStart: String, provider: String, label: String, mutations: [ProposalMutationView]) async throws -> ApplyPlanBatchResult
    func discoverStdioMcpServers() async throws -> [DiscoveredMcpServer]
    func inspectMcpServerTools(sourceClient: String, serverName: String, expectedConnectorId: String) async throws -> McpInspectResult
    func pullMcpServerTool(sourceClient: String, serverName: String, expectedConnectorId: String, toolName: String, argumentsJson: String) async throws -> McpPullResult
    func scanObsidianDrafts(vaultDirOverride: String?) async throws -> ObsidianPullResult
    func scanObsidianOutline(relPath: String, vaultDirOverride: String?) async throws -> [WorkbackTaskInput]
    func importExternalItems(weekStart: String, label: String, actor: String, items: [ExternalImportItem]) async throws -> ExternalImportResult
    func listExternalLinksForWeek(weekStart: String) async throws -> [ExternalLinkInfo]
    func cancelConnectorRun()
    func remoteConnectorStatuses() async throws -> [RemoteConnectorStatus]
    /// Returns the sign-in page to open in the browser.
    func beginRemoteSignIn(service: RemoteService) async throws -> URL
    /// Waits for the browser to come back, then saves the sign-in to the Keychain.
    func finishRemoteSignIn(service: RemoteService) async throws -> RemoteConnectorStatus
    func connectRemoteApiKey(service: RemoteService, apiKey: String) async throws -> RemoteConnectorStatus
    func disconnectRemote(service: RemoteService) async throws -> RemoteDisconnectResult
    func listNotionDatabases(query: String) async throws -> [RemoteDatabaseOption]
    func chooseNotionDatabase(_ option: RemoteDatabaseOption) async throws -> RemoteConnectorStatus
    func pullRemoteTasks(service: RemoteService) async throws -> McpPullResult
    func runAiPlanWithContext(weekStart: String, provider: String, model: String?, preset: String, userPrompt: String, externalContext: [ExternalContextSnippet]) async throws -> PlanProposalView
    func countUnrolledPreviousTodos(targetWeekStart: String) async throws -> Int64
    func startNextWeek(currentWeekStart: String) async throws -> RolloverSummary
    func markWeekReviewed(weekStart: String, reviewed: Bool) async throws -> Bool
    func listAllGoals() async throws -> [KuroGoal]
    func updateGoal(goalId: String, name: String?, hue: Int64?, archived: Bool?) async throws -> KuroGoal
    func updateRoutine(_ input: UpdateRoutineInput) async throws -> KuroRoutine
    func listBackups() async throws -> [BackupEntry]
    func restoreSqliteBackup(sourcePath: String) async throws -> BackupInfo
    func restoreJsonSnapshotFrom(sourcePath: String) async throws -> BackupInfo
    func prepMeetings(weekStart: String, eventBlockIds: [String]?, apply: Bool) async throws -> PrepMeetingsPlan
    func bulkUpdateBlocks(blockIds: [String], action: BulkBlockAction) async throws -> BulkBlockResult
    func setWeekReflection(weekStart: String, reflectionMd: String) async throws -> String
    /// Read-only: returns nil when the week has no row yet. Never creates a week or seeds routines.
    func peekWeek(weekStart: String) async throws -> WeekView?
    /// Guarded move; throws a `conflict:` validation error when the block or anchor moved elsewhere.
    func placeBlock(_ request: PlaceBlockRequest) async throws -> KuroBlock
}
