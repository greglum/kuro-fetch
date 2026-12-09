import { describe, expect, it } from 'vitest'
import { parseQuickCapture } from './captureParser'
import type { Goal } from './types'

const GOALS: Goal[] = [
  { id: 'g-core', name: 'Core Reliability', hue: 0, archived: false, updatedAt: '' },
  { id: 'g-ux', name: 'Design Craft', hue: 1, archived: false, updatedAt: '' },
]

describe('parseQuickCapture', () => {
  it('rolls tomorrow on Sunday into Monday of next week and matches #goal + duration', () => {
    const parsed = parseQuickCapture(
      'Ship SQLite WAL benchmark #core tomorrow 45m',
      '2026-12-07',
      'tue',
      GOALS,
      '2026-12-13',
    )
    expect(parsed).toEqual({
      weekStart: '2026-12-14',
      dayKey: 'mon',
      kind: 'todo',
      textMd: 'Ship SQLite WAL benchmark',
      minutes: 45,
      goalId: 'g-core',
      goalName: 'Core Reliability',
    })
  })

  it('parses event prefix, next weekday, and preserves numeric #123 tags and mid-sentence weekdays', () => {
    const ev = parseQuickCapture(
      '@ next fri Design critique #123 #design 1h30',
      '2026-12-07',
      'mon',
      GOALS,
      '2026-12-08',
    )
    expect(ev).toEqual({
      weekStart: '2026-12-14',
      dayKey: 'fri',
      kind: 'event',
      textMd: 'Design critique #123',
      minutes: 90,
      goalId: 'g-ux',
      goalName: 'Design Craft',
    })

    const mid = parseQuickCapture(
      'Prepare Friday demo slides 30m',
      '2026-12-07',
      'tue',
      GOALS,
      '2026-12-08',
    )
    expect(mid.dayKey).toBe('tue')
    expect(mid.textMd).toBe('Prepare Friday demo slides')
    expect(mid.minutes).toBe(30)

    const goalThenDay = parseQuickCapture('Review Friday #core', '2026-12-07', 'tue', GOALS, '2026-12-08')
    expect(goalThenDay).toMatchObject({ dayKey: 'fri', textMd: 'Review', goalId: 'g-core' })

    const bareNext = parseQuickCapture('next fri', '2026-12-07', 'tue', GOALS, '2026-12-08')
    expect(bareNext).toMatchObject({ weekStart: '2026-12-07', dayKey: 'tue', textMd: 'next fri' })

    const nextWknd = parseQuickCapture('next weekend Hike', '2026-12-07', 'tue', GOALS, '2026-12-08')
    expect(nextWknd).toMatchObject({ weekStart: '2026-12-14', dayKey: 'weekend', textMd: 'Hike' })

    const nextNotes = parseQuickCapture('next notes Hike', '2026-12-07', 'tue', GOALS, '2026-12-08')
    expect(nextNotes).toMatchObject({ weekStart: '2026-12-07', dayKey: 'tue', textMd: 'next notes Hike' })
  })
})
