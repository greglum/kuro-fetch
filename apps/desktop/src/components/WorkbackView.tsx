import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type FormEvent } from 'react'
import { api } from '../api'
import { addDaysIso, countLabel, diffIsoDays } from '../domain'
import type { SavedWorkbackPlan, SavedWorkbackStep, WorkbackPlan, WorkbackTaskInput } from '../types'

export interface WorkbackViewProps {
  weekStart: string
  dayHours: number
  dataVersion: number
  onOpenWeek: (weekStart: string) => void
  onOpenBacklog: () => void
  onRefreshWeek: () => Promise<void>
  onNotice: (msg: string) => void
}

const DEFAULT_STEPS: WorkbackTaskInput[] = [
  { id: 'spec', name: 'Spec & scope', estimateHours: 4, dependsOn: [] },
  { id: 'core', name: 'Core engine', estimateHours: 8, dependsOn: ['spec'] },
  { id: 'ui', name: 'UI & verification', estimateHours: 6, dependsOn: ['core'] },
]

export function WorkbackView({
  weekStart,
  dayHours,
  dataVersion,
  onOpenWeek,
  onOpenBacklog,
  onRefreshWeek,
  onNotice,
}: WorkbackViewProps) {
  const defaultDeadline = weekStart ? addDaysIso(weekStart, 11) : ''
  const [plans, setPlans] = useState<SavedWorkbackPlan[]>([])
  const [activeId, setActiveId] = useState<string | null>(null)
  const [planName, setPlanName] = useState('New Release Plan')
  const [mode, setMode] = useState<'workback' | 'forward'>('workback')
  const [anchorDate, setAnchorDate] = useState(defaultDeadline)
  const [holidaysRaw, setHolidaysRaw] = useState('')
  const [tasks, setTasks] = useState<WorkbackTaskInput[]>(DEFAULT_STEPS)
  const [computed, setComputed] = useState<WorkbackPlan | null>(null)
  const [newName, setNewName] = useState('')
  const [newHours, setNewHours] = useState('4')
  const [newDep, setNewDep] = useState('')
  const [busy, setBusy] = useState(false)
  const [dirty, setDirty] = useState(false)
  const [loadedUpdatedAt, setLoadedUpdatedAt] = useState<string | null>(null)
  const dirtyRef = useRef(false)
  dirtyRef.current = dirty
  const activeIdRef = useRef<string | null>(null)
  activeIdRef.current = activeId
  const mountedVersionRef = useRef(dataVersion)

  const applySavedPlan = useCallback((p: SavedWorkbackPlan) => {
    setActiveId(p.id)
    setPlanName(p.name)
    setMode(p.mode)
    setAnchorDate(p.anchorDate)
    setHolidaysRaw(p.holidayDates.join(', '))
    setNewDep('')
    setDirty(false)
    setLoadedUpdatedAt(p.updatedAt)
    setTasks(
      p.steps.map((s) => ({
        id: s.stepKey,
        name: s.name,
        estimateHours: s.estimateHours,
        dependsOn: s.dependsOn,
      })),
    )
  }, [])

  const loadPlans = useCallback(
    async (preferId?: string | null) => {
      try {
        const list = await api.listWorkbackPlans()
        setPlans(list)
        const target = preferId ? list.find((p) => p.id === preferId) : list[0]
        if (target) applySavedPlan(target)
      } catch (err) {
        onNotice(err instanceof Error ? err.message : String(err))
      }
    },
    [applySavedPlan, onNotice],
  )

  useEffect(() => {
    void loadPlans()
  }, [loadPlans])

  useEffect(() => {
    if (dataVersion === mountedVersionRef.current) return
    mountedVersionRef.current = dataVersion
    let cancelled = false
    void api
      .listWorkbackPlans()
      .then((list) => {
        if (cancelled) return
        setPlans(list)
        if (!dirtyRef.current) {
          const target = activeIdRef.current ? list.find((p) => p.id === activeIdRef.current) : list[0]
          if (target) applySavedPlan(target)
        }
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [dataVersion, applySavedPlan])

  useEffect(() => {
    setAnchorDate((prev) => prev || defaultDeadline)
  }, [defaultDeadline])

  const holidayDates = useMemo(
    () => holidaysRaw.split(',').map((s) => s.trim()).filter((s) => /^\d{4}-\d{2}-\d{2}$/.test(s)),
    [holidaysRaw],
  )

  useEffect(() => {
    if (!anchorDate || tasks.length === 0) {
      setComputed(null)
      return
    }
    let cancelled = false
    void api
      .planWorkback({ tasks, anchorDate, mode, holidayDates })
      .then((res) => {
        if (!cancelled) setComputed(res)
      })
      .catch((err) => {
        if (!cancelled) onNotice(err instanceof Error ? err.message : String(err))
      })
    return () => {
      cancelled = true
    }
  }, [tasks, anchorDate, mode, holidayDates, onNotice])

  const activeSaved = plans.find((p) => p.id === activeId) ?? null
  const stepByKey = useMemo(
    () => new Map<string, SavedWorkbackStep>((activeSaved?.steps ?? []).map((s) => [s.stepKey, s])),
    [activeSaved],
  )

  const handleNewPlan = () => {
    setActiveId(null)
    setPlanName('Untitled Plan')
    setMode('workback')
    setAnchorDate(defaultDeadline)
    setHolidaysRaw('')
    setNewDep('')
    setDirty(false)
    setLoadedUpdatedAt(null)
    setTasks(DEFAULT_STEPS)
  }

  const persistCurrentPlan = async (): Promise<SavedWorkbackPlan | null> => {
    if (!planName.trim() || !anchorDate || tasks.length === 0) {
      onNotice('Provide a plan name, anchor date, and at least one step')
      return null
    }
    setBusy(true)
    try {
      const saved = await api.saveWorkbackPlan({
        id: activeId,
        name: planName.trim(),
        anchorDate,
        mode,
        holidayDates,
        steps: tasks,
        expectedUpdatedAt: activeId ? loadedUpdatedAt : null,
      })
      await loadPlans(saved.id)
      onNotice(`Saved workback plan "${saved.name}"`)
      return saved
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
      return null
    } finally {
      setBusy(false)
    }
  }

  const handleScheduleToWeek = async () => {
    const planId = activeId && !dirty ? activeId : (await persistCurrentPlan())?.id
    if (!planId) return
    setBusy(true)
    try {
      const res = await api.scheduleWorkbackPlan(planId)
      setPlans((prev) => prev.map((p) => (p.id === res.plan.id ? res.plan : p)))
      applySavedPlan(res.plan)
      await onRefreshWeek()
      onNotice(
        res.createdBlockIds.length > 0
          ? `Scheduled ${countLabel(res.createdBlockIds.length, 'step')} onto the week`
          : 'All plan steps are already scheduled',
      )
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    } finally {
      setBusy(false)
    }
  }

  const handleDeletePlan = async () => {
    if (!activeId) return
    setBusy(true)
    try {
      await api.deleteWorkbackPlan(activeId)
      const list = await api.listWorkbackPlans()
      setPlans(list)
      if (list[0]) applySavedPlan(list[0])
      else handleNewPlan()
      onNotice('Deleted workback plan')
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    } finally {
      setBusy(false)
    }
  }

  const handleAddTask = (e: FormEvent) => {
    e.preventDefault()
    const clean = newName.trim()
    if (!clean) return
    const hrs = Math.max(1, Math.round(Number(newHours) || 1))
    const validDep = newDep && tasks.some((t) => t.id === newDep) ? newDep : ''
    const id = `t-${Date.now().toString(36)}`
    setTasks((prev) => [...prev, { id, name: clean, estimateHours: hrs, dependsOn: validDep ? [validDep] : [] }])
    setDirty(true)
    setNewName('')
    setNewHours('4')
    setNewDep(id)
  }

  const removeTask = (id: string) => {
    setTasks((prev) =>
      prev.filter((t) => t.id !== id).map((t) => ({ ...t, dependsOn: t.dependsOn.filter((d) => d !== id) })),
    )
    setDirty(true)
    if (newDep === id) setNewDep('')
  }

  const timelineBounds = useMemo(() => {
    if (!computed || computed.tasks.length === 0) return null
    let minIso = computed.tasks[0].startDate
    let maxIso = computed.tasks[0].endDate
    for (const t of computed.tasks) {
      if (t.startDate < minIso) minIso = t.startDate
      if (t.endDate > maxIso) maxIso = t.endDate
    }
    return { minIso, span: Math.max(1, diffIsoDays(minIso, maxIso) + 1) }
  }, [computed])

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
                  setDirty(true)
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
              setDirty(true)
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
                setDirty(true)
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
                setDirty(true)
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
                    onChange={(e) => {
                      const raw = Number(e.target.value)
                      if (Number.isFinite(raw) && raw >= 1) {
                        const safe = Math.max(1, Math.round(raw))
                        setTasks((prev) => prev.map((t) => (t.id === task.id ? { ...t, estimateHours: safe } : t)))
                        setDirty(true)
                      }
                    }}
                  />
                  <select
                    aria-label={`Dependency for ${task.name}`}
                    className="row-input"
                    style={{ width: 'auto' }}
                    value={taskSpec?.dependsOn[0] ?? ''}
                    onChange={(e) => {
                      const depId = e.target.value
                      setTasks((prev) => prev.map((t) => (t.id === task.id ? { ...t, dependsOn: depId ? [depId] : [] } : t)))
                      setDirty(true)
                    }}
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
        {tasks.length === 0 && <li className="palette-empty">Add a task to compute a schedule.</li>}
      </ul>
    </section>
  )
}
