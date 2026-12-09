import { addDaysIso } from './domain'
import type { WorkbackParams, WorkbackPlan } from './types'

// Browser-fixture stand-in for the core workback planner: dayHours per day, weekends and holidays off.
function isWorkingDay(iso: string, holidays: string[]): boolean {
  const [y, m, d] = iso.split('-').map(Number)
  const wd = new Date(Date.UTC(y, (m || 1) - 1, d || 1)).getUTCDay()
  return wd !== 0 && wd !== 6 && !holidays.includes(iso)
}

export function planWorkbackFixture(params: WorkbackParams, today: string, dayHours: number): WorkbackPlan {
  const forward = params.mode === 'forward'
  const dir = forward ? 1 : -1
  const holidays = params.holidayDates ?? []
  const nextWork = (iso: string) => {
    let cur = iso
    do cur = addDaysIso(cur, dir)
    while (!isWorkingDay(cur, holidays))
    return cur
  }
  let cursor = isWorkingDay(params.anchorDate, holidays) ? params.anchorDate : nextWork(params.anchorDate)
  const placed = (forward ? params.tasks : [...params.tasks].reverse()).map((t) => {
    const days = Math.max(1, Math.ceil(t.estimateHours / dayHours))
    let end = cursor
    let start = cursor
    for (let i = 1; i < days; i++) {
      cursor = nextWork(cursor)
      if (forward) end = cursor
      else start = cursor
    }
    cursor = nextWork(cursor)
    return {
      id: t.id,
      name: t.name,
      startDate: start,
      endDate: end,
      estimateHours: t.estimateHours,
      workingDaysUsed: days,
      late: !forward && start < today,
      dependsOn: t.dependsOn,
    }
  })
  const scheduled = forward ? placed : placed.reverse()
  const finishDate =
    scheduled.length === 0
      ? params.anchorDate
      : forward
        ? scheduled[scheduled.length - 1].endDate
        : scheduled[0].startDate
  return {
    anchorDate: params.anchorDate,
    mode: params.mode,
    finishDate,
    tasks: scheduled,
    lateTasks: scheduled.filter((t) => t.late).map((t) => t.id),
  }
}
