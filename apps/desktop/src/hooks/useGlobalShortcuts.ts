import { listen } from '@tauri-apps/api/event'
import { useEffect, useRef } from 'react'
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
export function useGlobalShortcuts(handlers: ShortcutHandlers) {
  const handlersRef = useRef(handlers)
  handlersRef.current = handlers

  useEffect(() => {
    if (!isTauriRuntime()) return
    let cancelled = false
    const unsubs: Array<() => void> = []
    const register = async (ev: string, fn: () => void) => {
      const u = await listen(ev, fn)
      if (cancelled) u()
      else unsubs.push(u)
    }
    void register('open-quick-capture', () => handlersRef.current.openCapture())
    void register('menu-sync-calendar', () => handlersRef.current.syncCalendar())
    void register('menu-export-review', () => handlersRef.current.exportReview())
    return () => {
      cancelled = true
      for (const u of unsubs) u()
    }
  }, [])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return
      if (document.querySelector('dialog[open]')) return
      const h = handlersRef.current
      const key = e.key.toLowerCase()
      if (key === '1') {
        e.preventDefault()
        h.selectView('today')
      } else if (key === '2') {
        e.preventDefault()
        h.selectView('week')
      } else if (key === 'k') {
        e.preventDefault()
        h.toggleSearch()
      } else if (key === ',') {
        e.preventDefault()
        h.openSettings()
      } else if (e.shiftKey && key === 'h') {
        e.preventDefault()
        h.openActivity()
      } else if (e.shiftKey && key === 'n') {
        e.preventDefault()
        h.openCapture()
      } else if (e.shiftKey && key === 'a') {
        e.preventDefault()
        h.openAsk()
      } else if (key === 'z') {
        const el = document.activeElement as HTMLElement | null
        if (el && (['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName) || el.isContentEditable)) {
          return
        }
        e.preventDefault()
        if (e.shiftKey) h.redo()
        else h.undo()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
}
