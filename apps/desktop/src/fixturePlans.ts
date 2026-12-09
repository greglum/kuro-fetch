import { addDaysIso } from './domain'
import { planWorkbackFixture } from './fixtureWorkback'
import type {
  ActivityEntry,
  Block,
  DayKey,
  SavedWorkbackPlan,
  SavedWorkbackStep,
  SaveWorkbackPlanInput,
  SchedulePlanResult,
} from './types'

export type BlockSnapshotMap = Record<string, Block | null>

export interface FixtureActivityRecord extends ActivityEntry {
  beforeById: BlockSnapshotMap
  afterById: BlockSnapshotMap
}

function blocksEqual(a: Block | null, b: Block | null): boolean {
  if (!a && !b) return true
  if (!a || !b) return false
  return (
    a.weekId === b.weekId &&
    a.dayKey === b.dayKey &&
    a.kind === b.kind &&
    a.textMd === b.textMd &&
    a.done === b.done &&
    a.minutes === b.minutes &&
    a.carries === b.carries &&
    a.goalId === b.goalId &&
    a.sortKey === b.sortKey
  )
}

export function diffBlockSnapshots(
  beforeBlocks: Block[],
  afterBlocks: Block[],
): { beforeById: BlockSnapshotMap; afterById: BlockSnapshotMap } {
  const beforeMap = new Map(beforeBlocks.map((b) => [b.id, b]))
  const afterMap = new Map(afterBlocks.map((b) => [b.id, b]))
  const beforeById: BlockSnapshotMap = {}
  const afterById: BlockSnapshotMap = {}
  for (const id of new Set([...beforeMap.keys(), ...afterMap.keys()])) {
    const b = beforeMap.get(id) ?? null
    const a = afterMap.get(id) ?? null
    if (!blocksEqual(b, a)) {
      beforeById[id] = b ? structuredClone(b) : null
      afterById[id] = a ? structuredClone(a) : null
    }
  }
  return { beforeById, afterById }
}

export function blocksMatchSnapshot(blocks: Block[], expected: BlockSnapshotMap): boolean {
  const byId = new Map(blocks.map((b) => [b.id, b]))
  for (const [id, target] of Object.entries(expected)) {
    if (!blocksEqual(byId.get(id) ?? null, target)) return false
  }
  return true
}

export function applyBlockSnapshots(blocks: Block[], target: BlockSnapshotMap): void {
  for (const [id, snap] of Object.entries(target)) {
    const idx = blocks.findIndex((b) => b.id === id)
    if (idx >= 0) blocks.splice(idx, 1)
    if (snap) blocks.push(structuredClone(snap))
  }
}

export function hasLaterAppliedTouch(
  log: FixtureActivityRecord[],
  seq: number,
  afterById: BlockSnapshotMap,
): boolean {
  const ids = Object.keys(afterById)
  return ids.length > 0 && log.some((e) => e.seq > seq && !e.undone && ids.some((id) => id in e.afterById))
}

export function maxActiveActivitySeq(log: FixtureActivityRecord[]): number {
  return log.reduce((max, e) => (!e.undone ? Math.max(max, e.seq) : max), 0)
}

function weekdayForIso(iso: string): DayKey {
  const [y, m, d] = iso.split('-').map(Number)
  const wd = new Date(Date.UTC(y || 1970, (m || 1) - 1, d || 1)).getUTCDay()
  if (wd === 1) return 'mon'
  if (wd === 2) return 'tue'
  if (wd === 3) return 'wed'
  if (wd === 4) return 'thu'
  if (wd === 5) return 'fri'
  return 'weekend'
}

function mondayForIso(iso: string): string {
  const [y, m, d] = iso.split('-').map(Number)
  const dt = new Date(Date.UTC(y || 1970, (m || 1) - 1, d || 1))
  return addDaysIso(iso, -((dt.getUTCDay() + 6) % 7))
}

export function createInitialPlans(thisMonday: string): SavedWorkbackPlan[] {
  return [
    {
      id: 'wb-release',
      name: 'Kuro Fetch v0.2 Launch',
      anchorDate: addDaysIso(thisMonday, 11),
      mode: 'workback',
      holidayDates: [],
      updatedAt: '2026-12-07T09:00:00Z',
      steps: [
        {
          id: 'ws-1',
          stepKey: 'spec',
          name: 'Migration v3 & Core API',
          estimateHours: 4,
          dependsOn: [],
          linkedBlockId: 'b-2',
          linkedWeekStart: thisMonday,
          linkedDayKey: 'mon',
          linkedDone: true,
        },
        {
          id: 'ws-2',
          stepKey: 'core',
          name: 'Workback persistence & MCP tools',
          estimateHours: 8,
          dependsOn: ['spec'],
          linkedBlockId: 'b-7',
          linkedWeekStart: thisMonday,
          linkedDayKey: 'wed',
          linkedDone: false,
        },
        {
          id: 'ws-3',
          stepKey: 'ui',
          name: 'Today cockpit & Activity UI',
          estimateHours: 6,
          dependsOn: ['core'],
          linkedBlockId: null,
          linkedWeekStart: null,
          linkedDayKey: null,
          linkedDone: false,
        },
        {
          id: 'ws-4',
          stepKey: 'qa',
          name: 'Release bundle & hygiene check',
          estimateHours: 4,
          dependsOn: ['ui'],
          linkedBlockId: null,
          linkedWeekStart: null,
          linkedDayKey: null,
          linkedDone: false,
        },
      ],
    },
  ]
}

