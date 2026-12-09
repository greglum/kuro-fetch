import { extractTrailingDuration, parseQuickCapture } from './captureParser'
import { addDaysIso, countLabel, DAY_KEYS, formatLocalIso } from './domain'
import {
  applyBlockSnapshots,
  blocksMatchSnapshot,
  createInitialActivity,
  createInitialPlans,
  diffBlockSnapshots,
  hasLaterAppliedTouch,
  hydratePlan,
  maxActiveActivitySeq,
  schedulePlanFixture,
  upsertPlan,
  type FixtureActivityRecord,
} from './fixturePlans'
import { createFixtureAi } from './fixtureAi'
import { createInitialState } from './fixtureSeed'
import { planWorkbackFixture } from './fixtureWorkback'
import type {
  ActivityEntry,
  AddBlockInput,
  AddRoutineInput,
  ArchiveWeekSummary,
  Block,
  BlockKind,
  CloseDayPlan,
  DayBucket,
  DayKey,
  Goal,
  GoalBalanceRow,
  ParsedCapture,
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
  WorkbackParams,
  WorkbackPlan,
} from './types'

const ICEBOX = 'wm-icebox'

const state = createInitialState()
const workbackPlans: SavedWorkbackPlan[] = createInitialPlans(state.thisMonday)
const activityLog: FixtureActivityRecord[] = createInitialActivity(state.blocks)
let idSeq = 100
let seqCounter = 3

const nextId = (prefix: string) => `${prefix}-${++idSeq}`
const now = () => new Date().toISOString()
const weekIdOf = (weekStart: string) => `wk-${weekStart}`
const weekStartOf = (b: Block) => (b.weekId === ICEBOX ? 'icebox' : b.weekId.replace(/^wk-/, ''))
const sumMinutes = (items: Block[]) => items.reduce((s, b) => s + (b.minutes ?? 0), 0)
const todoCounts = (items: Block[]) => ({
  doneCount: items.filter((b) => b.kind === 'todo' && b.done).length,
  openCount: items.filter((b) => b.kind === 'todo' && !b.done).length,
})
const blocksIn = (weekId: string, dayKey: DayKey) =>
  state.blocks.filter((b) => b.weekId === weekId && b.dayKey === dayKey)
const bySortKey = (a: Block, b: Block) => a.sortKey.localeCompare(b.sortKey)

function recordActivity(
  label: string,
  summary: string,
  beforeBlocks: Block[],
  blockCount = 1,
  actor = 'desktop',
) {
  for (let i = activityLog.length - 1; i >= 0; i--) {
    if (activityLog[i].undone) activityLog.splice(i, 1)
  }
  const { beforeById, afterById } = diffBlockSnapshots(beforeBlocks, state.blocks)
  activityLog.unshift({
    seq: ++seqCounter,
    actor,
    label,
    summary,
    blockCount,
    undone: false,
    reversible: true,
    createdAt: now(),
    beforeById,
    afterById,
  })
  if (activityLog.length > 50) activityLog.pop()
}

function getBlock(blockId: string): Block {
  const b = state.blocks.find((x) => x.id === blockId)
  if (!b) throw new Error(`block ${blockId} not found`)
  return b
}

function editBlock(blockId: string, label: string, apply: (b: Block) => void): Block {
  const b = getBlock(blockId)
  const before = structuredClone(state.blocks)
  apply(b)
  recordActivity(label, b.textMd, before)
  return { ...b }
}

