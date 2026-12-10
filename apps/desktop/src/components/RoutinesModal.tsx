import { useCallback, useEffect, useMemo, useState, type CSSProperties, type FormEvent } from 'react'
import { api } from '../api'
import { countLabel, DAY_SHORT_LABELS, SCHEDULE_DAY_KEYS, goalHueColor } from '../domain'
import type { DayKey, Goal, Routine } from '../types'
import { InlineMarkdown } from './InlineMarkdown'
import { formatMinutes, plainTextFromMarkdown } from './markdown'
import { ModalDialog } from './ModalDialog'

interface RoutinesModalProps {
  open: boolean
  weekStart: string
  goals: Goal[]
  onClose: () => void
  onChanged: () => Promise<void>
  onNotice: (msg: string) => void
}

const ROUTINE_DAYS = SCHEDULE_DAY_KEYS

export function RoutinesModal({
  open,
  weekStart,
  goals,
  onClose,
  onChanged,
  onNotice,
}: RoutinesModalProps) {
  const [routines, setRoutines] = useState<Routine[]>([])
  const [text, setText] = useState('')
  const [days, setDays] = useState<DayKey[]>(['mon', 'wed', 'fri'])
  const [minutesRaw, setMinutesRaw] = useState('')
  const [goalId, setGoalId] = useState('')
  const [busy, setBusy] = useState(false)

  const loadRoutines = useCallback(async () => {
    try {
      const list = await api.listRoutines()
      setRoutines(list)
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    }
  }, [onNotice])

  useEffect(() => {
    if (open) void loadRoutines()
  }, [open, loadRoutines])

  const toggleDay = (day: DayKey) => {
    setDays((prev) => (prev.includes(day) ? prev.filter((d) => d !== day) : [...prev, day]))
  }

  const handleAdd = async (e: FormEvent) => {
    e.preventDefault()
    const clean = text.trim()
    if (!clean || days.length === 0) return
    const parsed = minutesRaw.trim() ? Math.max(1, Number(minutesRaw)) : null
    const minutes = parsed !== null && Number.isFinite(parsed) ? parsed : null
    setBusy(true)
    try {
      await api.addRoutine({ textMd: clean, days, minutes, goalId: goalId || null })
      setText('')
      setMinutesRaw('')
      await loadRoutines()
      await onChanged()
      onNotice('Added recurring routine')
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    } finally {
      setBusy(false)
    }
  }

  const handleDelete = async (routineId: string) => {
    setBusy(true)
    try {
      await api.deleteRoutine(routineId)
      await loadRoutines()
      await onChanged()
      onNotice('Removed routine')
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    } finally {
      setBusy(false)
    }
  }

  const handleApplyToWeek = async () => {
    setBusy(true)
    try {
      const count = await api.seedWeekRoutines(weekStart)
      await onChanged()
      onNotice(
        count > 0
          ? `Applied ${countLabel(count, 'routine item')} to week ${weekStart}`
          : `No new routine items needed for week ${weekStart}`,
      )
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    } finally {
      setBusy(false)
    }
  }

  const goalById = useMemo(() => new Map(goals.map((g) => [g.id, g])), [goals])

  return (
    <ModalDialog
      open={open}
      title="Routines"
      onClose={onClose}
      footer={
        <>
          <button
            type="button"
            className="ghost-btn active-chip"
            disabled={busy || routines.length === 0}
            onClick={() => void handleApplyToWeek()}
          >
            Apply to week
          </button>
          <button type="button" className="ghost-btn" onClick={onClose}>
            Done
          </button>
        </>
      }
    >
      <form className="goal-form" onSubmit={(e) => void handleAdd(e)}>
        <input
          className="row-input"
          autoFocus
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="New routine (e.g. Inbox zero 15m)…"
          aria-label="New routine title"
        />
        <div className="tool-row" role="group" aria-label="Routine days">
          {ROUTINE_DAYS.map((key) => {
            const active = days.includes(key)
            return (
              <button
                key={key}
                type="button"
                className={`ghost-btn ${active ? 'active-chip' : ''}`.trim()}
                aria-pressed={active}
                onClick={() => toggleDay(key)}
              >
                {DAY_SHORT_LABELS[key]}
              </button>
            )
          })}
        </div>
        <div className="tool-row">
          <input
            type="number"
            min="1"
            className="row-input"
            style={{ width: 92 }}
            value={minutesRaw}
            onChange={(e) => setMinutesRaw(e.target.value)}
            placeholder="Min"
            aria-label="Routine minutes"
          />
          <select
            aria-label="Routine goal"
            className="row-input field-grow"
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
          <button type="submit" className="ghost-btn" disabled={busy || days.length === 0}>
            Add routine
          </button>
        </div>
      </form>

      <ul className="goal-list">
        {routines.map((r) => {
          const goal = r.goalId ? goalById.get(r.goalId) : undefined
          const hue = goal ? goalHueColor(goal.hue) : undefined
          return (
            <li key={r.id} className="goal-item">
              <div className="row-body-flex">
                <div>
                  <InlineMarkdown textMd={r.textMd} />
                </div>
                <div className="row-meta">
                  <span className="meta-text">{r.days.map((day) => DAY_SHORT_LABELS[day]).join(', ')}</span>
                  {r.minutes !== null && (
                    <span className="meta-text">{formatMinutes(r.minutes)}</span>
                  )}
                  {goal && hue && (
                    <span className="goal-chip" style={{ '--goal-hue': hue } as CSSProperties}>
                      {goal.name}
                    </span>
                  )}
                </div>
              </div>
              <button
                type="button"
                className="icon-btn danger"
                aria-label={`Delete routine ${plainTextFromMarkdown(r.textMd)}`}
                disabled={busy}
                onClick={() => void handleDelete(r.id)}
              >
                ×
              </button>
            </li>
          )
        })}
        {routines.length === 0 && (
          <li className="palette-empty">No recurring routines configured yet.</li>
        )}
      </ul>
    </ModalDialog>
  )
}
