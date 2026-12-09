import { Suspense, lazy } from 'react'
import { api, errorMessage } from '../api'
import { DAY_LABELS } from '../domain'
import type { DayKey, Goal, Settings, SettingsPatch } from '../types'

const GoalsModal = lazy(() =>
  import('./GoalsModal').then((m) => ({ default: m.GoalsModal })),
)
const RoutinesModal = lazy(() =>
  import('./RoutinesModal').then((m) => ({ default: m.RoutinesModal })),
)
const QuickCaptureModal = lazy(() =>
  import('./QuickCaptureModal').then((m) => ({ default: m.QuickCaptureModal })),
)
const SearchPalette = lazy(() =>
  import('./SearchPalette').then((m) => ({ default: m.SearchPalette })),
)
const SettingsModal = lazy(() =>
  import('./SettingsModal').then((m) => ({ default: m.SettingsModal })),
)
const ActivityModal = lazy(() =>
  import('./ActivityModal').then((m) => ({ default: m.ActivityModal })),
)
const AskKuroModal = lazy(() =>
  import('./AskKuroModal').then((m) => ({ default: m.AskKuroModal })),
)

interface AppModalsProps {
  weekStart: string
  captureWeekStart: string
  dataVersion: number
  goals: Goal[]
  settings: Settings | null
  shortcutStatus: string
  captureOpen: boolean
  askOpen: boolean
  searchOpen: boolean
  activityOpen: boolean
  goalsOpen: boolean
  routinesOpen: boolean
  settingsOpen: boolean
  onCloseCapture: () => void
  onCloseAsk: () => void
  onCloseSearch: () => void
  onCloseActivity: () => void
  onCloseGoals: () => void
  onCloseRoutines: () => void
  onCloseSettings: () => void
  onOpenSettings: () => void
  onSelectWeek: (weekStart: string) => void
  onSelectBacklog: () => void
  onRefreshWeek: () => Promise<void>
  onRunMutation: (fn: () => Promise<unknown>, toast?: string) => Promise<void>
  onUpdateSettings: (patch: SettingsPatch) => void
  onBackup: () => void
  onExportJson: () => void
  onNotice: (msg: string) => void
}

export function AppModals({
  weekStart,
  captureWeekStart,
  dataVersion,
  goals,
  settings,
  shortcutStatus,
  captureOpen,
  askOpen,
  searchOpen,
  activityOpen,
  goalsOpen,
  routinesOpen,
  settingsOpen,
  onCloseCapture,
  onCloseAsk,
  onCloseSearch,
  onCloseActivity,
  onCloseGoals,
  onCloseRoutines,
  onCloseSettings,
  onOpenSettings,
  onSelectWeek,
  onSelectBacklog,
  onRefreshWeek,
  onRunMutation,
  onUpdateSettings,
  onBackup,
  onExportJson,
  onNotice,
}: AppModalsProps) {
  return (
    <Suspense fallback={null}>
      {captureOpen && (
        <QuickCaptureModal
          open={captureOpen}
          targetWeekStart={captureWeekStart || weekStart}
          onClose={onCloseCapture}
          onSubmit={async (rawText: string, defaultDay: DayKey) => {
            const target = captureWeekStart || weekStart
            if (!target) return false
            try {
              const block = await api.quickCapture(rawText, target, defaultDay)
              await onRefreshWeek()
              onNotice(`Captured to ${DAY_LABELS[block.dayKey]}`)
              return true
            } catch (err) {
              onNotice(errorMessage(err))
              return false
            }
          }}
        />
      )}
      {searchOpen && (
        <SearchPalette
          open={searchOpen}
          onClose={onCloseSearch}
          onSelectWeek={onSelectWeek}
          onSelectBacklog={onSelectBacklog}
        />
      )}
      {activityOpen && (
        <ActivityModal
          open={activityOpen}
          dataVersion={dataVersion}
          onClose={onCloseActivity}
          onChanged={onRefreshWeek}
          onNotice={onNotice}
        />
      )}
      {goalsOpen && (
        <GoalsModal
          open={goalsOpen}
          goals={goals}
          onClose={onCloseGoals}
          onCreate={(name, hue) => void onRunMutation(() => api.createGoal(name, hue))}
          onArchive={(id) => void onRunMutation(() => api.archiveGoal(id))}
        />
      )}
      {routinesOpen && weekStart && (
        <RoutinesModal
          open={routinesOpen}
          weekStart={weekStart}
          goals={goals}
          onClose={onCloseRoutines}
          onChanged={onRefreshWeek}
          onNotice={onNotice}
        />
      )}
      {settingsOpen && settings && (
        <SettingsModal
          open={settingsOpen}
          settings={settings}
          shortcutStatus={shortcutStatus}
          onClose={onCloseSettings}
          onUpdate={onUpdateSettings}
          onBackup={onBackup}
          onExportJson={onExportJson}
          onNotice={onNotice}
        />
      )}
      {askOpen && weekStart && (
        <AskKuroModal
          open={askOpen}
          weekStart={weekStart}
          settings={settings}
          onClose={onCloseAsk}
          onOpenSettings={onOpenSettings}
          onChanged={onRefreshWeek}
          onNotice={onNotice}
        />
      )}
    </Suspense>
  )
}