export function createInitialActivity(blocks: Block[]): FixtureActivityRecord[] {
  const b3 = blocks.find((b) => b.id === 'b-3')
  const b2 = blocks.find((b) => b.id === 'b-2')
  return [
    {
      seq: 3,
      actor: 'mcp:codex',
      label: 'Add item',
      summary: b3?.textMd ?? 'Benchmark 10k block `search_blocks` latency',
      blockCount: 1,
      undone: false,
      reversible: true,
      createdAt: '2026-12-07T09:14:00Z',
      beforeById: b3 ? { [b3.id]: null } : {},
      afterById: b3 ? { [b3.id]: structuredClone(b3) } : {},
    },
    {
      seq: 2,
      actor: 'mcp',
      label: 'Edit text',
      summary: 'Draft superseded API wrapper boundary note',
      blockCount: 1,
      undone: true,
      reversible: false,
      createdAt: '2026-12-07T09:10:00Z',
      beforeById: {},
      afterById: {},
    },
    {
      seq: 1,
      actor: 'desktop',
      label: 'Complete item',
      summary: b2?.textMd ?? 'Ship **SQLite WAL** undo log & FTS5 sync',
      blockCount: 1,
      undone: false,
      reversible: false,
      createdAt: '2026-12-07T09:05:00Z',
      beforeById: b2 ? { [b2.id]: { ...structuredClone(b2), done: false } } : {},
      afterById: b2 ? { [b2.id]: { ...structuredClone(b2), textMd: `${b2.textMd} (initial)` } } : {},
    },
  ]
}

export function hydratePlan(plan: SavedWorkbackPlan, blocks: Block[]): SavedWorkbackPlan {
  const activeById = new Map(blocks.map((b) => [b.id, b]))
  return {
    ...plan,
    steps: plan.steps.map((s) => {
      const blk = s.linkedBlockId ? activeById.get(s.linkedBlockId) : undefined
      return {
        ...s,
        linkedBlockId: blk ? blk.id : null,
        linkedWeekStart: blk ? (blk.weekId === 'wm-icebox' ? 'backlog' : blk.weekId.replace(/^wk-/, '')) : null,
        linkedDayKey: blk ? blk.dayKey : null,
        linkedDone: blk ? blk.done : false,
      }
    }),
  }
}

export function upsertPlan(
  plans: SavedWorkbackPlan[],
  blocks: Block[],
  input: SaveWorkbackPlanInput,
  nextId: (prefix: string) => string,
  nowIso: string,
): SavedWorkbackPlan {
  const existing = input.id ? plans.find((p) => p.id === input.id) : undefined
  if (input.id && !existing) throw new Error(`workback plan ${input.id} not found`)
  if (existing && (!input.expectedUpdatedAt || input.expectedUpdatedAt !== existing.updatedAt)) {
    throw new Error('workback plan changed elsewhere; reload before saving')
  }
  const prevByKey = new Map(existing?.steps.map((s) => [s.stepKey, s]) ?? [])
  const steps: SavedWorkbackStep[] = input.steps.map((t) => {
    const prev = prevByKey.get(t.id)
    return {
      id: prev?.id ?? nextId('ws'),
      stepKey: t.id,
      name: t.name.trim(),
      estimateHours: Math.max(0, Math.round(t.estimateHours)),
      dependsOn: [...t.dependsOn],
      linkedBlockId: prev?.linkedBlockId ?? null,
      linkedWeekStart: prev?.linkedWeekStart ?? null,
      linkedDayKey: prev?.linkedDayKey ?? null,
      linkedDone: prev?.linkedDone ?? false,
    }
  })
  const plan: SavedWorkbackPlan = {
    id: existing?.id ?? nextId('wb'),
    name: input.name.trim(),
    anchorDate: input.anchorDate,
    mode: input.mode,
    holidayDates: [...input.holidayDates],
    steps,
    updatedAt: nowIso,
  }
  if (existing) {
    const idx = plans.findIndex((p) => p.id === existing.id)
    plans[idx] = plan
  } else {
    plans.unshift(plan)
  }
  return hydratePlan(plan, blocks)
}

export function schedulePlanFixture(
  plan: SavedWorkbackPlan,
  blocks: Block[],
  today: string,
  dayHours: number,
  insertBlock: (weekId: string, dayKey: DayKey, textMd: string, minutes: number | null) => Block,
): SchedulePlanResult {
  const computed = planWorkbackFixture(
    {
      tasks: plan.steps.map((s) => ({
        id: s.stepKey,
        name: s.name,
        estimateHours: s.estimateHours,
        dependsOn: s.dependsOn,
      })),
      anchorDate: plan.anchorDate,
      mode: plan.mode,
      holidayDates: plan.holidayDates,
    },
    today,
    dayHours,
  )
  const activeIds = new Set(blocks.map((b) => b.id))
  const byKey = new Map(computed.tasks.map((t) => [t.id, t]))
  const createdBlockIds: string[] = []
  let skipped = 0

  for (const step of plan.steps) {
    if (step.linkedBlockId && activeIds.has(step.linkedBlockId)) {
      skipped += 1
      continue
    }
    const sched = byKey.get(step.stepKey)
    if (!sched) continue
    const weekStart = mondayForIso(sched.startDate)
    const dayKey = weekdayForIso(sched.startDate)
    const mins = step.estimateHours === 0 ? null : Math.min(1440, Math.max(15, step.estimateHours * 60))
    const created = insertBlock(`wk-${weekStart}`, dayKey, step.name, mins)
    step.linkedBlockId = created.id
    createdBlockIds.push(created.id)
  }

  return {
    plan: hydratePlan(plan, blocks),
    computed,
    createdBlockIds,
    skippedAlreadyScheduled: skipped,
  }
}
