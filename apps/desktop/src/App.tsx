import { Suspense, lazy, useCallback, useEffect, useState } from 'react'
import { api, errorMessage } from './api'
import { AppModals } from './components/AppModals'
import { KuroPup } from './components/KuroPup'
import { Sidebar } from './components/Sidebar'
import { WeekGrid } from './components/WeekGrid'
import { countLabel, todayDayKey } from './domain'
import { useGlobalShortcuts } from './hooks/useGlobalShortcuts'
import { useImportExport } from './hooks/useImportExport'
import { useWeekData } from './hooks/useWeekData'
import type { BlockKind, DayKey, NavView, SettingsPatch, ThemeMode } from './types'

const TodayView = lazy(() =>
  import('./components/TodayView').then((m) => ({ default: m.TodayView })),
)
const ReviewView = lazy(() =>
  import('./components/ReviewView').then((m) => ({ default: m.ReviewView })),
)
const WorkbackView = lazy(() =>
  import('./components/WorkbackView').then((m) => ({ default: m.WorkbackView })),
)
const BacklogView = lazy(() =>
  import('./components/BacklogView').then((m) => ({ default: m.BacklogView })),
)
const ArchiveView = lazy(() =>
  import('./components/ArchiveView').then((m) => ({ default: m.ArchiveView })),
)

function initialViewFromQuery(): NavView {
  const v = new URLSearchParams(window.location.search).get('view')
  if (v === 'today' || v === 'review' || v === 'workback' || v === 'backlog' || v === 'archive') {
    return v
  }
  if (v === 'icebox') return 'backlog'
  return 'week'
}

const modalFromQuery = (name: string) => new URLSearchParams(window.location.search).get('modal') === name

