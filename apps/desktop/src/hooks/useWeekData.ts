import { applyShelfwakeTheme } from '@greglum/shelfwake'
import { useCallback, useEffect, useRef, useState } from 'react'
import { formatActorLabel, isExternalMcpActor } from '../aiActors'
import { api, errorMessage, isTauriRuntime } from '../api'
import type { UndoStatus, WeekView } from '../types'

// Owns the loaded week, its sidebar counts, refresh sequencing, and desktop data-version polling.
export function useWeekData(showNotice: (msg: string) => void) {
  const [weekStart, setWeekStart] = useState('')
  const [captureWeekStart, setCaptureWeekStart] = useState('')
  const [week, setWeek] = useState<WeekView | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [undoStatus, setUndoStatus] = useState<UndoStatus>({
    canUndo: false,
    canRedo: false,
    lastLabel: null,
  })
  const [routinesCount, setRoutinesCount] = useState(0)
  const [iceboxCount, setIceboxCount] = useState(0)
  const versionRef = useRef(0)
  const revisionRef = useRef(0)
  const refreshSeqRef = useRef(0)
  const weekStartRef = useRef('')
  const lastSeenAiSeqRef = useRef<number | null>(null)
  const inFlightRef = useRef(false)

  const refresh = useCallback(async (targetStart: string) => {
    const seq = ++refreshSeqRef.current
    weekStartRef.current = targetStart
    const [data, uStatus, routines, icebox] = await Promise.all([
      api.getWeek(targetStart),
      api.getUndoStatus(),
      api.listRoutines(),
      api.listIcebox(),
    ])
    if (seq !== refreshSeqRef.current || weekStartRef.current !== data.startDate) return
    versionRef.current = data.dataVersion
    setLoadError(null)
    setWeek({ ...data, dataVersion: ++revisionRef.current })
    setUndoStatus(uStatus)
    setRoutinesCount(routines.length)
    setIceboxCount(icebox.length)
  }, [])

  const boot = useCallback(async () => {
    try {
      setLoadError(null)
      const start = await api.getCurrentWeekStart()
      setWeekStart(start)
      setCaptureWeekStart(start)
      await refresh(start)
      try {
        const recent = await api.listActivity(5)
        lastSeenAiSeqRef.current = recent.reduce(
          (max, e) => (isExternalMcpActor(e.actor) ? Math.max(max, e.seq) : max),
          0,
        )
      } catch {
        lastSeenAiSeqRef.current = 0
      }
    } catch (err) {
      const msg = errorMessage(err)
      setLoadError(msg)
      showNotice(msg)
    }
  }, [refresh, showNotice])

  useEffect(() => {
    void boot()
  }, [boot])

  // Launch benchmark: report once, two frames after the first week renders (it has painted).
  const paintReportedRef = useRef(false)
  useEffect(() => {
    if (!week || paintReportedRef.current) return
    paintReportedRef.current = true
    requestAnimationFrame(() => requestAnimationFrame(() => void api.reportFrame1(performance.now())))
  }, [week])

  const surfaceSetting = week?.settings.surface
  const themeSetting = week?.settings.theme
  const densitySetting = week?.settings.density
  useEffect(() => {
    if (!themeSetting || !densitySetting) return
    applyShelfwakeTheme(document.documentElement, {
      surface: surfaceSetting === 'oceanic' ? 'oceanic' : 'slate',
      theme: themeSetting,
      density: densitySetting,
    })
  }, [surfaceSetting, themeSetting, densitySetting])

  useEffect(() => {
    if (!weekStart || !isTauriRuntime()) return
    let cancelled = false
    const checkVersion = async () => {
      if (lastSeenAiSeqRef.current === null || inFlightRef.current) return
      inFlightRef.current = true
      try {
        const next = await api.getDataVersion()
        if (cancelled) return
        if (next !== versionRef.current) {
          await refresh(weekStartRef.current || weekStart)
          if (cancelled) return
          try {
            const recent = await api.listActivity(5)
            if (cancelled) return
            const prevMax = lastSeenAiSeqRef.current ?? 0
            const newestAi = recent.find(
              (e) => !e.undone && isExternalMcpActor(e.actor) && e.seq > prevMax,
            )
            if (newestAi) {
              lastSeenAiSeqRef.current = newestAi.seq
              showNotice(`Recorded ${formatActorLabel(newestAi.actor)} activity (⇧⌘H to review)`)
            }
          } catch {
            // Activity notice check is best-effort.
          }
        }
      } catch {
        // Retry on next interval.
      } finally {
        inFlightRef.current = false
      }
    }
    const timer = window.setInterval(() => void checkVersion(), 1500)
    const onFocus = () => void checkVersion()
    window.addEventListener('focus', onFocus)
    return () => {
      cancelled = true
      window.clearInterval(timer)
      window.removeEventListener('focus', onFocus)
    }
  }, [weekStart, refresh, showNotice])

  const currentWeekStart = useCallback(() => weekStartRef.current || weekStart, [weekStart])

  const runMutation = useCallback(
    async (fn: () => Promise<unknown>, toast?: string) => {
      try {
        await fn()
        const target = currentWeekStart()
        if (target) await refresh(target)
        if (toast) showNotice(toast)
      } catch (err) {
        showNotice(errorMessage(err))
      }
    },
    [currentWeekStart, refresh, showNotice],
  )

  const shiftWeek = useCallback(
    async (delta: number) => {
      const base = weekStartRef.current || weekStart
      if (!base) return
      try {
        const next = await api.shiftWeekStart(base, delta)
        weekStartRef.current = next
        setWeekStart(next)
        await refresh(next)
      } catch (err) {
        showNotice(errorMessage(err))
      }
    },
    [weekStart, refresh, showNotice],
  )

  return {
    weekStart,
    setWeekStart,
    captureWeekStart,
    setCaptureWeekStart,
    week,
    loadError,
    undoStatus,
    routinesCount,
    iceboxCount,
    refresh,
    boot,
    currentWeekStart,
    runMutation,
    shiftWeek,
  }
}
