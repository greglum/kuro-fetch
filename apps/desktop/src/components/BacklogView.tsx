import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type FormEvent } from 'react'
import { api } from '../api'
import { countLabel, goalHueColor, todayDayKey } from '../domain'
import type { Block, DayKey, Goal } from '../types'
import { InlineMarkdown } from './InlineMarkdown'
import { KuroPup } from './KuroPup'
import { formatMinutes, plainTextFromMarkdown } from './markdown'

interface BacklogViewProps {
  weekStart: string
  dataVersion: number
  goals: Goal[]
  onRefreshWeek: () => Promise<void>
  onNotice: (msg: string) => void
}

export function BacklogView({ weekStart, dataVersion, goals, onRefreshWeek, onNotice }: BacklogViewProps) {
  const [items, setItems] = useState<Block[]>([])
  const [text, setText] = useState('')
  const [minutesRaw, setMinutesRaw] = useState('')
  const [goalId, setGoalId] = useState('')
  const [loading, setLoading] = useState(true)
  const loadSeqRef = useRef(0)

  const loadBacklog = useCallback(async () => {
    const seq = ++loadSeqRef.current
    try {
      const list = await api.listIcebox()
      if (seq === loadSeqRef.current) setItems(list)
    } catch (err) {
      if (seq === loadSeqRef.current) onNotice(err instanceof Error ? err.message : String(err))
    } finally {
      if (seq === loadSeqRef.current) setLoading(false)
    }
  }, [onNotice])

  useEffect(() => {
    void loadBacklog()
  }, [loadBacklog, dataVersion])

  const refreshAfterMutation = async (successMsg: string) => {
    await loadBacklog()
    try {
      await onRefreshWeek()
      onNotice(successMsg)
    } catch (refreshErr) {
      const detail = refreshErr instanceof Error ? refreshErr.message : String(refreshErr)
      onNotice(`${successMsg}; week refresh failed: ${detail}`)
    }
  }

  const handleAdd = async (e: FormEvent) => {
    e.preventDefault()
    const clean = text.trim()
    if (!clean) return
    const parsedMinutes = minutesRaw.trim() ? Math.max(1, Number(minutesRaw)) : null
    const mins = parsedMinutes !== null && Number.isFinite(parsedMinutes) ? parsedMinutes : null
    try {
      await api.addIceboxItem(clean, mins, goalId || null)
      setText('')
      setMinutesRaw('')
      await refreshAfterMutation('Added item to Backlog')
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    }
  }

  const handleSchedule = async (blockId: string, dayKey: DayKey, label: string, useCurrentWeek = false) => {
    try {
      const targetStart = useCurrentWeek ? await api.getCurrentWeekStart() : weekStart
      await api.moveBlockToWeek(blockId, targetStart, dayKey)
      await refreshAfterMutation(`Scheduled item to ${label}`)
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    }
  }

  const handleDelete = async (blockId: string) => {
    try {
      await api.deleteBlock(blockId)
      await refreshAfterMutation('Deleted backlog item')
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    }
  }

  const goalById = useMemo(() => new Map(goals.map((g) => [g.id, g])), [goals])

  return (
    <section className="backlog-view" aria-label="Backlog">
      <header className="week-head">
        <div>
          <h1 className="week-title">Backlog</h1>
        </div>
        <div className="week-meta">{countLabel(items.length, 'parked item')}</div>
      </header>

      <div className="day-card section-card">
        <form className="tool-row" onSubmit={(e) => void handleAdd(e)}>
          <input
            className="row-input field-grow"
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder="Park an idea or upcoming task…"
            aria-label="New backlog item"
          />
          <input
            type="number"
            min="1"
            className="row-input input-compact"
            value={minutesRaw}
            onChange={(e) => setMinutesRaw(e.target.value)}
            placeholder="Min"
            aria-label="Estimated minutes"
          />
          <select
            aria-label="Goal for backlog item"
            className="row-input input-auto"
            value={goalId}
            onChange={(e) => setGoalId(e.target.value)}
          >
            <option value="">No goal</option>
            {goals.map((g) => (
              <option key={g.id} value={g.id}>
                {g.name}
              </option>
            ))}
          </select>
          <button type="submit" className="ghost-btn">
            Add to Backlog
          </button>
        </form>
      </div>

      {loading ? (
        <div className="loading">Loading backlog…</div>
      ) : (
        <ul className="archive-list">
          {items.map((item) => {
            const goal = item.goalId ? goalById.get(item.goalId) : undefined
            const hue = goal ? goalHueColor(goal.hue) : undefined
            return (
              <li key={item.id} className="archive-row">
                <div>
                  <div>
                    <InlineMarkdown textMd={item.textMd} />
                  </div>
                  <div className="row-meta">
                    {item.minutes !== null && (
                      <span className="meta-text">{formatMinutes(item.minutes)}</span>
                    )}
                    {goal && hue && (
                      <span
                        className="goal-chip"
                        style={{ '--goal-hue': hue } as CSSProperties}
                      >
                        {goal.name}
                      </span>
                    )}
                  </div>
                </div>
                <div className="tool-row">
                  <button
                    type="button"
                    className="ghost-btn"
                    onClick={() => void handleSchedule(item.id, 'notes', 'Notes')}
                  >
                    Schedule to Notes
                  </button>
                  <button
                    type="button"
                    className="ghost-btn active-chip"
                    onClick={() => void handleSchedule(item.id, todayDayKey(), 'Today', true)}
                  >
                    Schedule to Today
                  </button>
                  <button
                    type="button"
                    className="icon-btn danger"
                    aria-label={`Delete ${plainTextFromMarkdown(item.textMd)}`}
                    onClick={() => void handleDelete(item.id)}
                  >
                    ×
                  </button>
                </div>
              </li>
            )
          })}
          {items.length === 0 && (
            <li className="palette-empty kf-empty-pup">
              <KuroPup mood="resting" width={52} />
              <span>Backlog is empty. Park tasks here for future weeks.</span>
            </li>
          )}
        </ul>
      )}
    </section>
  )
}
