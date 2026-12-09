import { useEffect, useState } from 'react'
import { errorMessage, isTauriRuntime } from '../api'
import type { DensityMode, Settings, SettingsPatch, SurfaceMode, ThemeMode } from '../types'
import { ModalDialog } from './ModalDialog'
import { SettingsAiSection } from './SettingsAiSection'

const SURFACES: readonly SurfaceMode[] = ['slate', 'oceanic']
const THEMES: readonly ThemeMode[] = ['light', 'system', 'dark']
const DENSITIES: readonly DensityMode[] = ['comfortable', 'compact']

interface SettingsModalProps {
  open: boolean
  settings: Settings
  shortcutStatus: string
  onClose: () => void
  onUpdate: (patch: SettingsPatch) => void
  onBackup: () => void
  onExportJson: () => void
  onNotice?: (msg: string) => void
}

export function SettingsModal({
  open,
  settings,
  shortcutStatus,
  onClose,
  onUpdate,
  onBackup,
  onExportJson,
  onNotice,
}: SettingsModalProps) {
  const [hoursInput, setHoursInput] = useState(String(settings.dayHours))
  const [hoursError, setHoursError] = useState('')
  const [obsidianInput, setObsidianInput] = useState(settings.obsidianDir ?? '')

  useEffect(() => {
    setHoursInput(String(settings.dayHours))
    setHoursError('')
    setObsidianInput(settings.obsidianDir ?? '')
  }, [settings.dayHours, settings.obsidianDir, open])

  const surfaceMode: SurfaceMode = settings.surface === 'oceanic' ? 'oceanic' : 'slate'

  const commitHours = () => {
    const parsed = Math.round(Number(hoursInput))
    if (Number.isFinite(parsed) && parsed >= 1 && parsed <= 24) {
      setHoursError('')
      if (parsed !== settings.dayHours) onUpdate({ dayHours: parsed })
    } else {
      setHoursError('Enter a whole number between 1 and 24.')
      setHoursInput(String(settings.dayHours))
    }
  }

  const commitObsidian = () => {
    const clean = obsidianInput.trim()
    if (clean !== (settings.obsidianDir ?? '')) {
      onUpdate({ obsidianDir: clean })
    }
  }

  const pickObsidianFolder = async () => {
    if (!isTauriRuntime()) return
    try {
      const { open: openDialog } = await import('@tauri-apps/plugin-dialog')
      const picked = await openDialog({ directory: true, multiple: false })
      if (typeof picked === 'string') {
        setObsidianInput(picked)
        onUpdate({ obsidianDir: picked })
      }
    } catch (err) {
      onNotice?.(errorMessage(err))
    }
  }

  return (
    <ModalDialog
      open={open}
      title="Settings"
      onClose={onClose}
      footer={
        <button type="button" className="ghost-btn" onClick={onClose}>
          Done
        </button>
      }
    >
      <div className="settings-section">
        <div className="settings-label">Theme</div>
        <div className="segment" role="group" aria-label="Theme">
          {THEMES.map((mode) => (
            <button
              key={mode}
              type="button"
              className={settings.theme === mode ? 'active' : ''}
              aria-pressed={settings.theme === mode}
              onClick={() => onUpdate({ theme: mode })}
            >
              {mode}
            </button>
          ))}
        </div>

        <div className="settings-label">Surface</div>
        <div className="segment" role="group" aria-label="Surface">
          {SURFACES.map((mode) => (
            <button
              key={mode}
              type="button"
              className={surfaceMode === mode ? 'active' : ''}
              aria-pressed={surfaceMode === mode}
              onClick={() => onUpdate({ surface: mode })}
            >
              {mode}
            </button>
          ))}
        </div>

        <div className="settings-label">Density</div>
        <div className="segment" role="group" aria-label="Density">
          {DENSITIES.map((mode) => (
            <button
              key={mode}
              type="button"
              className={settings.density === mode ? 'active' : ''}
              aria-pressed={settings.density === mode}
              onClick={() => onUpdate({ density: mode })}
            >
              {mode}
            </button>
          ))}
        </div>
      </div>

      <div className="settings-section">
        <label className="settings-label" htmlFor="kf-day-hours">
          Daily capacity target
        </label>
        <div className="tool-row">
          <input
            id="kf-day-hours"
            type="number"
            min={1}
            max={24}
            className="row-input"
            style={{ width: 88 }}
            value={hoursInput}
            onChange={(e) => {
              setHoursInput(e.target.value)
              if (hoursError) setHoursError('')
            }}
            onBlur={commitHours}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault()
                commitHours()
              }
            }}
          />
          <span className="meta-text">
            {settings.dayHours}h/day · {settings.dayHours * 5}h/week workweek cap (1–24h)
          </span>
        </div>
        {hoursError && <div className="meta-pill error">{hoursError}</div>}
      </div>

      <div className="settings-section">
        <label className="settings-label" htmlFor="kf-obsidian-dir">
          Obsidian weekly review folder
        </label>
        <div className="shortcut-status">
          Default desktop export folder and allowed vault directory for MCP file exports.
        </div>
        <div className="tool-row">
          <input
            id="kf-obsidian-dir"
            type="text"
            className="row-input field-grow"
            value={obsidianInput}
            placeholder="/Users/you/Vault/Kuro Fetch"
            onChange={(e) => setObsidianInput(e.target.value)}
            onBlur={commitObsidian}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault()
                commitObsidian()
              }
            }}
          />
          {isTauriRuntime() && (
            <button type="button" className="ghost-btn" onClick={() => void pickObsidianFolder()}>
              Choose…
            </button>
          )}
          {obsidianInput && (
            <button
              type="button"
              className="ghost-btn"
              onClick={() => {
                setObsidianInput('')
                onUpdate({ obsidianDir: '' })
              }}
            >
              Clear
            </button>
          )}
        </div>
      </div>

      <SettingsAiSection open={open} settings={settings} onUpdate={onUpdate} onNotice={onNotice} />

      <div className="settings-section">
        <div className="settings-label">Backups &amp; Shortcut</div>
        <div className="tool-row">
          <button type="button" className="ghost-btn" onClick={onBackup}>
            Create SQLite Backup
          </button>
          <button type="button" className="ghost-btn" onClick={onExportJson}>
            Export JSON Snapshot
          </button>
        </div>
        {shortcutStatus && (
          <div className="shortcut-status">Quick capture hotkey: {shortcutStatus}</div>
        )}
      </div>
    </ModalDialog>
  )
}
