export type DayKey = 'mon' | 'tue' | 'wed' | 'thu' | 'fri' | 'weekend' | 'notes'
export type BlockKind = 'todo' | 'text' | 'event'
export type DensityMode = 'comfortable' | 'compact'
export type SurfaceMode = 'slate' | 'oceanic'
export type ThemeMode = 'light' | 'dark' | 'system'
export type NavView = 'today' | 'week' | 'review' | 'workback' | 'backlog' | 'archive'

export interface Block {
  id: string
  weekId: string
  dayKey: DayKey
  kind: BlockKind
  textMd: string
  done: boolean
  minutes: number | null
  carries: number
  goalId: string | null
  sortKey: string
  updatedAt: string
}

export interface Goal {
  id: string
  name: string
  hue: number
  archived: boolean
  updatedAt: string
}

export interface Settings {
  theme: ThemeMode
  density: DensityMode
  surface: SurfaceMode
  accent: string
  dayHours: number
  captureShortcut: string
  obsidianDir: string | null
  aiProvider: string | null
  aiModel: string | null
  aiOllamaUrl: string | null
}

export type SettingsPatch = Partial<
  Omit<Settings, 'obsidianDir' | 'aiProvider' | 'aiModel' | 'aiOllamaUrl'>
> & {
  obsidianDir?: string
  aiProvider?: string
  aiModel?: string
  aiOllamaUrl?: string
}

export interface DayBucket {
  dayKey: DayKey
  blocks: Block[]
  plannedMinutes: number
  openTodos: number
  doneTodos: number
}

export interface WeekView {
  id: string
  startDate: string
  intention: string
  days: DayBucket[]
  goals: Goal[]
  settings: Settings
  totalOpen: number
  totalDone: number
  totalPlannedMinutes: number
  weekCapacityMinutes: number
  dataVersion: number
}

export interface AddBlockInput {
  weekStart: string
  dayKey: DayKey
  kind: BlockKind
  textMd: string
  minutes: number | null
  goalId: string | null
}

export interface RolloverSummary {
  fromWeekStart: string
  toWeekStart: string
  carriedCount: number
  skippedExisting: number
}

export interface SearchHit {
  blockId: string
  weekStart: string
  dayKey: DayKey
  kind: BlockKind
  textMd: string
  done: boolean
  goalId: string | null
}

export interface CalendarImportSummary {
  weekStart: string
  added: number
  updated: number
  restored: number
  skipped: number
  removedStale: number
}

export interface ExportResult {
  path: string
  weekStart: string
  preservedNotes: boolean
}

export interface Routine {
  id: string
  textMd: string
  days: DayKey[]
  minutes: number | null
  goalId: string | null
  updatedAt: string
}

export interface AddRoutineInput {
  textMd: string
  days: DayKey[]
  minutes: number | null
  goalId: string | null
}

export interface GoalBalanceRow {
  goalId: string
  goalName: string
  hue: number
  doneMinutes: number
  openMinutes: number
  doneCount: number
  openCount: number
}

export interface StaleItem {
  blockId: string
  weekStart: string
  dayKey: DayKey
  textMd: string
  carries: number
  minutes: number | null
  goalId: string | null
}

export interface ArchiveWeekSummary {
  weekId: string
  startDate: string
  intention: string
  doneCount: number
  openCount: number
  plannedMinutes: number
}

export interface CloseDayPlan {
  weekStart: string
  fromDay: DayKey
  toDay: DayKey
  openBlockIds: string[]
  openTitles: string[]
  applied: boolean
}

export interface WorkbackTaskInput {
  id: string
  name: string
  estimateHours: number
  dependsOn: string[]
}

export interface WorkbackParams {
  tasks: WorkbackTaskInput[]
  anchorDate: string
  mode: 'workback' | 'forward'
  holidayDates?: string[]
  planId?: string | null
}

interface ScheduledTask {
  id: string
  name: string
  startDate: string
  endDate: string
  estimateHours: number
  workingDaysUsed: number
  late: boolean
  dependsOn: string[]
}

export interface WorkbackPlan {
  anchorDate: string
  mode: string
  finishDate: string
  tasks: ScheduledTask[]
  lateTasks: string[]
}

export interface UndoStatus {
  canUndo: boolean
  canRedo: boolean
  lastLabel: string | null
}

export interface BackupInfo {
  path: string
  bytes: number
  prunedCount: number
}

export interface ActivityEntry {
  seq: number
  actor: string
  label: string
  summary: string
  blockCount: number
  undone: boolean
  reversible: boolean
  createdAt: string
}

export interface SavedWorkbackStep {
  id: string
  stepKey: string
  name: string
  estimateHours: number
  dependsOn: string[]
  linkedBlockId: string | null
  linkedWeekStart: string | null
  linkedDayKey: DayKey | null
  linkedDone: boolean
}

export interface SavedWorkbackPlan {
  id: string
  name: string
  anchorDate: string
  mode: 'workback' | 'forward'
  holidayDates: string[]
  steps: SavedWorkbackStep[]
  updatedAt: string
}

export interface SaveWorkbackPlanInput {
  id: string | null
  name: string
  anchorDate: string
  mode: 'workback' | 'forward'
  holidayDates: string[]
  steps: WorkbackTaskInput[]
  expectedUpdatedAt?: string | null
}

export interface SchedulePlanResult {
  plan: SavedWorkbackPlan
  computed: WorkbackPlan
  createdBlockIds: string[]
  skippedAlreadyScheduled: number
}

export interface ParsedCapture {
  weekStart: string
  dayKey: DayKey
  kind: BlockKind
  textMd: string
  minutes: number | null
  goalId: string | null
  goalName: string | null
}

export type {
  AiPreset,
  AiProviderStatus,
  ApplyPlanBatchResult,
  McpClientCommand,
  McpConnectInfo,
  PlanProposalView,
  PromptRecipe,
  ProposalMutationView,
} from './aiTypes'