function buildWeekView(weekStart: string): WeekView {
  const wid = weekIdOf(weekStart)
  const days: DayBucket[] = DAY_KEYS.map((dayKey) => {
    const blocks = blocksIn(wid, dayKey).sort(bySortKey)
    const { doneCount, openCount } = todoCounts(blocks)
    return { dayKey, blocks, plannedMinutes: sumMinutes(blocks), openTodos: openCount, doneTodos: doneCount }
  })
  const weekdays = days.filter((d) => d.dayKey !== 'weekend' && d.dayKey !== 'notes')
  return {
    id: wid,
    startDate: weekStart,
    intention: state.intentions[weekStart] ?? '',
    days,
    goals: state.goals.filter((g) => !g.archived),
    settings: { ...state.settings },
    totalOpen: days.reduce((s, d) => s + d.openTodos, 0),
    totalDone: days.reduce((s, d) => s + d.doneTodos, 0),
    totalPlannedMinutes: weekdays.reduce((s, d) => s + d.plannedMinutes, 0),
    weekCapacityMinutes: state.settings.dayHours * 60 * 5,
    dataVersion: 1,
  }
}

function nextSortKey(weekId: string, dayKey: DayKey): string {
  const max = blocksIn(weekId, dayKey)
    .map((x) => x.sortKey)
    .sort()
    .pop()
  return max ? `${max}m` : 'n'
}

function insertBlock(
  id: string,
  weekId: string,
  dayKey: DayKey,
  kind: BlockKind,
  textMd: string,
  minutes: number | null,
  goalId: string | null,
): Block {
  const parsed = minutes === null ? extractTrailingDuration(textMd) : { textMd: textMd.trim(), minutes }
  const finalText = parsed.textMd || textMd.trim()
  const block: Block = {
    id,
    weekId,
    dayKey,
    kind,
    textMd: finalText,
    done: false,
    minutes: minutes ?? parsed.minutes,
    carries: 0,
    goalId,
    sortKey: nextSortKey(weekId, dayKey),
    updatedAt: now(),
  }
  state.blocks.push(block)
  return block
}

