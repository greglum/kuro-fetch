import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type FormEvent,
} from 'react'
import { api } from '../api'
import { countLabel, DAY_LABELS, formatLocalIso, goalHueColor, nextDayKey, parseIsoLocal, todayDayKey } from '../domain'
import type { Block, BlockKind, CloseDayPlan, DayKey, WeekView } from '../types'
import { InlineMarkdown } from './InlineMarkdown'
import { formatMinutes, plainTextFromMarkdown } from './markdown'

export interface TodayViewProps {
  week: WeekView
  todayWeekStart: string
  onToggleTodo: (id: string) => void
  onAddBlock: (dayKey: DayKey, kind: BlockKind, textMd: string) => void
  onSetBlockMinutes: (id: string, minutes: number | null) => void
  onMoveBlock: (id: string, targetDay: DayKey, beforeBlockId: string | null) => void
  onOpenWeek: () => void
  onRefreshWeek: () => Promise<void>
  onNotice: (msg: string) => void
}

const QUICK_DURATIONS: Array<[string, number]> = [['15m', 15], ['30m', 30], ['1h', 60], ['2h', 120]]

function fmtTimer(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds))
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  const r = s % 60
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`
  return `${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`
}

export function TodayView({
  week,
  todayWeekStart,
  onToggleTodo,
  onAddBlock,
  onSetBlockMinutes,
  onMoveBlock,
  onOpenWeek,
  onRefreshWeek,
  onNotice,
}: TodayViewProps) {
  const [todayIso, setTodayIso] = useState(() => formatLocalIso(new Date()))
  useEffect(() => {
    const syncDate = () => setTodayIso(formatLocalIso(new Date()))
    const onVis = () => { if (document.visibilityState === 'visible') syncDate() }
    window.addEventListener('focus', syncDate)
    document.addEventListener('visibilitychange', onVis)
    const timer = window.setInterval(syncDate, 60_000)
    return () => {
      window.removeEventListener('focus', syncDate)
      document.removeEventListener('visibilitychange', onVis)
      window.clearInterval(timer)
    }
  }, [])
  const todayDate = useMemo(() => parseIsoLocal(todayIso), [todayIso])
  const todayKey = todayDayKey(todayDate)
  const nextKey: DayKey = todayKey === 'weekend' ? 'notes' : nextDayKey(todayKey)
  const bucket = week.days.find((d) => d.dayKey === todayKey)
  const blocks = useMemo(() => bucket?.blocks ?? [], [bucket])
  const events = useMemo(() => blocks.filter((b) => b.kind === 'event'), [blocks])
  const todos = useMemo(() => blocks.filter((b) => b.kind === 'todo'), [blocks])
  const notes = useMemo(() => blocks.filter((b) => b.kind === 'text'), [blocks])
  const openTodos = useMemo(() => todos.filter((b) => !b.done), [todos])
  const goalMap = useMemo(() => new Map(week.goals.map((g) => [g.id, g])), [week.goals])

  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [draft, setDraft] = useState('')
  const [closePlan, setClosePlan] = useState<CloseDayPlan | null>(null)
  const [timerRunning, setTimerRunning] = useState(false)
  const [timerSeconds, setTimerSeconds] = useState(25 * 60)
  const addInputRef = useRef<HTMLInputElement>(null)
  const rowFocusRefs = useRef<Record<string, HTMLButtonElement | null>>({})

  const selectedTask = useMemo(
    () => todos.find((t) => t.id === selectedId) ?? openTodos[0] ?? todos[0] ?? null,
    [todos, openTodos, selectedId],
  )
  const prevTaskRef = useRef<{ id: string | null; minutes: number | null }>({ id: null, minutes: null })

  useEffect(() => {
    const nextId = selectedTask?.id ?? null
    const nextMinutes = selectedTask?.minutes ?? null
    if (prevTaskRef.current.id !== nextId || prevTaskRef.current.minutes !== nextMinutes) {
      prevTaskRef.current = { id: nextId, minutes: nextMinutes }
      setTimerRunning(false)
      setTimerSeconds((nextMinutes ?? 25) * 60)
    }
  }, [selectedTask?.id, selectedTask?.minutes])

  useEffect(() => {
    if (!timerRunning) return
    const id = window.setInterval(() => {
      setTimerSeconds((prev) => (prev <= 1 ? 0 : prev - 1))
    }, 1000)
    return () => window.clearInterval(id)
  }, [timerRunning])

  useEffect(() => {
    if (!timerRunning || timerSeconds > 0) return
    setTimerRunning(false)
    onNotice('Focus session complete')
  }, [timerRunning, timerSeconds, onNotice])

  const toggleTimer = useCallback(() => {
    if (!selectedTask) return
    if (!timerRunning && timerSeconds === 0) {
      setTimerSeconds((selectedTask.minutes ?? 25) * 60)
    }
    setTimerRunning((v) => !v)
  }, [selectedTask, timerRunning, timerSeconds])

  const bumpTask = useCallback(
    (task: Block) => {
      onMoveBlock(task.id, nextKey, null)
      onNotice(`Moved to ${DAY_LABELS[nextKey]}`)
    },
    [onMoveBlock, nextKey, onNotice],
  )

  const todayMismatch = Boolean(todayWeekStart && week.startDate !== todayWeekStart)

  useEffect(() => {
    if (todayMismatch) return
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey || document.querySelector('dialog[open]')) return
      const el = document.activeElement as HTMLElement | null
      if (el && (['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName) || el.isContentEditable)) return
      const k = e.key.toLowerCase()
      const step = (dir: -1 | 1) => {
        if (todos.length === 0) return
        e.preventDefault()
        const base = selectedTask ? todos.findIndex((t) => t.id === selectedTask.id) : dir > 0 ? -1 : 0
        const next = todos[(base + dir + todos.length) % todos.length]
        setSelectedId(next.id)
        rowFocusRefs.current[next.id]?.focus()
      }
      if (k === 'j' || e.key === 'ArrowDown') step(1)
      else if (k === 'k' || e.key === 'ArrowUp') step(-1)
      else if (k === 'x' && selectedTask) {
        e.preventDefault()
        onToggleTodo(selectedTask.id)
      } else if (k === 'f' && selectedTask) {
        e.preventDefault()
        toggleTimer()
      } else if (k === 't' && selectedTask) {
        e.preventDefault()
        bumpTask(selectedTask)
      } else if (k === 'a') {
        e.preventDefault()
        addInputRef.current?.focus()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [todayMismatch, todos, selectedTask, onToggleTodo, toggleTimer, bumpTask])

  if (todayMismatch) {
    return <div className="loading">Loading today…</div>
  }

  const fullDate = todayDate.toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric' })

  const capMins = week.settings.dayHours * 60
  const planned = bucket?.plannedMinutes ?? 0
  const meetingMins = events.reduce((s, b) => s + (b.minutes ?? 0), 0)
  const taskMins = Math.max(0, planned - meetingMins)
  const overloaded = todayKey !== 'weekend' && planned > capMins
  const meetPct = Math.min(100, Math.round((meetingMins / Math.max(capMins, 1)) * 100))
  const taskPct = Math.min(100 - meetPct, Math.round((taskMins / Math.max(capMins, 1)) * 100))

  const handleAdd = (e: FormEvent) => {
    e.preventDefault()
    const clean = draft.trim()
    if (!clean) return
    onAddBlock(todayKey, 'todo', clean)
    setDraft('')
  }

  const runClosePreview = async () => {
    try {
      setClosePlan(await api.closeDay(week.startDate, todayKey, nextKey, null))
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    }
  }

  const confirmClose = async () => {
    if (!closePlan) return
    try {
      const res = await api.closeDay(week.startDate, todayKey, nextKey, closePlan.openBlockIds)
      setClosePlan(null)
      await onRefreshWeek()
      onNotice(`Moved ${countLabel(res.openBlockIds.length, 'open task')} to ${DAY_LABELS[nextKey]}`)
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    }
  }

  return (
    <section className="today-view" aria-label="Today Execution View">
      <header className="week-head">
        <div>
          <h1 className="week-title">Today <span className="eyebrow">· {fullDate}</span></h1>
          {week.intention && (
            <div className="objective-callout">
              <div className="objective-input">{week.intention}</div>
            </div>
          )}
        </div>
        <div className="week-tools">
          <div className="week-cap-strip">
            <span className="week-meta">
              {openTodos.length} open · {todos.length - openTodos.length} done
              {planned > 0 && (
                <span className={overloaded ? 'over' : ''}>
                  {' · '}
                  {formatMinutes(planned)} / {formatMinutes(capMins)}
                </span>
              )}
            </span>
            <div
              className={`week-cap-track ${overloaded ? 'over' : ''}`.trim()}
              role="img"
              aria-label={`Today capacity: meetings ${formatMinutes(meetingMins)}, tasks ${formatMinutes(taskMins)}, target ${formatMinutes(capMins)}`}
            >
              {meetPct > 0 && <div className="day-cap-seg meetings" style={{ width: `${meetPct}%` }} />}
              {taskPct > 0 && <div className="day-cap-seg tasks" style={{ width: `${taskPct}%` }} />}
            </div>
          </div>
          <div className="tool-row">
            <button type="button" className="ghost-btn" onClick={onOpenWeek}>
              Open Week Grid
            </button>
            <button type="button" className="ghost-btn" disabled={openTodos.length === 0} onClick={() => void runClosePreview()}>
              Move open tasks to {DAY_LABELS[nextKey]}
            </button>
          </div>
        </div>
      </header>

      {closePlan && (
        <div className="today-focus-bar" role="region" aria-label="Close day confirmation">
          <span className="meta-text">
            {closePlan.openBlockIds.length === 0
              ? 'No open tasks left today.'
              : `Carry ${countLabel(closePlan.openBlockIds.length, 'open task')} to ${DAY_LABELS[nextKey]}: ${closePlan.openTitles.join(', ')}`}
          </span>
          <div className="tool-row">
            {closePlan.openBlockIds.length > 0 && (
              <button type="button" className="ghost-btn active-chip" onClick={() => void confirmClose()}>
                Confirm Move
              </button>
            )}
            <button type="button" className="ghost-btn" onClick={() => setClosePlan(null)}>
              Cancel
            </button>
          </div>
        </div>
      )}

      <div className="today-focus-bar" role="region" aria-label="Focus session timer">
        <div className="tool-row">
          <strong>{selectedTask ? plainTextFromMarkdown(selectedTask.textMd) : 'Select a task below'}</strong>
        </div>
        <div className="tool-row">
          <span className="focus-clock" aria-live="off">{fmtTimer(timerSeconds)}</span>
          <button type="button" className="ghost-btn active-chip" disabled={!selectedTask} onClick={toggleTimer}>
            {timerRunning ? 'Pause' : 'Start Focus'}
          </button>
          <button
            type="button"
            className="ghost-btn"
            disabled={!selectedTask}
            onClick={() => {
              setTimerRunning(false)
              setTimerSeconds((selectedTask?.minutes ?? 25) * 60)
            }}
          >
            Reset
          </button>
          {selectedTask && !selectedTask.done && (
            <button
              type="button"
              className="ghost-btn"
              onClick={() => {
                setTimerRunning(false)
                onToggleTodo(selectedTask.id)
              }}
            >
              Complete Task
            </button>
          )}
        </div>
      </div>

      <div className="today-grid">
        <div className="day-card" style={{ minHeight: 'auto', gap: 10 }}>
          <div className="day-head-top">
            <span className="day-name">Today’s Tasks</span>
            <span className="kbd-legend">j/k select · x done · f focus · t bump · a add</span>
          </div>
          <ul className="block-list">
            {todos.map((task) => {
              const goal = task.goalId ? goalMap.get(task.goalId) : undefined
              const selected = selectedTask?.id === task.id
              return (
                <li
                  key={task.id}
                  className={`block-row today-task-row ${task.done ? 'done' : ''} ${selected ? 'selected' : ''}`.trim()}
                  onClick={() => setSelectedId(task.id)}
                  onFocus={() => setSelectedId(task.id)}
                >
                  <button
                    type="button"
                    role="checkbox"
                    className={`check ${task.done ? 'checked' : ''}`}
                    aria-checked={task.done}
                    aria-label={`Done: ${plainTextFromMarkdown(task.textMd)}`}
                    onClick={(e) => {
                      e.stopPropagation()
                      onToggleTodo(task.id)
                    }}
                  >
                    {task.done && (
                      <svg width="10" height="10" viewBox="0 0 12 12" fill="none" aria-hidden="true">
                        <path
                          d="M2.2 6.3L4.8 8.9L9.8 3.3"
                          stroke="currentColor"
                          strokeWidth="1.8"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                        />
                      </svg>
                    )}
                  </button>
                  <div className="row-body">
                    <div className="row-text"><InlineMarkdown textMd={task.textMd} /></div>
                    <div className="row-meta">
                      <button
                        ref={(el) => {
                          rowFocusRefs.current[task.id] = el
                        }}
                        type="button"
                        className="duration-pill"
                        aria-pressed={selected}
                        onClick={(e) => {
                          e.stopPropagation()
                          setSelectedId(task.id)
                        }}
                      >
                        {selected ? 'Focusing' : 'Focus'}
                      </button>
                      {task.minutes != null && task.minutes > 0 && <span className="meta-text">{formatMinutes(task.minutes)}</span>}
                      {goal && (
                        <span className="goal-chip" style={{ '--goal-hue': goalHueColor(goal.hue) } as CSSProperties}>
                          {goal.name}
                        </span>
                      )}
                      {!task.done && selected && (
                        <span className="duration-pills">
                          {QUICK_DURATIONS.map(([label, mins]) => (
                            <button
                              key={label}
                              type="button"
                              className="duration-pill"
                              onClick={(e) => {
                                e.stopPropagation()
                                onSetBlockMinutes(task.id, mins)
                              }}
                            >
                              {label}
                            </button>
                          ))}
                        </span>
                      )}
                    </div>
                  </div>
                  {!task.done && (
                    <button
                      type="button"
                      className="ghost-btn"
                      onClick={(e) => {
                        e.stopPropagation()
                        bumpTask(task)
                      }}
                    >
                      Bump to {DAY_LABELS[nextKey]}
                    </button>
                  )}
                </li>
              )
            })}
            {todos.length === 0 && <li className="palette-empty">No tasks scheduled for today yet.</li>}
          </ul>
          <form className="add-form" onSubmit={handleAdd}>
            <input
              ref={addInputRef}
              className="add-input"
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              placeholder="+ Add task to Today (e.g. 45m)…"
              aria-label="Add task to Today"
            />
          </form>
        </div>

        <div className="day-card" style={{ minHeight: 'auto', gap: 10 }}>
          <div className="day-head-top">
            <span className="day-name">Schedule &amp; Notes</span>
            <span className="meta-text">{countLabel(events.length, 'meeting')}</span>
          </div>
          {events.length > 0 ? (
            <ul className="block-list schedule-list">
              {events.map((ev) => (
                <li key={ev.id} className="block-row event">
                  <span className="row-marker" aria-hidden="true">•</span>
                  <div className="row-body">
                    <div className="row-text"><InlineMarkdown textMd={ev.textMd} /></div>
                    {ev.minutes != null && ev.minutes > 0 && <div className="row-meta"><span className="meta-text">{formatMinutes(ev.minutes)}</span></div>}
                  </div>
                </li>
              ))}
            </ul>
          ) : (
            <div className="palette-empty">No meetings on today’s schedule.</div>
          )}
          {notes.length > 0 && (
            <>
              <div className="day-subhead">Notes</div>
              <ul className="block-list">
                {notes.map((n) => (
                  <li key={n.id} className="block-row">
                    <span className="row-marker" aria-hidden="true">·</span>
                    <div className="row-body"><div className="row-text"><InlineMarkdown textMd={n.textMd} /></div></div>
                  </li>
                ))}
              </ul>
            </>
          )}
        </div>
      </div>
    </section>
  )
}