export default function App() {
  const [activeView, setActiveView] = useState<NavView>(initialViewFromQuery)
  const [notice, setNotice] = useState<string | null>(null)
  const [shortcutStatus, setShortcutStatus] = useState('')
  const [searchOpen, setSearchOpen] = useState(() => modalFromQuery('search'))
  const [activityOpen, setActivityOpen] = useState(() => modalFromQuery('activity'))
  const [goalsOpen, setGoalsOpen] = useState(() => modalFromQuery('goals'))
  const [routinesOpen, setRoutinesOpen] = useState(() => modalFromQuery('routines'))
  const [captureOpen, setCaptureOpen] = useState(() => modalFromQuery('capture'))
  const [askOpen, setAskOpen] = useState(() => modalFromQuery('ask'))
  const [settingsOpen, setSettingsOpen] = useState(() => modalFromQuery('settings'))

  const showNotice = useCallback((msg: string) => {
    setNotice(msg)
    window.setTimeout(() => setNotice((cur) => (cur === msg ? null : cur)), 4200)
  }, [])

  const {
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
  } = useWeekData(showNotice)
  const io = useImportExport(
    currentWeekStart,
    refresh,
    showNotice,
    () => week?.settings.obsidianDir ?? null,
  )

  useEffect(() => {
    void api.getShortcutStatus().then(setShortcutStatus).catch(() => {})
  }, [])

  const openCaptureModal = useCallback(() => {
    void api
      .getCurrentWeekStart()
      .then((cur) => setCaptureWeekStart(cur))
      .catch(() => {})
    setCaptureOpen(true)
  }, [setCaptureWeekStart])

  const handleUndo = useCallback(async () => {
    await runMutation(async () => {
      const label = await api.undoLast()
      if (label) showNotice(`Undid: ${label}`)
    })
  }, [runMutation, showNotice])

  const handleRedo = useCallback(async () => {
    await runMutation(async () => {
      const label = await api.redoLast()
      if (label) showNotice(`Redid: ${label}`)
    })
  }, [runMutation, showNotice])

  const toggleSearch = useCallback(() => setSearchOpen((v) => !v), [])
  const openAsk = useCallback(() => setAskOpen(true), [])
  const openActivity = useCallback(() => setActivityOpen(true), [])
  const openSettings = useCallback(() => setSettingsOpen(true), [])

  const syncTodayWeek = useCallback(async () => {
    try {
      const cur = await api.getCurrentWeekStart()
      setCaptureWeekStart(cur)
      if (cur !== currentWeekStart()) {
        setWeekStart(cur)
        await refresh(cur)
      }
    } catch (err) {
      showNotice(errorMessage(err))
    }
  }, [currentWeekStart, refresh, setCaptureWeekStart, setWeekStart, showNotice])

  const selectView = useCallback(
    (view: NavView) => {
      setActiveView(view)
      if (view === 'today') void syncTodayWeek()
    },
    [syncTodayWeek],
  )

  useEffect(() => {
    if (activeView !== 'today') return
    const check = () => void syncTodayWeek()
    const onVis = () => {
      if (document.visibilityState === 'visible') check()
    }
    window.addEventListener('focus', check)
    document.addEventListener('visibilitychange', onVis)
    const timer = window.setInterval(check, 60_000)
    return () => {
      window.removeEventListener('focus', check)
      document.removeEventListener('visibilitychange', onVis)
      window.clearInterval(timer)
    }
  }, [activeView, syncTodayWeek])

  useGlobalShortcuts({
    toggleSearch,
    openCapture: openCaptureModal,
    openAsk,
    openActivity,
    openSettings,
    selectView,
    undo: handleUndo,
    redo: handleRedo,
    syncCalendar: io.syncCalendar,
    exportReview: io.exportReview,
  })

  const showWeek = (start: string) => {
    setWeekStart(start)
    setActiveView('week')
    void refresh(start).catch((err) => showNotice(errorMessage(err)))
  }

  const jumpToday = async () => {
    try {
      const start = await api.getCurrentWeekStart()
      setWeekStart(start)
      setActiveView('week')
      await refresh(start)
    } catch (err) {
      showNotice(errorMessage(err))
    }
  }

  const toggleTheme = () => {
    const cur = (week?.settings.theme ?? 'system') as ThemeMode
    const prefersDark =
      typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: dark)').matches
    const next: ThemeMode = cur === 'dark' || (cur === 'system' && prefersDark) ? 'light' : 'dark'
    void runMutation(() => api.updateSettings({ theme: next }))
  }

  const updateSettings = (patch: SettingsPatch) => {
    void runMutation(() => api.updateSettings(patch))
  }

  const addBlock = (dayKey: DayKey, kind: BlockKind, textMd: string) => {
    if (!week) return
    void runMutation(() =>
      api.addBlock({
        weekStart: week.startDate,
        dayKey,
        kind,
        textMd,
        minutes: null,
        goalId: null,
      }),
    )
  }

  return (
    <div className="app-shell">
      <Sidebar
        activeView={activeView}
        onSelectView={selectView}
        onOpenCapture={openCaptureModal}
        onOpenAsk={openAsk}
        onOpenSearch={() => setSearchOpen(true)}
        onOpenActivity={openActivity}
        onOpenGoals={() => setGoalsOpen(true)}
        onOpenRoutines={() => setRoutinesOpen(true)}
        onOpenSettings={openSettings}
        goalsCount={week?.goals.length ?? 0}
        routinesCount={routinesCount}
        backlogCount={iceboxCount}
        theme={(week?.settings.theme ?? 'system') as ThemeMode}
        onToggleTheme={toggleTheme}
      />

      <main className="content">
        <div className="notice-region" role="status" aria-live="polite">
          {notice ? <div className="notice">{notice}</div> : null}
        </div>
        {!week ? (
          loadError ? (
            <div className="loading kf-error-pup">
              <KuroPup mood="sorry" width={56} />
              <div>
                <p>Could not load week: {loadError}</p>
                <button type="button" className="ghost-btn" onClick={() => void boot()}>
                  Retry
                </button>
              </div>
            </div>
          ) : (
            <div className="loading kf-loading-pup">
              <KuroPup mood="happy" width={44} />
              <span>Loading week…</span>
            </div>
          )
        ) : activeView === 'week' ? (
          <WeekGrid
            week={week}
            undoStatus={undoStatus}
            onShiftWeek={(d) => void shiftWeek(d)}
            onJumpToday={() => void jumpToday()}
            onSaveIntention={(text) =>
              void runMutation(() => api.setIntention(week.startDate, text))
            }
            onRollover={() =>
              void runMutation(async () => {
                const res = await api.triggerRollover(week.startDate)
                showNotice(
                  res.carriedCount > 0
                    ? `Carried ${countLabel(res.carriedCount, 'unfinished item')} into Notes`
                    : 'No new unfinished weekday items to carry over',
                )
              })
            }
            onSyncCalendar={() => void io.syncCalendar()}
            onImportIcs={() => void io.importIcs()}
            onExportReview={() => void io.exportReview()}
            onUndo={() => void handleUndo()}
            onRedo={() => void handleRedo()}
            onAddBlock={addBlock}
            onToggleTodo={(id) => void runMutation(() => api.toggleTodo(id))}
            onSaveBlockText={(id, text) => void runMutation(() => api.updateBlockText(id, text))}
            onDeleteBlock={(id) => void runMutation(() => api.deleteBlock(id))}
            onSendToBacklog={(id) =>
              void runMutation(
                () => api.moveBlockToWeek(id, 'backlog', 'notes'),
                'Moved to Backlog',
              )
            }
            onAssignGoal={(id, goalId) => void runMutation(() => api.setBlockGoal(id, goalId))}
            onMoveBlock={(id, targetDay, beforeBlockId) =>
              void runMutation(() => api.moveBlock(id, targetDay, beforeBlockId))
            }
          />
        ) : (
          <Suspense
            fallback={
              <div className="loading kf-loading-pup">
                <KuroPup mood="happy" width={44} />
                <span>Loading view…</span>
              </div>
            }
          >
            {activeView === 'today' && (
              <TodayView
                week={week}
                todayWeekStart={captureWeekStart}
                onToggleTodo={(id) => void runMutation(() => api.toggleTodo(id))}
                onAddBlock={addBlock}
                onSetBlockMinutes={(id, minutes) =>
                  void runMutation(() => api.setBlockMinutes(id, minutes))
                }
                onMoveBlock={(id, targetDay, beforeBlockId) =>
                  void runMutation(() => api.moveBlock(id, targetDay, beforeBlockId))
                }
                onOpenWeek={() => setActiveView('week')}
                onRefreshWeek={() => refresh(week.startDate)}
                onNotice={showNotice}
              />
            )}
            {activeView === 'review' && (
              <ReviewView
                week={week}
                onRefreshWeek={() => refresh(week.startDate)}
                onNotice={showNotice}
                onExportReview={() => void io.exportReview()}
                onSendToBacklog={(id) =>
                  runMutation(() => api.moveBlockToWeek(id, 'backlog', 'notes'), 'Moved to Backlog')
                }
                onMoveToToday={(id) =>
                  runMutation(async () => {
                    const cur = await api.getCurrentWeekStart()
                    await api.moveBlockToWeek(id, cur, todayDayKey())
                  }, 'Scheduled to Today')
                }
              />
            )}
            {activeView === 'workback' && (
              <WorkbackView
                weekStart={week.startDate}
                dayHours={week.settings.dayHours}
                dataVersion={week.dataVersion}
                onOpenWeek={showWeek}
                onOpenBacklog={() => selectView('backlog')}
                onRefreshWeek={() => refresh(week.startDate)}
                onNotice={showNotice}
              />
            )}
            {activeView === 'backlog' && (
              <BacklogView
                weekStart={week.startDate}
                dataVersion={week.dataVersion}
                goals={week.goals}
                onRefreshWeek={() => refresh(week.startDate)}
                onNotice={showNotice}
              />
            )}
            {activeView === 'archive' && (
              <ArchiveView
                currentWeekStart={week.startDate}
                onOpenWeek={showWeek}
                onNotice={showNotice}
              />
            )}
          </Suspense>
        )}
      </main>

      <AppModals
        weekStart={weekStart}
        captureWeekStart={captureWeekStart}
        dataVersion={week?.dataVersion ?? 0}
        goals={week?.goals ?? []}
        settings={week?.settings ?? null}
        shortcutStatus={shortcutStatus}
        captureOpen={captureOpen}
        askOpen={askOpen}
        searchOpen={searchOpen}
        activityOpen={activityOpen}
        goalsOpen={goalsOpen}
        routinesOpen={routinesOpen}
        settingsOpen={settingsOpen}
        onCloseCapture={() => setCaptureOpen(false)}
        onCloseAsk={() => setAskOpen(false)}
        onCloseSearch={() => setSearchOpen(false)}
        onCloseActivity={() => setActivityOpen(false)}
        onCloseGoals={() => setGoalsOpen(false)}
        onCloseRoutines={() => setRoutinesOpen(false)}
        onCloseSettings={() => setSettingsOpen(false)}
        onOpenSettings={openSettings}
        onSelectWeek={showWeek}
        onSelectBacklog={() => setActiveView('backlog')}
        onRefreshWeek={() => refresh(currentWeekStart())}
        onRunMutation={runMutation}
        onUpdateSettings={updateSettings}
        onBackup={() => void io.backup()}
        onExportJson={() => void io.exportJson(weekStart)}
        onNotice={showNotice}
      />
    </div>
  )
}
