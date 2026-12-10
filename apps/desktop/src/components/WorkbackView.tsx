import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react'
import { countLabel, diffIsoDays } from '../domain'
import { useWorkbackPlan } from '../hooks/useWorkbackPlan'
import type { WorkbackTaskInput } from '../types'
import { KuroPup } from './KuroPup'

interface WorkbackViewProps {
  weekStart: string
  dayHours: number
  dataVersion: number
  onOpenWeek: (weekStart: string) => void
  onOpenBacklog: () => void
  onRefreshWeek: () => Promise<void>
  onNotice: (msg: string) => void
}

function collectTransitiveDependents(taskId: string, tasks: WorkbackTaskInput[]): Set<string> {
  const dependentsById = new Map<string, string[]>()
  for (const t of tasks) {
    for (const dep of t.dependsOn) {
      const list = dependentsById.get(dep)
      if (list) list.push(t.id)
      else dependentsById.set(dep, [t.id])
    }
  }
  const blocked = new Set<string>([taskId])
  const queue = [taskId]
  while (queue.length > 0) {
    const cur = queue.shift()!
    for (const next of dependentsById.get(cur) ?? []) {
      if (!blocked.has(next)) {
        blocked.add(next)
        queue.push(next)
      }
    }
  }
  return blocked
}

function TaskHoursInput({
  taskName,
  value,
  onCommit,
}: {
  taskName: string
  value: number
  onCommit: (hours: number) => void
}) {
  const [draft, setDraft] = useState(String(value))
  const [focused, setFocused] = useState(false)
  const startRef = useRef(value)
  const cancelRef = useRef(false)
  const editedRef = useRef(false)

  useEffect(() => {
    if (!focused || !editedRef.current) {
      setDraft(String(value))
      if (focused) startRef.current = value
    }
  }, [value, focused])

  const commit = () => {
    const trimmed = draft.trim()
    const parsed = Number(trimmed)
    if (trimmed !== '' && Number.isFinite(parsed) && parsed >= 1) {
      const safe = Math.max(1, Math.round(parsed))
      if (safe !== value) onCommit(safe)
      setDraft(String(safe))
    } else {
      setDraft(String(value))
    }
  }

  return (
    <input
      type="number"
      min="1"
      step="1"
      aria-label={`Hours for ${taskName}`}
      className="row-input input-compact"
      value={draft}
      onFocus={() => {
        editedRef.current = false
        startRef.current = value
        cancelRef.current = false
        setFocused(true)
      }}
      onChange={(e) => {
        editedRef.current = true
        const next = e.target.value
        setDraft(next)
        const trimmed = next.trim()
        if (/^\d+$/.test(trimmed)) {
          const parsed = Number(trimmed)
          if (parsed >= 1 && parsed !== value) onCommit(parsed)
        }
      }}
      onBlur={() => {
        const wasEdited = editedRef.current
        editedRef.current = false
        setFocused(false)
        if (cancelRef.current) {
          cancelRef.current = false
          return
        }
        if (wasEdited) commit()
        else setDraft(String(value))
      }}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault()
          commit()
          e.currentTarget.blur()
        } else if (e.key === 'Escape') {
          e.preventDefault()
          cancelRef.current = true
          editedRef.current = false
          if (value !== startRef.current) onCommit(startRef.current)
          setDraft(String(startRef.current))
          setFocused(false)
          e.currentTarget.blur()
        }
      }}
    />
  )
}

