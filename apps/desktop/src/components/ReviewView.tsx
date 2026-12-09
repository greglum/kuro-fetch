import { useCallback, useEffect, useState, type CSSProperties } from 'react'
import { api } from '../api'
import { addLocalDays, countLabel, DAY_KEYS, DAY_LABELS, goalHueColor, nextDayKey, parseIsoLocal, todayDayKey } from '../domain'
import type { CloseDayPlan, DayKey, GoalBalanceRow, StaleItem, WeekView } from '../types'
import { InlineMarkdown } from './InlineMarkdown'
import { KuroPup } from './KuroPup'
import { formatMinutes } from './markdown'

const WEEKDAY_OFFSETS: Partial<Record<DayKey, number>> = {
  mon: 0,
  tue: 1,
  wed: 2,
  thu: 3,
  fri: 4,
}

function formatStaleDate(weekStart: string, dayKey: DayKey): string {
  const monday = parseIsoLocal(weekStart)
  const offset = WEEKDAY_OFFSETS[dayKey]
  if (offset !== undefined) {
    const dayDate = addLocalDays(monday, offset).toLocaleDateString(undefined, {
      month: 'short',
      day: 'numeric',
    })
    return `${dayDate} · ${DAY_LABELS[dayKey]}`
  }
  const weekDate = monday.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })
  return `Week of ${weekDate} · ${DAY_LABELS[dayKey]}`
}

export interface ReviewViewProps {
  week: WeekView
  onRefreshWeek: () => Promise<void>
  onNotice: (msg: string) => void
  onExportReview: () => void
  onSendToBacklog: (blockId: string) => Promise<void>
  onMoveToToday: (blockId: string) => Promise<void>
}

