import type { DayKey } from './types'

export const GOAL_HUES = [
  'var(--primary)',
  'var(--accent)',
  'var(--success)',
  'var(--warning)',
  'var(--goal-kelp)',
  'var(--input)',
] as const

export function goalHueColor(hue: number): string {
  return GOAL_HUES[Math.abs(hue) % GOAL_HUES.length]
}

export function countLabel(count: number, singular: string, plural = `${singular}s`): string {
  return `${count} ${count === 1 ? singular : plural}`
}

export const DAY_KEYS: DayKey[] = ['mon', 'tue', 'wed', 'thu', 'fri', 'weekend', 'notes']
export const SCHEDULE_DAY_KEYS: DayKey[] = ['mon', 'tue', 'wed', 'thu', 'fri', 'weekend']

export const DAY_LABELS: Record<DayKey, string> = {
  mon: 'Monday',
  tue: 'Tuesday',
  wed: 'Wednesday',
  thu: 'Thursday',
  fri: 'Friday',
  weekend: 'Weekend',
  notes: 'Notes',
}

export const DAY_CARD_LABELS: Record<DayKey, string> = {
  ...DAY_LABELS,
  notes: 'Notes & Carry-ins',
}

export const DAY_SHORT_LABELS: Record<DayKey, string> = {
  mon: 'Mon',
  tue: 'Tue',
  wed: 'Wed',
  thu: 'Thu',
  fri: 'Fri',
  weekend: 'Wknd',
  notes: 'Notes',
}

export function todayDayKey(d = new Date()): DayKey {
  const wd = d.getDay()
  if (wd === 1) return 'mon'
  if (wd === 2) return 'tue'
  if (wd === 3) return 'wed'
  if (wd === 4) return 'thu'
  if (wd === 5) return 'fri'
  return 'weekend'
}

export function nextDayKey(day: DayKey): DayKey {
  const idx = DAY_KEYS.indexOf(day)
  return DAY_KEYS[(idx + 1) % DAY_KEYS.length]
}

export function parseIsoLocal(iso: string): Date {
  const [y, m, d] = iso.split('-').map(Number)
  return new Date(y, (m || 1) - 1, d || 1)
}

export function addLocalDays(base: Date, offset: number): Date {
  const next = new Date(base)
  next.setDate(next.getDate() + offset)
  return next
}

export function formatLocalIso(d: Date): string {
  const y = d.getFullYear()
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

export function parseUtcMs(iso: string): number {
  const [y, m, d] = iso.split('-').map(Number)
  return Date.UTC(y || 1970, (m || 1) - 1, d || 1)
}

export function diffIsoDays(startIso: string, endIso: string): number {
  return Math.round((parseUtcMs(endIso) - parseUtcMs(startIso)) / 86_400_000)
}

export function addDaysIso(iso: string, days: number): string {
  const [y, m, d] = iso.split('-').map(Number)
  const dt = new Date(Date.UTC(y || 1970, (m || 1) - 1, (d || 1) + days))
  return dt.toISOString().slice(0, 10)
}

export function sameLocalDate(a: Date, b: Date): boolean {
  return (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  )
}
