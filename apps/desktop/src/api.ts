import { invoke, type InvokeArgs } from '@tauri-apps/api/core'
import type {
  ActivityEntry,
  AddBlockInput,
  AddRoutineInput,
  AiProviderStatus,
  ApplyPlanBatchResult,
  ArchiveWeekSummary,
  BackupInfo,
  Block,
  CalendarImportSummary,
  CloseDayPlan,
  DayKey,
  ExportResult,
  Goal,
  GoalBalanceRow,
  McpConnectInfo,
  ParsedCapture,
  PlanProposalView,
  ProposalMutationView,
  RolloverSummary,
  Routine,
  SavedWorkbackPlan,
  SaveWorkbackPlanInput,
  SchedulePlanResult,
  SearchHit,
  Settings,
  SettingsPatch,
  StaleItem,
  UndoStatus,
  WeekView,
  WorkbackPlan,
  WorkbackParams,
} from './types'

// Webview clock reading when this module first ran, for the launch benchmark.
const scriptStartMs = performance.now()

export const isTauriRuntime = (): boolean =>
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

// Tauri commands reject with plain strings; fixture and JS failures reject with Error.
export const errorMessage = (err: unknown): string => (err instanceof Error ? err.message : String(err))

type FixtureApi = typeof import('./fixture').fixtureApi

// Desktop calls the Tauri command; the browser build falls back to the in-memory fixture.
async function call<T>(
  cmd: string,
  args: InvokeArgs | undefined,
  fallback: (fixture: FixtureApi) => T | Promise<T>,
): Promise<T> {
  return isTauriRuntime() ? invoke<T>(cmd, args) : fallback((await import('./fixture')).fixtureApi)
}

