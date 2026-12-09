import type { DayKey } from './types'

export type AiProviderId = 'claude' | 'codex' | 'agy' | 'grok' | 'ollama'
export type AiPreset = 'rebalance' | 'triage' | 'backlog' | 'custom'

export interface AiProviderStatus {
  id: string
  label: string
  kind: 'cli' | 'local'
  installed: boolean
  loggedIn: boolean
  ready: boolean
  version: string | null
  detail: string
  models: string[]
}

export interface McpClientCommand {
  id: string
  label: string
  command: string
  note: string
}

export interface PromptRecipe {
  id: string
  title: string
  prompt: string
}

export interface McpConnectInfo {
  mcpBinPath: string
  mcpBinExists: boolean
  translocated: boolean
  dbPath: string
  customDbEnv: boolean
  clients: McpClientCommand[]
  desktopConfigJson: string
  promptRecipes: PromptRecipe[]
}

export interface ProposalMutationView {
  op: string
  blockId: string | null
  targetDay: DayKey | null
  textMd: string | null
  minutes: number | null
  goalId: string | null
  expectedUpdatedAt: string | null
  reason: string
  blockText: string | null
  currentDay: string | null
  goalName: string | null
}

export interface PlanProposalView {
  provider: string
  model: string | null
  summary: string
  baseDataVersion: number
  staleWarning: boolean
  droppedCount: number
  mutations: ProposalMutationView[]
}

export interface ApplyPlanBatchResult {
  applied: number
  skipped: number
  skippedReasons: string[]
  undoLabel: string
}
