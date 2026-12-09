import type { CSSProperties } from 'react'
import { countLabel, diffIsoDays } from '../domain'
import { useWorkbackPlan } from '../hooks/useWorkbackPlan'
import { KuroPup } from './KuroPup'

export interface WorkbackViewProps {
  weekStart: string
  dayHours: number
  dataVersion: number
  onOpenWeek: (weekStart: string) => void
  onOpenBacklog: () => void
  onRefreshWeek: () => Promise<void>
  onNotice: (msg: string) => void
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

      <div className="day-card" style={{ minHeight: 'auto', gap: 10 }}>
        <div className="tool-row">
          <select
            aria-label="Saved workback plans"
            className="row-input"
            style={{ width: 'auto', minWidth: 160 }}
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
            className="row-input"
            style={{ flex: 1, minWidth: 160 }}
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
              aria-label="Anchor date"
              className="row-input"
              style={{ width: 'auto', marginLeft: 4 }}
              value={anchorDate}
              onChange={(e) => {
                setAnchorDate(e.target.value)
                markDirty()
              }}
            />
          </label>
          <label className="meta-text" style={{ flex: 1, minWidth: 200 }}>
            Holidays (YYYY-MM-DD, comma-separated){' '}
            <input
              type="text"
              aria-label="Holiday dates"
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
          <input className="row-input" style={{ flex: 2, minWidth: 160 }} value={newName} onChange={(e) => setNewName(e.target.value)} placeholder="Add task name…" aria-label="New workback task name" />
          <input type="number" min="1" step="1" className="row-input" style={{ width: 84 }} value={newHours} onChange={(e) => setNewHours(e.target.value)} aria-label="Estimated hours" />
          <select aria-label="Depends on task" className="row-input" style={{ width: 'auto', minWidth: 130 }} value={newDep} onChange={(e) => setNewDep(e.target.value)}>
            <option value="">No dependency</option>
            {tasks.map((t) => <option key={t.id} value={t.id}>After: {t.name}</option>)}
          </select>
          <button type="submit" className="ghost-btn">Add task</button>
        </form>
      </div>

      {timelineBounds && (
        <div className="tool-row" style={{ justifyContent: 'space-between', paddingInline: 4 }}>
          <span className="meta-text">Timeline: {timelineBounds.minIso}</span>
          <span className="meta-text">{countLabel(timelineBounds.span, 'calendar day')}</span>
        </div>
      )}
      <ul className="archive-list">
        {(computed?.tasks ?? []).map((task) => {
          const offsetDays = timelineBounds ? diffIsoDays(timelineBounds.minIso, task.startDate) : 0
          const durDays = Math.max(1, diffIsoDays(task.startDate, task.endDate) + 1)
          const span = timelineBounds?.span ?? 1
          const leftPct = Math.max(0, Math.round((offsetDays / span) * 100))
          const widthPct = Math.max(5, Math.min(100 - leftPct, Math.round((durDays / span) * 100)))
          const barStyle: CSSProperties = {
            marginLeft: `${leftPct}%`,
            width: `${widthPct}%`,
            ...(task.late ? ({ '--goal-hue': 'var(--warning)' } as CSSProperties) : {}),
          }
          const taskSpec = tasks.find((t) => t.id === task.id)
          const savedStep = stepByKey.get(task.id)
          return (
            <li key={task.id} className="workback-row">
              <div className="tool-row" style={{ justifyContent: 'space-between' }}>
                <div className="tool-row">
                  <strong>{task.name}</strong>
                  <span className="meta-text">{task.startDate} → {task.endDate} ({task.workingDaysUsed}d)</span>
                  {task.late && <span className="meta-pill carry">Late warning</span>}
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
                  <input
                    type="number"
                    min="1"
                    step="1"
                    aria-label={`Hours for ${task.name}`}
                    className="row-input"
                    style={{ width: 68 }}
                    value={taskSpec?.estimateHours ?? task.estimateHours}
                    onChange={(e) => updateTaskHours(task.id, e.target.value)}
                  />
                  <select
                    aria-label={`Dependency for ${task.name}`}
                    className="row-input"
                    style={{ width: 'auto' }}
                    value={taskSpec?.dependsOn[0] ?? ''}
                    onChange={(e) => updateTaskDep(task.id, e.target.value)}
                  >
                    <option value="">No dep</option>
                    {tasks.filter((other) => other.id !== task.id).map((other) => (
                      <option key={other.id} value={other.id}>After: {other.name}</option>
                    ))}
                  </select>
                  <button type="button" className="icon-btn danger" aria-label={`Remove ${task.name}`} onClick={() => removeTask(task.id)}>×</button>
                </div>
              </div>
              <div className="workback-track" aria-hidden="true"><div className="workback-bar" style={barStyle} /></div>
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
