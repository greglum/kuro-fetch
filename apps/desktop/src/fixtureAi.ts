import type {
  AiProviderStatus,
  ApplyPlanBatchResult,
  McpConnectInfo,
  PlanProposalView,
  ProposalMutationView,
} from './aiTypes'
import type { Block, DayKey, Goal } from './types'

interface FixtureAiHost {
  blocks: Block[]
  goals: Goal[]
  iceboxWeekId: string
  weekIdOf: (weekStart: string) => string
  nextSortKey: (weekId: string, dayKey: DayKey) => string
  insertBlock: (
    id: string,
    weekId: string,
    dayKey: DayKey,
    kind: Block['kind'],
    textMd: string,
    minutes: number | null,
    goalId: string | null,
  ) => Block
  nextId: (prefix: string) => string
  recordActivity: (
    label: string,
    summary: string,
    beforeBlocks: Block[],
    blockCount?: number,
    actor?: string,
  ) => void
}

export function createFixtureAi(host: FixtureAiHost) {
  return {
    detectAiProviders: async (): Promise<AiProviderStatus[]> => [
      {
        id: 'claude',
        label: 'Claude Code',
        kind: 'cli',
        installed: true,
        loggedIn: true,
        ready: true,
        version: '2.1.340 (Claude Code)',
        detail: 'Signed in via claude.ai',
        models: [],
      },
      {
        id: 'codex',
        label: 'Codex',
        kind: 'cli',
        installed: true,
        loggedIn: true,
        ready: true,
        version: 'codex-cli 0.174.0',
        detail: 'Logged in using ChatGPT',
        models: [],
      },
      {
        id: 'agy',
        label: 'Antigravity',
        kind: 'cli',
        installed: true,
        loggedIn: true,
        ready: true,
        version: '1.5.27',
        detail: 'CLI installed (uses native agy login)',
        models: [],
      },
      {
        id: 'grok',
        label: 'Grok Build',
        kind: 'cli',
        installed: true,
        loggedIn: true,
        ready: true,
        version: '1.0.92',
        detail: 'CLI installed (uses native grok login)',
        models: [],
      },
      {
        id: 'ollama',
        label: 'Local Ollama',
        kind: 'local',
        installed: true,
        loggedIn: true,
        ready: true,
        version: null,
        detail: '1 local model(s) ready',
        models: ['qwen4:35b-a3b-nvfp4'],
      },
    ],

    getMcpConnectInfo: async (): Promise<McpConnectInfo> => {
      const bin = '/Applications/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp'
      return {
        mcpBinPath: bin,
        mcpBinExists: true,
        translocated: false,
        dbPath: '~/Library/Application Support/com.greglum.kuro-fetch/kuro-fetch.db',
        customDbEnv: false,
        clients: [
          {
            id: 'claude',
            label: 'Claude Code',
            command: `claude mcp add --scope user kuro-fetch -- '${bin}'`,
            note: 'Uses --scope user so external sessions work in any folder.',
          },
          {
            id: 'codex',
            label: 'Codex',
            command: `codex mcp add kuro-fetch -- '${bin}'`,
            note: 'Registers kuro-fetch cleanly in ~/.codex/config.toml.',
          },
          {
            id: 'agy',
            label: 'Antigravity',
            command: `agy mcp add kuro-fetch '${bin}'`,
            note: 'Adds kuro-fetch as a stdio MCP tool server for `agy`.',
          },
          {
            id: 'grok',
            label: 'Grok Build',
            command: `grok mcp add kuro-fetch -- '${bin}'`,
            note: 'Adds kuro-fetch to `~/.grok` / Cursor MCP config.',
          },
        ],
        desktopConfigJson: JSON.stringify(
          { mcpServers: { 'kuro-fetch': { command: bin, args: [] } } },
          null,
          2,
        ),
        promptRecipes: [
          {
            id: 'rebalance',
            title: 'Plan this week around meetings',
            prompt:
              'Inspect my current week via `get_week`, respect every fixed `event`, check daily hours capacity, and rebalance overloaded days across Monday through Friday.',
          },
          {
            id: 'triage',
            title: 'Triage stale & carried tasks',
            prompt:
              'Call `get_stale_items` and `list_icebox`. Suggest which carried tasks to schedule into open capacity and apply the confirmed plan.',
          },
        ],
      }
    },

    runAiPlan: async (
      weekStart: string,
      provider: string,
      model: string | null,
      preset: string,
    ): Promise<PlanProposalView> => {
      const wid = host.weekIdOf(weekStart)
      const firstOpen = host.blocks.find(
        (b) => b.weekId === wid && b.kind === 'todo' && !b.done && b.dayKey === 'tue',
      )
      const iceItem = host.blocks.find((b) => b.weekId === host.iceboxWeekId)
      const goal = host.goals.find((g) => !g.archived) ?? null
      const mutations: ProposalMutationView[] = []

      if (firstOpen) {
        mutations.push({
          op: 'move',
          blockId: firstOpen.id,
          targetDay: 'thu',
          textMd: null,
          minutes: null,
          goalId: null,
          expectedUpdatedAt: firstOpen.updatedAt,
          reason:
            preset === 'triage'
              ? 'Move open task off Tuesday to reduce carry pressure.'
              : 'Shift deep-work block onto lighter Thursday capacity.',
          blockText: firstOpen.textMd,
          currentDay: firstOpen.dayKey,
          goalName: null,
        })
      }
      if (iceItem) {
        mutations.push({
          op: 'pull_from_backlog',
          blockId: iceItem.id,
          targetDay: 'wed',
          textMd: null,
          minutes: null,
          goalId: goal?.id ?? null,
          expectedUpdatedAt: iceItem.updatedAt,
          reason: 'Pull high-leverage backlog item into Wednesday focus window.',
          blockText: iceItem.textMd,
          currentDay: 'backlog',
          goalName: goal?.name ?? null,
        })
      }
      mutations.push({
        op: 'add',
        blockId: null,
        targetDay: 'fri',
        textMd: 'Weekly capacity review & inbox zero',
        minutes: 30,
        goalId: goal?.id ?? null,
        expectedUpdatedAt: null,
        reason: 'Reserve Friday close-out buffer.',
        blockText: 'Weekly capacity review & inbox zero',
        currentDay: null,
        goalName: goal?.name ?? null,
      })

      return {
        provider,
        model,
        summary: `Prepared ${mutations.length} scoped planning updates around booked meetings.`,
        baseDataVersion: 1,
        staleWarning: false,
        droppedCount: 0,
        mutations,
      }
    },

    cancelAiPlan: async (): Promise<void> => {},

    applyAiPlan: async (
      weekStart: string,
      provider: string,
      label: string,
      mutations: ProposalMutationView[],
    ): Promise<ApplyPlanBatchResult> => {
      const wid = host.weekIdOf(weekStart)
      const before = structuredClone(host.blocks)
      let applied = 0
      for (const item of mutations) {
        if (item.op === 'add' && item.textMd) {
          host.insertBlock(
            host.nextId('b-ai'),
            wid,
            item.targetDay ?? 'notes',
            'todo',
            item.textMd,
            item.minutes,
            item.goalId,
          )
          applied += 1
          continue
        }
        const idx = host.blocks.findIndex((b) => b.id === item.blockId)
        if (idx < 0) continue
        const blk = host.blocks[idx]
        if (item.op === 'move' && item.targetDay) {
          blk.dayKey = item.targetDay
          blk.sortKey = host.nextSortKey(wid, item.targetDay)
          applied += 1
        } else if (item.op === 'pull_from_backlog') {
          const day = item.targetDay ?? 'notes'
          blk.weekId = wid
          blk.dayKey = day
          blk.carries = 0
          blk.sortKey = host.nextSortKey(wid, day)
          applied += 1
        } else if (item.op === 'move_to_backlog') {
          blk.weekId = host.iceboxWeekId
          blk.dayKey = 'notes'
          blk.sortKey = host.nextSortKey(host.iceboxWeekId, 'notes')
          applied += 1
        } else if (item.op === 'set_minutes') {
          blk.minutes = item.minutes
          applied += 1
        } else if (item.op === 'set_goal') {
          blk.goalId = item.goalId
          applied += 1
        } else if (item.op === 'delete') {
          host.blocks.splice(idx, 1)
          applied += 1
        }
      }
      if (applied > 0) {
        host.recordActivity(label || 'Apply AI plan', `${applied} updates`, before, applied, `ai:${provider}`)
      }
      return { applied, skipped: 0, skippedReasons: [], undoLabel: label }
    },
  }
}