export function WorkbackView({
  weekStart,
  dayHours,
  dataVersion,
  onOpenWeek,
  onOpenBacklog,
  onRefreshWeek,
  onNotice,
}: WorkbackViewProps) {
  const {
    plans,
    activeId,
    planName,
    setPlanName,
    mode,
    setMode,
    anchorDate,
    setAnchorDate,
    holidaysRaw,
    setHolidaysRaw,
    tasks,
    computed,
    newName,
    setNewName,
    newHours,
    setNewHours,
    newDep,
    setNewDep,
    busy,
    markDirty,
    stepByKey,
    timelineBounds,
    applySavedPlan,
    handleNewPlan,
    persistCurrentPlan,
    handleScheduleToWeek,
    handleDeletePlan,
    handleAddTask,
    removeTask,
    updateTaskHours,
    updateTaskDep,
  } = useWorkbackPlan({ weekStart, dataVersion, onRefreshWeek, onNotice })

  const computedById = useMemo(
    () => new Map((computed?.tasks ?? []).map((t) => [t.id, t])),
    [computed],
  )

  return (
    <section className="workback-view" aria-label="Workback Planner">
      <header className="week-head">
        <div>
          <h1 className="week-title">Workback Planner</h1>
          <div className="eyebrow">Fits tasks into {dayHours}h days, around meetings</div>
        </div>
        <div className="week-tools">
          <div className="segment" role="group" aria-label="Scheduling direction">
            {(['workback', 'forward'] as const).map((m) => (
              <button
                key={m}
                type="button"
                className={mode === m ? 'active' : ''}
                aria-pressed={mode === m}
                onClick={() => {
                  setMode(m)
                  markDirty()
                }}
              >
                {m}
              </button>
            ))}
          </div>
          {computed && (
            <div className="week-meta">
              {mode === 'workback' ? 'Start by' : 'Finish by'}: <strong>{computed.finishDate}</strong>
              {computed.lateTasks.length > 0 && <span className="over"> · {computed.lateTasks.length} late</span>}
            </div>
          )}
        </div>
      </header>

      <div className="day-card section-card">
        <div className="tool-row">
          <select
            aria-label="Saved workback plans"
            className="row-input input-auto"
            value={activeId ?? '__new__'}
            onChange={(e) => {
              const found = plans.find((p) => p.id === e.target.value)
              if (found) applySavedPlan(found)
              else handleNewPlan()
            }}
          >
            {!activeId && <option value="__new__">Unsaved draft</option>}
            {plans.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
          <input
            className="row-input field-grow"
            value={planName}
            onChange={(e) => {
              setPlanName(e.target.value)
              markDirty()
            }}
            placeholder="Plan title…"
            aria-label="Plan title"
          />
          <button type="button" className="ghost-btn" onClick={handleNewPlan}>+ New Plan</button>
          <button type="button" className="ghost-btn" disabled={busy} onClick={() => void persistCurrentPlan()}>Save Plan</button>
          <button type="button" className="ghost-btn active-chip" disabled={busy || tasks.length === 0} onClick={() => void handleScheduleToWeek()}>
            Schedule to Week
          </button>
          {activeId && (
            <button type="button" className="ghost-btn" disabled={busy} onClick={() => void handleDeletePlan()}>Delete</button>
          )}
        </div>

        <div className="tool-row">
          <label className="meta-text">
            {mode === 'workback' ? 'Target deadline' : 'Start date'}{' '}
            <input
              type="date"
              className="row-input input-auto"
              value={anchorDate}
              onChange={(e) => {
                setAnchorDate(e.target.value)
                markDirty()
              }}
            />
          </label>
          <label className="meta-text field-grow">
            Holidays (YYYY-MM-DD, comma-separated){' '}
            <input
              type="text"
              className="row-input"
              placeholder="2026-12-25, 2027-01-01"
              value={holidaysRaw}
              onChange={(e) => {
                setHolidaysRaw(e.target.value)
                markDirty()
              }}
            />
          </label>
        </div>

        <form className="tool-row" onSubmit={handleAddTask}>
          <input className="row-input field-grow" value={newName} onChange={(e) => setNewName(e.target.value)} placeholder="Add task name…" aria-label="New workback task name" />
          <input type="number" min="1" step="1" className="row-input input-compact" value={newHours} onChange={(e) => setNewHours(e.target.value)} aria-label="Estimated hours" />
          <select aria-label="Depends on task" className="row-input input-auto" value={newDep} onChange={(e) => setNewDep(e.target.value)}>
            <option value="">No dependency</option>
            {tasks.map((t) => <option key={t.id} value={t.id}>After: {t.name}</option>)}
          </select>
          <button type="submit" className="ghost-btn">Add task</button>
        </form>
      </div>

      {timelineBounds && (
        <div className="tool-row spread">
          <span className="meta-text">Timeline: {timelineBounds.minIso}</span>
          <span className="meta-text">{countLabel(timelineBounds.span, 'calendar day')}</span>
        </div>
      )}
      <ul className="archive-list">
        {tasks.map((taskSpec) => {
          const scheduled = computedById.get(taskSpec.id)
          const offsetDays = timelineBounds && scheduled ? diffIsoDays(timelineBounds.minIso, scheduled.startDate) : 0
          const durDays = scheduled ? Math.max(1, diffIsoDays(scheduled.startDate, scheduled.endDate) + 1) : 1
          const span = timelineBounds?.span ?? 1
          const widthPct = Math.max(5, Math.min(100, Math.round((durDays / span) * 100)))
          const leftPct = Math.max(0, Math.min(100 - widthPct, Math.round((offsetDays / span) * 100)))
          const barStyle: CSSProperties = {
            marginLeft: `${leftPct}%`,
            width: `${widthPct}%`,
            ...(scheduled?.late ? ({ '--goal-hue': 'var(--warning)' } as CSSProperties) : {}),
          }
          const savedStep = stepByKey.get(taskSpec.id)
          const blockedDeps = collectTransitiveDependents(taskSpec.id, tasks)
          return (
            <li key={taskSpec.id} className="workback-row">
              <div className="tool-row spread">
                <div className="tool-row">
                  <strong>{taskSpec.name}</strong>
                  {scheduled ? (
                    <span className="meta-text">{scheduled.startDate} → {scheduled.endDate} ({scheduled.workingDaysUsed}d)</span>
                  ) : (
                    <span className="meta-text">{taskSpec.estimateHours}h</span>
                  )}
                  {scheduled?.late && <span className="meta-pill carry">Late warning</span>}
                  {savedStep?.linkedDone ? (
                    <span className="status-badge done">Done</span>
                  ) : savedStep?.linkedBlockId && savedStep.linkedWeekStart ? (
                    savedStep.linkedWeekStart === 'backlog' ||
                    savedStep.linkedWeekStart === 'icebox' ||
                    savedStep.linkedWeekStart === '1970-01-05' ? (
                      <button type="button" className="status-badge linked" onClick={onOpenBacklog}>
                        Parked in Backlog
                      </button>
                    ) : (
                      <button
                        type="button"
                        className="status-badge linked"
                        onClick={() => onOpenWeek(savedStep.linkedWeekStart!)}
                      >
                        Scheduled · {savedStep.linkedWeekStart} ({savedStep.linkedDayKey})
                      </button>
                    )
                  ) : (
                    <span className="status-badge">Unscheduled</span>
                  )}
                </div>
                <div className="tool-row">
                  <TaskHoursInput
                    taskName={taskSpec.name}
                    value={taskSpec.estimateHours}
                    onCommit={(hours) => updateTaskHours(taskSpec.id, hours)}
                  />
                  <select
                    aria-label={`Dependency for ${taskSpec.name}`}
                    className="row-input input-auto"
                    value={taskSpec.dependsOn[0] ?? ''}
                    onChange={(e) => updateTaskDep(taskSpec.id, e.target.value)}
                  >
                    <option value="">No dep</option>
                    {tasks.filter((other) => !blockedDeps.has(other.id)).map((other) => (
                      <option key={other.id} value={other.id}>After: {other.name}</option>
                    ))}
                  </select>
                  <button type="button" className="icon-btn danger" aria-label={`Remove ${taskSpec.name}`} onClick={() => removeTask(taskSpec.id)}>×</button>
                </div>
              </div>
              {scheduled && (
                <div className="workback-track" aria-hidden="true"><div className="workback-bar" style={barStyle} /></div>
              )}
            </li>
          )
        })}
        {tasks.length === 0 && (
          <li className="palette-empty kf-empty-pup">
            <KuroPup mood="puzzled" width={48} />
            <span>Add a task to compute a schedule.</span>
          </li>
        )}
      </ul>
    </section>
  )
}
