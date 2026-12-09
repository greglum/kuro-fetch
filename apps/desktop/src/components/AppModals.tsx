import { Suspense, lazy } from 'react'
import { api, errorMessage } from '../api'
import { DAY_LABELS } from '../domain'
import type { DayKey, Goal, Settings, SettingsPatch } from '../types'

export type ModalId = 'ask' | 'search' | 'activity' | 'goals' | 'routines' | 'settings'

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
  activeModal: ModalId | null
  captureOpen: boolean
  weekStart: string
  captureWeekStart: string
  dataVersion: number
  goals: Goal[]
  settings: Settings | null
  shortcutStatus: string
  onClose: (id: ModalId) => void
  onCloseCapture: () => void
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
  activeModal,
  captureOpen,
  weekStart,
  captureWeekStart,
  dataVersion,
  goals,
  settings,
  shortcutStatus,
  onClose,
  onCloseCapture,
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
    <>
      <Suspense fallback={null}>
        {captureOpen && (
          <QuickCaptureModal
            open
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
      </Suspense>
      <Suspense fallback={null}>
        {activeModal === 'search' && (
          <SearchPalette
            open
            onClose={() => onClose('search')}
            onSelectWeek={onSelectWeek}
            onSelectBacklog={onSelectBacklog}
          />
        )}
        {activeModal === 'activity' && (
          <ActivityModal
            open
            dataVersion={dataVersion}
            onClose={() => onClose('activity')}
            onChanged={onRefreshWeek}
            onNotice={onNotice}
          />
        )}
        {activeModal === 'goals' && (
          <GoalsModal
            open
            goals={goals}
            onClose={() => onClose('goals')}
            onCreate={(name, hue) => void onRunMutation(() => api.createGoal(name, hue))}
            onArchive={(id) => void onRunMutation(() => api.archiveGoal(id))}
          />
        )}
        {activeModal === 'routines' && weekStart && (
          <RoutinesModal
            open
            weekStart={weekStart}
            goals={goals}
            onClose={() => onClose('routines')}
            onChanged={onRefreshWeek}
            onNotice={onNotice}
          />
        )}
        {activeModal === 'settings' && settings && (
          <SettingsModal
            open
            settings={settings}
            shortcutStatus={shortcutStatus}
            onClose={() => onClose('settings')}
            onUpdate={onUpdateSettings}
            onBackup={onBackup}
            onExportJson={onExportJson}
            onNotice={onNotice}
          />
        )}
        {activeModal === 'ask' && weekStart && (
          <AskKuroModal
            open
            weekStart={weekStart}
            settings={settings}
            onClose={() => onClose('ask')}
            onOpenSettings={onOpenSettings}
            onChanged={onRefreshWeek}
            onNotice={onNotice}
          />
        )}
      </Suspense>
    </>
  )
}
