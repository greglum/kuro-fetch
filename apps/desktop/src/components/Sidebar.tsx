import { useEffect, useState } from 'react'
import type { NavView, ThemeMode } from '../types'
import { KuroFetchMark } from './KuroFetchMark'
import { KuroSidebarPeek } from './KuroPup'

interface SidebarProps {
  activeView: NavView
  onSelectView: (view: NavView) => void
  onOpenCapture: () => void
  onOpenAsk: () => void
  onOpenSearch: () => void
  onOpenActivity: () => void
  onOpenGoals: () => void
  onOpenRoutines: () => void
  onOpenSettings: () => void
  goalsCount: number
  routinesCount: number
  backlogCount: number
  theme: ThemeMode
  onToggleTheme: () => void
}

const VIEW_ITEMS: readonly { id: NavView; label: string; kbd?: string }[] = [
  { id: 'today', label: 'Today', kbd: '⌘1' },
  { id: 'week', label: 'This Week', kbd: '⌘2' },
  { id: 'review', label: 'Review' },
  { id: 'workback', label: 'Workback' },
  { id: 'backlog', label: 'Backlog' },
  { id: 'archive', label: 'Archive' },
]

export function Sidebar({
  activeView,
  onSelectView,
  onOpenCapture,
  onOpenAsk,
  onOpenSearch,
  onOpenActivity,
  onOpenGoals,
  onOpenRoutines,
  onOpenSettings,
  goalsCount,
  routinesCount,
  backlogCount,
  theme,
  onToggleTheme,
}: SidebarProps) {
  const [systemDark, setSystemDark] = useState(
    () => typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: dark)').matches,
  )

  useEffect(() => {
    if (theme !== 'system' || typeof window === 'undefined') return
    const mq = window.matchMedia('(prefers-color-scheme: dark)')
    setSystemDark(mq.matches)
    const onChange = (e: MediaQueryListEvent) => setSystemDark(e.matches)
    mq.addEventListener('change', onChange)
    return () => mq.removeEventListener('change', onChange)
  }, [theme])

  const darkActive = theme === 'dark' || (theme === 'system' && systemDark)

  return (
    <aside className="sidebar">
      <div className="brand-row">
        <div className="brand">
          <KuroFetchMark size={24} />
          <span>Kuro Fetch</span>
        </div>
      </div>

      <nav aria-label="Main navigation">
        <div className="nav-group">
          <div className="nav-section-label">Views</div>
          <div className="nav-list">
            {VIEW_ITEMS.map((item) => {
              const isActive = activeView === item.id
              return (
                <button
                  key={item.id}
                  type="button"
                  className={`nav-item ${isActive ? 'active' : ''}`.trim()}
                  aria-current={isActive ? 'page' : undefined}
                  onClick={() => onSelectView(item.id)}
                >
                  <span className="nav-item-label">{item.label}</span>
                  {item.id === 'backlog' ? (
                    <span className="nav-count">{backlogCount}</span>
                  ) : (
                    item.kbd && <kbd>{item.kbd}</kbd>
                  )}
                </button>
              )
            })}
          </div>
        </div>

        <div className="nav-group" style={{ marginTop: 14 }}>
          <div className="nav-section-label">Tools</div>
          <div className="nav-list">
            <button type="button" className="nav-item" onClick={onOpenCapture}>
              <span className="nav-item-label">Quick Capture</span>
              <kbd>⇧⌘N</kbd>
            </button>
            <button type="button" className="nav-item" onClick={onOpenAsk}>
              <span className="nav-item-label">Ask Kuro</span>
              <kbd>⇧⌘A</kbd>
            </button>
            <button type="button" className="nav-item" onClick={onOpenSearch}>
              <span className="nav-item-label">Search</span>
              <kbd>⌘K</kbd>
            </button>
            <button type="button" className="nav-item" onClick={onOpenActivity}>
              <span className="nav-item-label">Activity</span>
              <kbd>⇧⌘H</kbd>
            </button>
            <button type="button" className="nav-item" onClick={onOpenGoals}>
              <span className="nav-item-label">Goals</span>
              <span className="nav-count">{goalsCount}</span>
            </button>
            <button type="button" className="nav-item" onClick={onOpenRoutines}>
              <span className="nav-item-label">Routines</span>
              <span className="nav-count">{routinesCount}</span>
            </button>
          </div>
        </div>
      </nav>

      <div className="sidebar-bottom">
        <KuroSidebarPeek />
        <div className="sidebar-foot">
          <button
            type="button"
            className="ghost-btn sidebar-settings-btn"
            onClick={onOpenSettings}
            title="Settings (⌘,)"
          >
            <span>Settings</span>
            <span className="kbd-hint">⌘,</span>
          </button>
          <button
            type="button"
            className="ghost-btn"
            onClick={onToggleTheme}
            aria-label={darkActive ? 'Switch to light theme' : 'Switch to dark theme'}
            title={darkActive ? 'Switch to light theme' : 'Switch to dark theme'}
          >
            {darkActive ? 'Light' : 'Dark'}
          </button>
        </div>
      </div>
    </aside>
  )
}
