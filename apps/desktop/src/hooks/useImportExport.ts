import { useCallback } from 'react'
import { api, errorMessage, isTauriRuntime } from '../api'

// Owns calendar import, review/JSON export, and backup: native dialogs on desktop, previews in the browser.
export function useImportExport(
  currentWeekStart: () => string,
  refresh: (weekStart: string) => Promise<void>,
  showNotice: (msg: string) => void,
  getObsidianDir: () => string | null = () => null,
) {
  const syncCalendar = useCallback(async () => {
    const target = currentWeekStart()
    if (!target) return
    if (!isTauriRuntime()) {
      showNotice('Mac Calendar sync runs inside the Kuro Fetch desktop app')
      return
    }
    try {
      const res = await api.syncMacosCalendar(target)
      await refresh(target)
      showNotice(
        `Calendar synced: +${res.added} added, ${res.updated} updated, ${res.restored} restored, ${res.removedStale} removed`,
      )
    } catch (err) {
      showNotice(errorMessage(err))
    }
  }, [currentWeekStart, refresh, showNotice])

  const importIcs = useCallback(async () => {
    const target = currentWeekStart()
    if (!target || !isTauriRuntime()) return
    try {
      const { open: openDialog } = await import('@tauri-apps/plugin-dialog')
      const picked = await openDialog({
        multiple: false,
        filters: [{ name: 'Calendar (.ics)', extensions: ['ics'] }],
      })
      if (typeof picked !== 'string') return
      const res = await api.importIcsFile(target, picked)
      await refresh(target)
      showNotice(`Imported .ics: +${res.added} added, ${res.updated} updated, ${res.skipped} skipped`)
    } catch (err) {
      showNotice(errorMessage(err))
    }
  }, [currentWeekStart, refresh, showNotice])

  const exportReview = useCallback(async () => {
    const target = currentWeekStart()
    if (!target) return
    if (!isTauriRuntime()) {
      try {
        const digest = await api.mineWeekDigest(target)
        showNotice(`Preview digest ready (${digest.length} chars)`)
      } catch (err) {
        showNotice(errorMessage(err))
      }
      return
    }
    try {
      const { save: saveDialog } = await import('@tauri-apps/plugin-dialog')
      const folder = getObsidianDir()?.replace(/\/+$/, '')
      const picked = await saveDialog({
        defaultPath: folder ? `${folder}/${target} Week Review.md` : `${target} Week Review.md`,
        filters: [{ name: 'Markdown', extensions: ['md'] }],
      })
      if (typeof picked !== 'string') return
      const res = await api.exportWeekMarkdown(target, picked)
      showNotice(
        res.preservedNotes
          ? `Exported review to ${res.path} (preserved notes below summary)`
          : `Exported review to ${res.path}`,
      )
    } catch (err) {
      showNotice(errorMessage(err))
    }
  }, [currentWeekStart, getObsidianDir, showNotice])

  const backup = useCallback(async () => {
    try {
      const info = await api.createBackup()
      showNotice(`Backup saved (${Math.max(1, Math.round(info.bytes / 1024))} KB)`)
    } catch (err) {
      showNotice(errorMessage(err))
    }
  }, [showNotice])

  const exportJson = useCallback(
    async (weekStart: string) => {
      try {
        if (isTauriRuntime()) {
          const { save: saveDialog } = await import('@tauri-apps/plugin-dialog')
          const picked = await saveDialog({
            defaultPath: `kuro-fetch-snapshot-${weekStart || 'export'}.json`,
            filters: [{ name: 'JSON', extensions: ['json'] }],
          })
          if (typeof picked !== 'string') return
          const res = await api.exportJsonSnapshotTo(picked)
          showNotice(`Exported JSON snapshot to ${res.path} (${res.bytes} bytes)`)
        } else {
          const json = await api.exportJsonSnapshot()
          showNotice(`Preview JSON snapshot (${json.length} bytes)`)
        }
      } catch (err) {
        showNotice(errorMessage(err))
      }
    },
    [showNotice],
  )

  return { syncCalendar, importIcs, exportReview, backup, exportJson }
}