export const api = {
  getCurrentWeekStart: (): Promise<string> =>
    call('get_current_week_start', undefined, (f) => f.getCurrentWeekStart()),

  shiftWeekStart: (weekStart: string, deltaWeeks: number): Promise<string> =>
    call('shift_week_start', { weekStart, deltaWeeks }, (f) => f.shiftWeekStart(weekStart, deltaWeeks)),

  getDataVersion: (): Promise<number> => call('get_data_version', undefined, () => 1),

  getShortcutStatus: (): Promise<string> =>
    call('get_shortcut_status', undefined, () => 'active (CmdOrCtrl+Alt+W)'),

  reportFrame1: (paintMs: number): Promise<void> =>
    isTauriRuntime()
      ? invoke('report_frame1', { scriptMs: scriptStartMs, paintMs })
      : Promise.resolve(),

  getWeek: (weekStart: string): Promise<WeekView> =>
    call('get_week', { weekStart }, (f) => f.getWeek(weekStart)),

  setIntention: (weekStart: string, intention: string): Promise<string> =>
    call('set_intention', { weekStart, intention }, (f) => f.setIntention(weekStart, intention)),

  addBlock: (input: AddBlockInput): Promise<Block> =>
    call('add_block', { input }, (f) => f.addBlock(input)),

  updateBlockText: (blockId: string, textMd: string): Promise<Block> =>
    call('update_block_text', { blockId, textMd }, (f) => f.updateBlockText(blockId, textMd)),

  toggleTodo: (blockId: string): Promise<Block> =>
    call('toggle_todo', { blockId }, (f) => f.toggleTodo(blockId)),

  moveBlock: (blockId: string, targetDay: DayKey, beforeBlockId: string | null = null): Promise<Block> =>
    call('move_block', { blockId, targetDay, beforeBlockId }, (f) =>
      f.moveBlock(blockId, targetDay, beforeBlockId),
    ),

  setBlockGoal: (blockId: string, goalId: string | null): Promise<Block> =>
    call('set_block_goal', { blockId, goalId }, (f) => f.setBlockGoal(blockId, goalId)),

  setBlockMinutes: (blockId: string, minutes: number | null): Promise<Block> =>
    call('set_block_minutes', { blockId, minutes }, (f) => f.setBlockMinutes(blockId, minutes)),

  deleteBlock: (blockId: string): Promise<void> =>
    call('delete_block', { blockId }, (f) => f.deleteBlock(blockId)),

  createGoal: (name: string, hue: number): Promise<Goal> =>
    call('create_goal', { name, hue }, (f) => f.createGoal(name, hue)),

  archiveGoal: (goalId: string): Promise<void> =>
    call('archive_goal', { goalId }, (f) => f.archiveGoal(goalId)),

  updateSettings: (patch: SettingsPatch): Promise<Settings> =>
    call('update_settings', patch, (f) => f.updateSettings(patch)),

  triggerRollover: (targetWeekStart: string): Promise<RolloverSummary> =>
    call('trigger_rollover', { targetWeekStart }, (f) => f.triggerRollover(targetWeekStart)),

  searchBlocks: (query: string, limit = 20): Promise<SearchHit[]> =>
    call('search_blocks', { query, limit }, (f) => f.searchBlocks(query, limit)),

  syncMacosCalendar: (weekStart: string): Promise<CalendarImportSummary> =>
    invoke('sync_macos_calendar', { weekStart }),

  importIcsFile: (weekStart: string, filePath: string): Promise<CalendarImportSummary> =>
    invoke('import_ics_file', { weekStart, filePath }),

  exportWeekMarkdown: (weekStart: string, targetPath: string): Promise<ExportResult> =>
    invoke('export_week_markdown', { weekStart, targetPath }),

  undoLast: (): Promise<string | null> => call('undo_last', undefined, (f) => f.undoLast()),

  redoLast: (): Promise<string | null> => call('redo_last', undefined, (f) => f.redoLast()),

  getUndoStatus: (): Promise<UndoStatus> =>
    call('get_undo_status', undefined, (f) => f.getUndoStatus()),

  listRoutines: (): Promise<Routine[]> => call('list_routines', undefined, (f) => f.listRoutines()),

  addRoutine: (input: AddRoutineInput): Promise<Routine> =>
    call('add_routine', { input }, (f) => f.addRoutine(input)),

  deleteRoutine: (routineId: string): Promise<void> =>
    call('delete_routine', { routineId }, (f) => f.deleteRoutine(routineId)),

  seedWeekRoutines: (weekStart: string): Promise<number> =>
    call('seed_week_routines', { weekStart }, (f) => f.seedWeekRoutines(weekStart)),

  listIcebox: (): Promise<Block[]> => call('list_icebox', undefined, (f) => f.listIcebox()),

  addIceboxItem: (textMd: string, minutes: number | null = null, goalId: string | null = null): Promise<Block> =>
    call('add_icebox_item', { textMd, minutes, goalId }, (f) => f.addIceboxItem(textMd, minutes, goalId)),

  moveBlockToWeek: (blockId: string, targetWeekStart: string, targetDay: DayKey): Promise<Block> =>
    call('move_block_to_week', { blockId, targetWeekStart, targetDay }, (f) =>
      f.moveBlockToWeek(blockId, targetWeekStart, targetDay),
    ),

  listArchivedWeeks: (currentWeekStart: string): Promise<ArchiveWeekSummary[]> =>
    call('list_archived_weeks', { currentWeekStart }, (f) => f.listArchivedWeeks(currentWeekStart)),

  goalBalance: (weekStart: string): Promise<GoalBalanceRow[]> =>
    call('goal_balance', { weekStart }, (f) => f.goalBalance(weekStart)),

  getStaleItems: (minCarries = 2): Promise<StaleItem[]> =>
    call('get_stale_items', { minCarries }, (f) => f.getStaleItems(minCarries)),

  closeDay: (weekStart: string, fromDay: DayKey, toDay: DayKey, blockIds: string[] | null): Promise<CloseDayPlan> =>
    call('close_day', { weekStart, fromDay, toDay, blockIds }, (f) =>
      f.closeDay(weekStart, fromDay, toDay, blockIds),
    ),

  mineWeekDigest: (weekStart: string): Promise<string> =>
    call('mine_week_digest', { weekStart }, (f) => f.mineWeekDigest(weekStart)),

  planWorkback: (params: WorkbackParams): Promise<WorkbackPlan> =>
    call(
      'plan_workback',
      {
        tasks: params.tasks,
        anchorDate: params.anchorDate,
        mode: params.mode,
        holidayDates: params.holidayDates ?? [],
        planId: params.planId ?? null,
      },
      (f) => f.planWorkback(params),
    ),

  createBackup: (): Promise<BackupInfo> =>
    call('create_backup', undefined, () => ({ path: 'fixture-backup.db', bytes: 4096, prunedCount: 0 })),

  exportJsonSnapshot: (): Promise<string> =>
    call('export_json_snapshot', undefined, (f) => f.exportJsonSnapshot()),

  exportJsonSnapshotTo: (targetPath: string): Promise<BackupInfo> =>
    call('export_json_snapshot_to', { targetPath }, async (f) => ({
      path: targetPath,
      bytes: (await f.exportJsonSnapshot()).length,
      prunedCount: 0,
    })),

  openExternalUrl: (url: string): Promise<void> =>
    call('open_external_url', { url }, () => undefined),

  listWorkbackPlans: (): Promise<SavedWorkbackPlan[]> =>
    call('list_workback_plans', undefined, (f) => f.listWorkbackPlans()),

  saveWorkbackPlan: (input: SaveWorkbackPlanInput): Promise<SavedWorkbackPlan> =>
    call('save_workback_plan', { input }, (f) => f.saveWorkbackPlan(input)),

  deleteWorkbackPlan: (planId: string): Promise<void> =>
    call('delete_workback_plan', { planId }, (f) => f.deleteWorkbackPlan(planId)),

  scheduleWorkbackPlan: (planId: string): Promise<SchedulePlanResult> =>
    call('schedule_workback_plan', { planId }, (f) => f.scheduleWorkbackPlan(planId)),

  listActivity: (limit = 40): Promise<ActivityEntry[]> =>
    call('list_activity', { limit }, (f) => f.listActivity(limit)),

  undoActivityEntry: (seq: number): Promise<string> =>
    call('undo_activity_entry', { seq }, (f) => f.undoActivityEntry(seq)),

  previewQuickCapture: (
    raw: string,
    referenceWeekStart: string,
    defaultDay: DayKey,
  ): Promise<ParsedCapture> =>
    call('preview_quick_capture', { raw, referenceWeekStart, defaultDay }, (f) =>
      f.previewQuickCapture(raw, referenceWeekStart, defaultDay),
    ),

  quickCapture: (
    raw: string,
    referenceWeekStart: string,
    defaultDay: DayKey,
  ): Promise<Block> =>
    call('quick_capture', { raw, referenceWeekStart, defaultDay }, (f) =>
      f.quickCapture(raw, referenceWeekStart, defaultDay),
    ),

  detectAiProviders: (ollamaUrl?: string | null): Promise<AiProviderStatus[]> =>
    call('detect_ai_providers', { ollamaUrl: ollamaUrl ?? null }, (f) => f.detectAiProviders()),

  getMcpConnectInfo: (): Promise<McpConnectInfo> =>
    call('get_mcp_connect_info', undefined, (f) => f.getMcpConnectInfo()),

  runAiPlan: (params: {
    weekStart: string
    provider: string
    model: string | null
    preset: string
    userPrompt: string
  }): Promise<PlanProposalView> =>
    call('run_ai_plan', params, (f) =>
      f.runAiPlan(params.weekStart, params.provider, params.model, params.preset),
    ),

  cancelAiPlan: (): Promise<void> =>
    call('cancel_ai_plan', undefined, (f) => f.cancelAiPlan()),

  applyAiPlan: (params: {
    weekStart: string
    provider: string
    label: string
    mutations: ProposalMutationView[]
  }): Promise<ApplyPlanBatchResult> =>
    call('apply_ai_plan', params, (f) =>
      f.applyAiPlan(params.weekStart, params.provider, params.label, params.mutations),
    ),
}
