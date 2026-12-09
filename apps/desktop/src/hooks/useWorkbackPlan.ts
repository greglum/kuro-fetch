import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from 'react'
import { api } from '../api'
import { addDaysIso, countLabel, diffIsoDays } from '../domain'
import type { SavedWorkbackPlan, SavedWorkbackStep, WorkbackPlan, WorkbackTaskInput } from '../types'

const DEFAULT_STEPS: WorkbackTaskInput[] = [
  { id: 'spec', name: 'Spec & scope', estimateHours: 4, dependsOn: [] },
  { id: 'core', name: 'Core engine', estimateHours: 8, dependsOn: ['spec'] },
  { id: 'ui', name: 'UI & verification', estimateHours: 6, dependsOn: ['core'] },
]

interface UseWorkbackPlanArgs {
  weekStart: string
  dataVersion: number
  onRefreshWeek: () => Promise<void>
  onNotice: (msg: string) => void
}

export function useWorkbackPlan({ weekStart, dataVersion, onRefreshWeek, onNotice }: UseWorkbackPlanArgs) {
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
  const editSeqRef = useRef(0)
  const taskIdSeqRef = useRef(0)

  const markDirty = useCallback(() => {
    editSeqRef.current += 1
    setDirty(true)
  }, [])

  const applySavedPlan = useCallback((p: SavedWorkbackPlan, preserveNewDep = false) => {
    editSeqRef.current += 1
    setActiveId(p.id)
    setPlanName(p.name)
    setMode(p.mode)
    setAnchorDate(p.anchorDate)
    setHolidaysRaw(p.holidayDates.join(', '))
    setNewDep((cur) => (preserveNewDep && p.steps.some((s) => s.stepKey === cur) ? cur : ''))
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

  useEffect(() => {
    let cancelled = false
    void api
      .listWorkbackPlans()
      .then((list) => {
        if (cancelled) return
        setPlans(list)
        if (list[0]) applySavedPlan(list[0])
      })
      .catch((err) => {
        if (!cancelled) onNotice(err instanceof Error ? err.message : String(err))
      })
    return () => {
      cancelled = true
    }
  }, [applySavedPlan, onNotice])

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
          const target = list.find((p) => p.id === activeIdRef.current)
          if (target) applySavedPlan(target, true)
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
      .planWorkback({ tasks, anchorDate, mode, holidayDates, planId: activeId })
      .then((res) => {
        if (!cancelled) setComputed(res)
      })
      .catch((err) => {
        if (!cancelled) {
          setComputed(null)
          onNotice(err instanceof Error ? err.message : String(err))
        }
      })
    return () => {
      cancelled = true
    }
  }, [tasks, anchorDate, mode, holidayDates, activeId, dataVersion, onNotice])

  const activeSaved = plans.find((p) => p.id === activeId) ?? null
  const stepByKey = useMemo(
    () => new Map<string, SavedWorkbackStep>((activeSaved?.steps ?? []).map((s) => [s.stepKey, s])),
    [activeSaved],
  )

  const handleNewPlan = () => {
    editSeqRef.current += 1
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

  const savePlanInternal = async (): Promise<SavedWorkbackPlan | null> => {
    if (!planName.trim() || !anchorDate || tasks.length === 0) {
      onNotice('Provide a plan name, anchor date, and at least one step')
      return null
    }
    const seqAtStart = editSeqRef.current
    const idAtStart = activeId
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
      const list = await api.listWorkbackPlans()
      setPlans(list)
      if (editSeqRef.current === seqAtStart) {
        applySavedPlan(list.find((p) => p.id === saved.id) ?? saved)
      } else if (activeIdRef.current === idAtStart || activeIdRef.current === saved.id) {
        setActiveId(saved.id)
        setLoadedUpdatedAt(saved.updatedAt)
      }
      onNotice(`Saved workback plan "${saved.name}"`)
      return saved
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
      return null
    }
  }

  const persistCurrentPlan = async (): Promise<SavedWorkbackPlan | null> => {
    if (busy) return null
    setBusy(true)
    try {
      return await savePlanInternal()
    } finally {
      setBusy(false)
    }
  }

  const handleScheduleToWeek = async () => {
    if (busy) return
    setBusy(true)
    try {
      const planId = activeId && !dirty ? activeId : (await savePlanInternal())?.id
      if (!planId) return
      const seqAtStart = editSeqRef.current
      const res = await api.scheduleWorkbackPlan(planId)
      setPlans((prev) => prev.map((p) => (p.id === res.plan.id ? res.plan : p)))
      if (editSeqRef.current === seqAtStart) {
        applySavedPlan(res.plan)
      } else if (activeIdRef.current === res.plan.id) {
        setLoadedUpdatedAt(res.plan.updatedAt)
      }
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
    if (busy || !activeId) return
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
    taskIdSeqRef.current += 1
    const id = `t-${Date.now().toString(36)}-${taskIdSeqRef.current}`
    setTasks((prev) => [...prev, { id, name: clean, estimateHours: hrs, dependsOn: validDep ? [validDep] : [] }])
    markDirty()
    setNewName('')
    setNewHours('4')
    setNewDep(id)
  }

  const removeTask = (id: string) => {
    setTasks((prev) =>
      prev.filter((t) => t.id !== id).map((t) => ({ ...t, dependsOn: t.dependsOn.filter((d) => d !== id) })),
    )
    markDirty()
    if (newDep === id) setNewDep('')
  }

  const updateTaskHours = (id: string, rawValue: string | number) => {
    const raw = Number(rawValue)
    if (Number.isFinite(raw) && raw >= 1) {
      const safe = Math.max(1, Math.round(raw))
      setTasks((prev) => prev.map((t) => (t.id === id ? { ...t, estimateHours: safe } : t)))
      markDirty()
    }
  }

  const updateTaskDep = (id: string, depId: string) => {
    setTasks((prev) =>
      prev.map((t) => {
        if (t.id !== id) return t
        const rest = t.dependsOn.slice(1).filter((d) => d !== depId)
        return { ...t, dependsOn: depId ? [depId, ...rest] : rest }
      }),
    )
    markDirty()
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

  return {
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
  }
}
