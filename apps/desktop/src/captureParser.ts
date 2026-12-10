import { addDaysIso, formatLocalIso, todayDayKey } from './domain'
import type { BlockKind, DayKey, Goal, ParsedCapture } from './types'

const DAY_ALIASES: Record<string, DayKey> = {
  mon: 'mon',
  monday: 'mon',
  tue: 'tue',
  tuesday: 'tue',
  wed: 'wed',
  wednesday: 'wed',
  thu: 'thu',
  thursday: 'thu',
  fri: 'fri',
  friday: 'fri',
  weekend: 'weekend',
  sat: 'weekend',
  saturday: 'weekend',
  sun: 'weekend',
  sunday: 'weekend',
  notes: 'notes',
  inbox: 'notes',
}

export function mondayOfIso(iso: string): string {
  const [y, m, d] = iso.split('-').map(Number)
  const dt = new Date(Date.UTC(y || 1970, (m || 1) - 1, d || 1))
  const shift = (dt.getUTCDay() + 6) % 7
  return addDaysIso(iso, -shift)
}

export function dayKeyForIso(iso: string): DayKey {
  const [y, m, d] = iso.split('-').map(Number)
  const wd = new Date(Date.UTC(y || 1970, (m || 1) - 1, d || 1)).getUTCDay()
  if (wd === 1) return 'mon'
  if (wd === 2) return 'tue'
  if (wd === 3) return 'wed'
  if (wd === 4) return 'thu'
  if (wd === 5) return 'fri'
  return 'weekend'
}

export function extractTrailingDuration(raw: string): { textMd: string; minutes: number | null } {
  const trimmed = raw.trim()
  const idx = trimmed.search(/\s+\S+$/)
  if (idx < 0) return { textMd: trimmed, minutes: null }
  const head = trimmed.slice(0, idx).trimEnd()
  const tail = trimmed.slice(idx).trim().toLowerCase()
  const hm = /^(\d+(?:\.\d+)?)h(?:(\d+)m?)?$/.exec(tail)
  const mm = /^(\d+)m$/.exec(tail)
  const mins = hm ? Math.round(Number(hm[1]) * 60) + (hm[2] ? Number(hm[2]) : 0) : mm ? Number(mm[1]) : 0
  if (head && mins >= 1 && mins <= 1440) return { textMd: head, minutes: mins }
  return { textMd: trimmed, minutes: null }
}

function resolveDayToken(
  token: string,
  refMonday: string,
  todayIso: string,
  isNext: boolean,
): { weekStart: string; dayKey: DayKey } | null {
  const lower = token.toLowerCase()
  if (!isNext && lower === 'today') {
    return { weekStart: mondayOfIso(todayIso), dayKey: dayKeyForIso(todayIso) }
  }
  if (!isNext && (lower === 'tomorrow' || lower === 'tmr')) {
    const tmr = addDaysIso(todayIso, 1)
    return { weekStart: mondayOfIso(tmr), dayKey: dayKeyForIso(tmr) }
  }
  const dayKey = DAY_ALIASES[lower]
  if (!dayKey || (isNext && dayKey === 'notes')) return null
  const weekStart = isNext ? addDaysIso(refMonday, 7) : refMonday
  return { weekStart, dayKey }
}

function stripLeadingDay(
  text: string,
  refMonday: string,
  todayIso: string,
): { rest: string; resolved: { weekStart: string; dayKey: DayKey } | null } {
  const parts = text.trim().split(/\s+/)
  if (parts.length < 2) return { rest: text.trim(), resolved: null }
  if (parts[0].toLowerCase() === 'next' && parts.length >= 3) {
    const nextHit = resolveDayToken(parts[1], refMonday, todayIso, true)
    if (nextHit) return { rest: parts.slice(2).join(' '), resolved: nextHit }
  }
  const hit = resolveDayToken(parts[0], refMonday, todayIso, false)
  if (hit) return { rest: parts.slice(1).join(' '), resolved: hit }
  return { rest: text.trim(), resolved: null }
}

