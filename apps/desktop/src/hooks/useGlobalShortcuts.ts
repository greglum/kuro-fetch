import { listen } from '@tauri-apps/api/event'
import { useEffect } from 'react'
import { isTauriRuntime } from '../api'
import type { NavView } from '../types'

interface ShortcutHandlers {
  toggleSearch: () => unknown
  openCapture: () => unknown
  openAsk: () => unknown
  openActivity: () => unknown
  openSettings: () => unknown
  selectView: (view: NavView) => unknown
  undo: () => unknown
  redo: () => unknown
  syncCalendar: () => unknown
  exportReview: () => unknown
}

// Owns app-wide entry points: Cmd/Ctrl key chords in the window and native menu or global-shortcut events.
export function useGlobalShortcuts({
  toggleSearch,
  openCapture,
  openAsk,
  openActivity,
  openSettings,
  selectView,
  undo,
  redo,
  syncCalendar,
  exportReview,
}: ShortcutHandlers) {
  useEffect(() => {
    if (!isTauriRuntime()) return
    let cancelled = false
    const unsubs: Array<() => void> = []
    const register = async (ev: string, fn: () => void) => {
      const u = await listen(ev, fn)
      if (cancelled) u()
      else unsubs.push(u)
    }
    void register('open-quick-capture', openCapture)
    void register('menu-sync-calendar', syncCalendar)
    void register('menu-export-review', exportReview)
    return () => {
      cancelled = true
      for (const u of unsubs) u()
    }
  }, [openCapture, syncCalendar, exportReview])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return
      if (document.querySelector('dialog[open]')) return
      const key = e.key.toLowerCase()
      if (key === '1') {
        e.preventDefault()
        selectView('today')
      } else if (key === '2') {
        e.preventDefault()
        selectView('week')
      } else if (key === 'k') {
        e.preventDefault()
        toggleSearch()
      } else if (key === ',') {
        e.preventDefault()
        openSettings()
      } else if (e.shiftKey && key === 'h') {
        e.preventDefault()
        openActivity()
      } else if (e.shiftKey && key === 'n') {
        e.preventDefault()
        openCapture()
      } else if (e.shiftKey && key === 'a') {
        e.preventDefault()
        openAsk()
      } else if (key === 'z') {
        const el = document.activeElement as HTMLElement | null
        if (el && (['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName) || el.isContentEditable)) {
          return
        }
        e.preventDefault()
        if (e.shiftKey) redo()
        else undo()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [toggleSearch, openCapture, openAsk, openActivity, openSettings, selectView, undo, redo])
}
