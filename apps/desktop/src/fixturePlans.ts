import { dayKeyForIso, mondayOfIso } from './captureParser'
import { addDaysIso } from './domain'
import { planWorkbackFixture } from './fixtureWorkback'
import type {
  Block,
  DayKey,
  SavedWorkbackPlan,
  SavedWorkbackStep,
  SaveWorkbackPlanInput,
  SchedulePlanResult,
} from './types'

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
    const weekStart = mondayOfIso(sched.startDate)
    const dayKey = dayKeyForIso(sched.startDate)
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