function stripTrailingDay(
  text: string,
  refMonday: string,
  todayIso: string,
): { rest: string; resolved: { weekStart: string; dayKey: DayKey } | null } {
  const parts = text.trim().split(/\s+/)
  if (parts.length < 2) return { rest: text.trim(), resolved: null }
  if (parts.length >= 3 && parts[parts.length - 2].toLowerCase() === 'next') {
    const nextHit = resolveDayToken(parts[parts.length - 1], refMonday, todayIso, true)
    if (nextHit) return { rest: parts.slice(0, -2).join(' '), resolved: nextHit }
  }
  if (parts.length === 2 && parts[0].toLowerCase() === 'next') {
    return { rest: text.trim(), resolved: null }
  }
  const hit = resolveDayToken(parts[parts.length - 1], refMonday, todayIso, false)
  if (hit) return { rest: parts.slice(0, -1).join(' '), resolved: hit }
  return { rest: text.trim(), resolved: null }
}

function matchGoalTag(tagBody: string, goals: Goal[]): Goal | null {
  const needle = tagBody.toLowerCase().replace(/[^a-z0-9]/g, '')
  if (!needle || /^\d+$/.test(tagBody)) return null
  const exact = goals.find(
    (g) => !g.archived && g.name.toLowerCase().replace(/[^a-z0-9]/g, '') === needle,
  )
  if (exact) return exact
  const prefix = goals.filter(
    (g) => !g.archived && g.name.toLowerCase().replace(/[^a-z0-9]/g, '').startsWith(needle),
  )
  return prefix.length === 1 ? prefix[0] : null
}

export function parseQuickCapture(
  raw: string,
  referenceWeekStart: string,
  defaultDay: DayKey = todayDayKey(),
  goals: Goal[] = [],
  todayIso: string = formatLocalIso(new Date()),
): ParsedCapture {
  const refMonday = mondayOfIso(referenceWeekStart || mondayOfIso(todayIso))
  let work = raw.trim()
  let kind: BlockKind = 'todo'

  if (/^(?:@\s+|event:\s*)/i.test(work)) {
    kind = 'event'
    work = work.replace(/^(?:@\s+|event:\s*)/i, '').trim()
  } else if (/^(?:·\s+|note:\s*)/i.test(work)) {
    kind = 'text'
    work = work.replace(/^(?:·\s+|note:\s*)/i, '').trim()
  } else if (/^(?:-\s+|\[\]\s+)/.test(work)) {
    kind = 'todo'
    work = work.replace(/^(?:-\s+|\[\]\s+)/, '').trim()
  }

  let weekStart = refMonday
  let dayKey: DayKey = defaultDay
  let minutes: number | null = null

  const lead = stripLeadingDay(work, refMonday, todayIso)
  if (lead.resolved) {
    weekStart = lead.resolved.weekStart
    dayKey = lead.resolved.dayKey
    work = lead.rest
  }

  let matchedGoal: Goal | null = null
  const keptWords: string[] = []
  for (const token of work.split(/\s+/).filter(Boolean)) {
    if (token.startsWith('#') && token.length > 1 && !matchedGoal) {
      const candidate = matchGoalTag(token.slice(1), goals)
      if (candidate) {
        matchedGoal = candidate
        continue
      }
    }
    keptWords.push(token)
  }
  work = keptWords.join(' ').trim()

  const dur1 = extractTrailingDuration(work)
  if (dur1.minutes !== null) {
    minutes = dur1.minutes
    work = dur1.textMd
  }

  if (!lead.resolved) {
    const trail = stripTrailingDay(work, refMonday, todayIso)
    if (trail.resolved) {
      weekStart = trail.resolved.weekStart
      dayKey = trail.resolved.dayKey
      work = trail.rest
      if (minutes === null) {
        const dur2 = extractTrailingDuration(work)
        if (dur2.minutes !== null) {
          minutes = dur2.minutes
          work = dur2.textMd
        }
      }
    }
  }

  return {
    weekStart,
    dayKey,
    kind,
    textMd: work,
    minutes,
    goalId: matchedGoal?.id ?? null,
    goalName: matchedGoal?.name ?? null,
  }
}