export function ReviewView({
  week,
  onRefreshWeek,
  onNotice,
  onExportReview,
  onSendToBacklog,
  onMoveToToday,
}: ReviewViewProps) {
  const [balance, setBalance] = useState<GoalBalanceRow[]>([])
  const [staleItems, setStaleItems] = useState<StaleItem[]>([])
  const [digest, setDigest] = useState('')
  const [fromDay, setFromDay] = useState<DayKey>(() => todayDayKey())
  const [toDay, setToDay] = useState<DayKey>(() => nextDayKey(todayDayKey()))
  const [closePlan, setClosePlan] = useState<CloseDayPlan | null>(null)
  const [busy, setBusy] = useState(false)
  // A preview belongs to one week and one day pair; anything else must be previewed again.
  const planMatches =
    closePlan !== null &&
    closePlan.weekStart === week.startDate &&
    closePlan.fromDay === fromDay &&
    closePlan.toDay === toDay

  useEffect(() => setClosePlan(null), [week.startDate])

  const loadReviewData = useCallback(async () => {
    try {
      const [b, s, d] = await Promise.all([
        api.goalBalance(week.startDate),
        api.getStaleItems(2),
        api.mineWeekDigest(week.startDate),
      ])
      setBalance(b)
      setStaleItems(s)
      setDigest(d)
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    }
  }, [week.startDate, onNotice])

  useEffect(() => {
    void loadReviewData()
  }, [loadReviewData, week.dataVersion, week.totalDone, week.totalOpen, week.totalPlannedMinutes])

  const totalTasks = week.totalDone + week.totalOpen
  const completionPct = totalTasks > 0 ? Math.round((week.totalDone / totalTasks) * 100) : 0
  const totalBalanceMinutes = balance.reduce((sum, r) => sum + r.doneMinutes + r.openMinutes, 0)
  const monday = parseIsoLocal(week.startDate)
  const sunday = addLocalDays(monday, 6)
  const range = `${monday.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })} – ${sunday.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })}`

  const runCloseDay = async (confirmed: boolean) => {
    if (fromDay === toDay) {
      onNotice('Choose two different days to close a day.')
      return
    }
    setBusy(true)
    try {
      const previewed = confirmed && planMatches ? closePlan.openBlockIds : null
      if (confirmed && previewed === null) {
        onNotice('Preview the move first so you can see what will change.')
        return
      }
      const plan = await api.closeDay(week.startDate, fromDay, toDay, previewed)
      if (!confirmed) {
        setClosePlan(plan)
      } else {
        setClosePlan(null)
        await onRefreshWeek()
        await loadReviewData()
        onNotice(
          plan.openBlockIds.length > 0
            ? `Moved ${countLabel(plan.openBlockIds.length, 'open item')} from ${DAY_LABELS[fromDay]} to ${DAY_LABELS[toDay]}`
            : `No open items to move from ${DAY_LABELS[fromDay]}`,
        )
      }
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    } finally {
      setBusy(false)
    }
  }

  const handleCopyDigest = async () => {
    try {
      await navigator.clipboard.writeText(digest)
      onNotice('Copied weekly ship log to clipboard')
    } catch (err) {
      onNotice(err instanceof Error ? err.message : 'Unable to copy ship log')
    }
  }

  return (
    <section className="backlog-view" aria-label="Weekly Review">
      <header className="week-head">
        <div>
          <h1 className="week-title">Weekly Review</h1>
          <div className="eyebrow">{range}</div>
        </div>
      </header>

      <div className="review-summary">
        <span><strong>{week.totalDone}/{totalTasks}</strong> tasks done</span>
        <progress aria-label="Task completion" value={completionPct} max={100} />
        <span>{formatMinutes(week.totalPlannedMinutes)} planned / {formatMinutes(week.weekCapacityMinutes)} capacity</span>
      </div>

      <div className="day-card" style={{ minHeight: 'auto', gap: 10 }}>
        <div className="day-head" style={{ marginBottom: 0 }}>
          <span className="day-name">Stale Items (2+ carries)</span>
          <span className="meta-text">{countLabel(staleItems.length, 'item')}</span>
        </div>
        <ul className="archive-list">
          {staleItems.map((item) => (
            <li key={item.blockId} className="archive-row">
              <div>
                <div>
                  <InlineMarkdown textMd={item.textMd} />
                </div>
                <div className="row-meta">
                  <span className="meta-pill carry">Carried {item.carries}×</span>
                  <span className="meta-text">
                    {formatStaleDate(item.weekStart, item.dayKey)}
                  </span>
                  {item.minutes !== null && <span className="meta-text">{formatMinutes(item.minutes)}</span>}
                </div>
              </div>
              <div className="tool-row">
                <button type="button" className="ghost-btn" onClick={() => void onMoveToToday(item.blockId).then(loadReviewData)}>
                  Move to Today
                </button>
                <button type="button" className="ghost-btn" onClick={() => void onSendToBacklog(item.blockId).then(loadReviewData)}>
                  Send to Backlog
                </button>
              </div>
            </li>
          ))}
          {staleItems.length === 0 && (
            <li className="palette-empty kf-empty-pup">
              <KuroPup mood="resting" width={44} />
              <span>No stale carried items.</span>
            </li>
          )}
        </ul>
      </div>

      <div className="day-card" style={{ minHeight: 'auto', gap: 10 }}>
        <div className="day-head" style={{ marginBottom: 0 }}>
          <span className="day-name">Close Day</span>
          <span className="meta-text">Carry open tasks forward</span>
        </div>
        <div className="tool-row">
          <label className="meta-text">
            From{' '}
            <select aria-label="Close from day" className="row-input" style={{ width: 'auto', marginLeft: 4 }} value={fromDay} onChange={(e) => { setFromDay(e.target.value as DayKey); setClosePlan(null) }}>
              {DAY_KEYS.map((k) => <option key={k} value={k}>{DAY_LABELS[k]}</option>)}
            </select>
          </label>
          <label className="meta-text">
            To{' '}
            <select aria-label="Move open items to day" className="row-input" style={{ width: 'auto', marginLeft: 4 }} value={toDay} onChange={(e) => { setToDay(e.target.value as DayKey); setClosePlan(null) }}>
              {DAY_KEYS.map((k) => <option key={k} value={k}>{DAY_LABELS[k]}</option>)}
            </select>
          </label>
          <button type="button" className="ghost-btn" disabled={busy || fromDay === toDay} onClick={() => void runCloseDay(false)}>
            Preview
          </button>
          <button type="button" className="ghost-btn active-chip" disabled={busy || fromDay === toDay || !planMatches || closePlan.openBlockIds.length === 0} onClick={() => void runCloseDay(true)}>
            Confirm Move
          </button>
        </div>
        {closePlan && (
          <div className="palette-meta">
            {closePlan.openBlockIds.length === 0
              ? `No open tasks in ${DAY_LABELS[closePlan.fromDay]}.`
              : `Will move ${countLabel(closePlan.openBlockIds.length, 'open task')} from ${DAY_LABELS[closePlan.fromDay]} to ${DAY_LABELS[closePlan.toDay]}: ${closePlan.openTitles.join(', ')}`}
          </div>
        )}
      </div>

      <div className="day-card" style={{ minHeight: 'auto', gap: 10 }}>
        <div className="day-head" style={{ marginBottom: 0 }}>
          <span className="day-name">Goal Balance</span>
          <span className="meta-text">{formatMinutes(totalBalanceMinutes)} allocated</span>
        </div>
        {totalBalanceMinutes > 0 && (
          <div className="balance-bar" role="img" aria-label="Time allocation across goals">
            {balance.filter((r) => r.doneMinutes + r.openMinutes > 0).map((row) => {
              const mins = row.doneMinutes + row.openMinutes
              const pct = Math.max(2, Math.round((mins / totalBalanceMinutes) * 100))
              const hue = goalHueColor(row.hue)
              return (
                <div
                  key={row.goalId}
                  className="balance-segment"
                  title={`${row.goalName}: ${formatMinutes(mins)}`}
                  style={{ '--goal-hue': hue, width: `${pct}%` } as CSSProperties}
                />
              )
            })}
          </div>
        )}
        <ul className="archive-list">
          {balance.map((row) => {
            const totalMins = row.doneMinutes + row.openMinutes
            const hue = goalHueColor(row.hue)
            return (
              <li key={row.goalId} className="goal-item">
                <span className="goal-dot" style={{ background: hue }} />
                <span>{row.goalName}</span>
                {totalMins === 0 && <span className="meta-pill carry">Neglected</span>}
                <span className="meta-text">
                  {formatMinutes(row.doneMinutes)} done · {formatMinutes(row.openMinutes)} open ({row.doneCount}/{row.doneCount + row.openCount})
                </span>
              </li>
            )
          })}
          {balance.length === 0 && <li className="palette-empty">No active goals tracked.</li>}
        </ul>
      </div>

      <div className="day-card" style={{ minHeight: 'auto', gap: 10 }}>
        <div className="day-head" style={{ marginBottom: 0 }}>
          <span className="day-name">Weekly Ship Log</span>
          <div className="tool-row">
            <button type="button" className="ghost-btn" onClick={() => void handleCopyDigest()}>Copy</button>
            <button type="button" className="ghost-btn" onClick={onExportReview}>Export (.md)</button>
          </div>
        </div>
        <textarea readOnly aria-label="Weekly ship log markdown" className="row-input" rows={7} value={digest} />
      </div>
    </section>
  )
}