export const fixtureApi = {
  getCurrentWeekStart: async () => state.thisMonday,
  shiftWeekStart: async (weekStart: string, deltaWeeks: number) => addDaysIso(weekStart, deltaWeeks * 7),
  getWeek: async (weekStart: string) => buildWeekView(weekStart),

  setIntention: async (weekStart: string, intention: string) => {
    state.intentions[weekStart] = intention.trim()
    return state.intentions[weekStart]
  },

  addBlock: async (input: AddBlockInput): Promise<Block> => {
    const before = structuredClone(state.blocks)
    const created = insertBlock(
      nextId('b-fix'),
      weekIdOf(input.weekStart),
      input.dayKey,
      input.kind,
      input.textMd,
      input.minutes,
      input.goalId,
    )
    recordActivity('Add item', created.textMd, before)
    return created
  },

  updateBlockText: async (blockId: string, textMd: string): Promise<Block> =>
    editBlock(blockId, 'Edit text', (b) => {
      const parsed = extractTrailingDuration(textMd)
      b.textMd = parsed.textMd || textMd.trim()
      if (parsed.minutes !== null) b.minutes = parsed.minutes
    }),

  toggleTodo: async (blockId: string): Promise<Block> =>
    editBlock(blockId, getBlock(blockId).done ? 'Reopen item' : 'Complete item', (b) => {
      b.done = !b.done
    }),

  moveBlock: async (blockId: string, targetDay: DayKey, beforeBlockId: string | null = null): Promise<Block> =>
    editBlock(blockId, 'Move item', (b) => {
      b.dayKey = targetDay
      const siblings = blocksIn(b.weekId, targetDay).filter((x) => x.id !== b.id).sort(bySortKey)
      const idx = beforeBlockId ? siblings.findIndex((x) => x.id === beforeBlockId) : -1
      if (idx < 0) {
        b.sortKey = nextSortKey(b.weekId, targetDay)
        return
      }
      siblings.splice(idx, 0, b)
      siblings.forEach((item, i) => {
        item.sortKey = `k${String(i + 1).padStart(4, '0')}`
      })
    }),

  setBlockGoal: async (blockId: string, goalId: string | null): Promise<Block> =>
    editBlock(blockId, 'Assign goal', (b) => {
      b.goalId = goalId
    }),

  setBlockMinutes: async (blockId: string, minutes: number | null): Promise<Block> =>
    editBlock(blockId, 'Set duration', (b) => {
      b.minutes = minutes
    }),

  deleteBlock: async (blockId: string): Promise<void> => {
    const target = state.blocks.find((x) => x.id === blockId)
    const before = structuredClone(state.blocks)
    const idx = state.blocks.findIndex((x) => x.id === blockId)
    if (idx >= 0) {
      state.blocks.splice(idx, 1)
      recordActivity('Delete item', target?.textMd ?? blockId, before)
    }
  },

  createGoal: async (name: string, hue: number): Promise<Goal> => {
    const g: Goal = { id: nextId('g'), name: name.trim(), hue, archived: false, updatedAt: now() }
    state.goals.push(g)
    return g
  },

  archiveGoal: async (goalId: string): Promise<void> => {
    const g = state.goals.find((x) => x.id === goalId)
    if (g) g.archived = true
  },

  updateSettings: async (patch: SettingsPatch): Promise<Settings> => {
    Object.assign(state.settings, patch)
    return { ...state.settings }
  },

  triggerRollover: async (targetWeekStart: string): Promise<RolloverSummary> => ({
    fromWeekStart: addDaysIso(targetWeekStart, -7),
    toWeekStart: targetWeekStart,
    carriedCount: 0,
    skippedExisting: 0,
  }),

  searchBlocks: async (query: string, limit = 20): Promise<SearchHit[]> => {
    const q = query.trim().toLowerCase()
    if (!q) return []
    return state.blocks
      .filter((b) => b.textMd.toLowerCase().includes(q))
      .slice(0, limit)
      .map((b) => ({
        blockId: b.id,
        weekStart: weekStartOf(b),
        dayKey: b.dayKey,
        kind: b.kind,
        textMd: b.textMd,
        done: b.done,
        goalId: b.goalId,
      }))
  },

  undoLast: async (): Promise<string | null> => {
    const idx = activityLog.findIndex((a) => !a.undone)
    if (idx < 0) return null
    const entry = activityLog[idx]
    if (!blocksMatchSnapshot(state.blocks, entry.afterById)) {
      activityLog.splice(idx, 1)
      throw new Error(`'${entry.label}' changed elsewhere since then, so it was skipped`)
    }
    applyBlockSnapshots(state.blocks, entry.beforeById)
    entry.undone = true
    return entry.label
  },

  redoLast: async (): Promise<string | null> => {
    const floor = maxActiveActivitySeq(activityLog)
    const revIdx = [...activityLog].reverse().findIndex((a) => a.undone && a.seq > floor)
    if (revIdx < 0) return null
    const idx = activityLog.length - 1 - revIdx
    const entry = activityLog[idx]
    if (!blocksMatchSnapshot(state.blocks, entry.beforeById)) {
      activityLog.splice(idx, 1)
      throw new Error(`'${entry.label}' changed elsewhere since then, so it was skipped`)
    }
    applyBlockSnapshots(state.blocks, entry.afterById)
    entry.undone = false
    return entry.label
  },

  getUndoStatus: async (): Promise<UndoStatus> => {
    const topUndo = activityLog.find((a) => !a.undone)
    const floor = maxActiveActivitySeq(activityLog)
    return {
      canUndo: Boolean(topUndo),
      canRedo: activityLog.some((a) => a.undone && a.seq > floor),
      lastLabel: topUndo?.label ?? null,
    }
  },

  listRoutines: async (): Promise<Routine[]> => [...state.routines],
  addRoutine: async (input: AddRoutineInput): Promise<Routine> => {
    const r: Routine = { id: nextId('rt'), textMd: input.textMd.trim(), days: input.days, minutes: input.minutes, goalId: input.goalId, updatedAt: now() }
    state.routines.push(r)
    return r
  },
  deleteRoutine: async (routineId: string): Promise<void> => {
    const idx = state.routines.findIndex((r) => r.id === routineId)
    if (idx >= 0) state.routines.splice(idx, 1)
  },
  seedWeekRoutines: async (_weekStart: string): Promise<number> => 0,

  listIcebox: async (): Promise<Block[]> => state.blocks.filter((b) => b.weekId === ICEBOX),
  addIceboxItem: async (textMd: string, minutes: number | null, goalId: string | null): Promise<Block> => {
    const before = structuredClone(state.blocks)
    const created = insertBlock(nextId('ice'), ICEBOX, 'notes', 'todo', textMd, minutes, goalId)
    recordActivity('Add to backlog', created.textMd, before)
    return created
  },
  moveBlockToWeek: async (blockId: string, targetWeekStart: string, targetDay: DayKey): Promise<Block> =>
    editBlock(blockId, 'Move across weeks', (b) => {
      const target = targetWeekStart.trim().toLowerCase()
      const toIcebox = target === 'icebox' || target === 'backlog' || target === '1970-01-05'
      b.weekId = toIcebox ? ICEBOX : weekIdOf(targetWeekStart)
      b.dayKey = toIcebox ? 'notes' : targetDay
    }),

  listArchivedWeeks: async (currentWeekStart: string): Promise<ArchiveWeekSummary[]> => {
    const weekMap = new Map<string, Block[]>()
    for (const b of state.blocks) {
      const ws = weekStartOf(b)
      if (b.weekId === ICEBOX || ws >= currentWeekStart) continue
      weekMap.set(ws, [...(weekMap.get(ws) ?? []), b])
    }
    return [...weekMap.entries()]
      .sort((a, b) => b[0].localeCompare(a[0]))
      .map(([startDate, items]) => ({
        weekId: weekIdOf(startDate),
        startDate,
        intention: state.intentions[startDate] ?? '',
        ...todoCounts(items),
        plannedMinutes: sumMinutes(items),
      }))
  },

  goalBalance: async (weekStart: string): Promise<GoalBalanceRow[]> => {
    const wid = weekIdOf(weekStart)
    return state.goals.filter((g) => !g.archived).map((g) => {
      const items = state.blocks.filter((b) => b.weekId === wid && b.goalId === g.id)
      return { goalId: g.id, goalName: g.name, hue: g.hue, doneMinutes: sumMinutes(items.filter((b) => b.done)), openMinutes: sumMinutes(items.filter((b) => !b.done)), ...todoCounts(items) }
    })
  },

  getStaleItems: async (minCarries = 2): Promise<StaleItem[]> =>
    state.blocks
      .filter((b) => b.weekId !== ICEBOX && b.kind === 'todo' && !b.done && b.carries >= minCarries)
      .sort((a, b) => b.carries - a.carries)
      .map((b) => ({ blockId: b.id, weekStart: weekStartOf(b), dayKey: b.dayKey, textMd: b.textMd, carries: b.carries, minutes: b.minutes, goalId: b.goalId })),

  closeDay: async (weekStart: string, fromDay: DayKey, toDay: DayKey, blockIds: string[] | null): Promise<CloseDayPlan> => {
    const confirmed = blockIds !== null
    const open = blocksIn(weekIdOf(weekStart), fromDay).filter((b) => b.kind === 'todo' && !b.done && (blockIds === null || blockIds.includes(b.id)))
    if (confirmed && open.length > 0) {
      const before = structuredClone(state.blocks)
      for (const b of open) b.dayKey = toDay
      recordActivity('Close day', countLabel(open.length, 'item'), before, open.length)
    }
    return { weekStart, fromDay, toDay, openBlockIds: open.map((b) => b.id), openTitles: open.map((b) => b.textMd), applied: confirmed }
  },

  mineWeekDigest: async (weekStart: string): Promise<string> => {
    const v = buildWeekView(weekStart)
    const obj = v.intention.trim() ? `\n**Objective:** ${v.intention.trim()}\n` : ''
    return `# Kuro Fetch Ship Log — ${v.startDate}\n${obj}\n- **Shipped:** ${countLabel(v.totalDone, 'task')}\n- **Still open:** ${countLabel(v.totalOpen, 'task')}\n`
  },

  planWorkback: async (params: WorkbackParams): Promise<WorkbackPlan> =>
    planWorkbackFixture(params, state.thisMonday, state.settings.dayHours),

  exportJsonSnapshot: async (): Promise<string> =>
    JSON.stringify({ schemaVersion: 3, settings: state.settings, goals: state.goals, routines: state.routines, workbackPlans, blocks: state.blocks }, null, 2),

  listWorkbackPlans: async (): Promise<SavedWorkbackPlan[]> => workbackPlans.map((p) => hydratePlan(p, state.blocks)),
  saveWorkbackPlan: async (input: SaveWorkbackPlanInput): Promise<SavedWorkbackPlan> =>
    upsertPlan(workbackPlans, state.blocks, input, nextId, now()),
  deleteWorkbackPlan: async (planId: string): Promise<void> => {
    const idx = workbackPlans.findIndex((p) => p.id === planId)
    if (idx >= 0) workbackPlans.splice(idx, 1)
  },
  scheduleWorkbackPlan: async (planId: string): Promise<SchedulePlanResult> => {
    const plan = workbackPlans.find((p) => p.id === planId)
    if (!plan) throw new Error(`workback plan ${planId} not found`)
    const before = structuredClone(state.blocks)
    const res = schedulePlanFixture(plan, state.blocks, state.thisMonday, state.settings.dayHours, (wid, dk, text, mins) =>
      insertBlock(nextId('b-wb'), wid, dk, 'todo', text, mins, null),
    )
    if (res.createdBlockIds.length > 0) {
      plan.updatedAt = now()
      res.plan.updatedAt = plan.updatedAt
      recordActivity('Schedule workback plan', `${plan.name} (${res.createdBlockIds.length})`, before, res.createdBlockIds.length)
    }
    return res
  },

  listActivity: async (limit = 40): Promise<ActivityEntry[]> =>
    activityLog.slice(0, limit).map(({ beforeById: _b, afterById, ...entry }) => ({
      ...entry,
      reversible:
        !entry.undone &&
        !hasLaterAppliedTouch(activityLog, entry.seq, afterById) &&
        blocksMatchSnapshot(state.blocks, afterById),
    })),
  undoActivityEntry: async (seq: number): Promise<string> => {
    const entry = activityLog.find((a) => a.seq === seq)
    if (!entry) throw new Error(`activity entry ${seq} not found`)
    if (entry.undone) throw new Error(`'${entry.label}' is already undone`)
    if (
      hasLaterAppliedTouch(activityLog, entry.seq, entry.afterById) ||
      !blocksMatchSnapshot(state.blocks, entry.afterById)
    ) {
      throw new Error(`Cannot undo '${entry.label}': one or more items changed since this activity`)
    }
    applyBlockSnapshots(state.blocks, entry.beforeById)
    entry.undone = true
    return entry.label
  },

  previewQuickCapture: async (raw: string, referenceWeekStart: string, defaultDay: DayKey): Promise<ParsedCapture> =>
    parseQuickCapture(raw, referenceWeekStart, defaultDay, state.goals, formatLocalIso(new Date())),
  quickCapture: async (raw: string, referenceWeekStart: string, defaultDay: DayKey): Promise<Block> => {
    const parsed = parseQuickCapture(raw, referenceWeekStart, defaultDay, state.goals, formatLocalIso(new Date()))
    if (!parsed.textMd) throw new Error('capture text cannot be empty')
    const before = structuredClone(state.blocks)
    const created = insertBlock(nextId('b-qc'), weekIdOf(parsed.weekStart), parsed.dayKey, parsed.kind, parsed.textMd, parsed.minutes, parsed.goalId)
    recordActivity('Add item', created.textMd, before)
    return created
  },
  ...createFixtureAi({
    blocks: state.blocks,
    goals: state.goals,
    iceboxWeekId: ICEBOX,
    weekIdOf,
    nextSortKey,
    insertBlock,
    nextId,
    recordActivity,
  }),
}
