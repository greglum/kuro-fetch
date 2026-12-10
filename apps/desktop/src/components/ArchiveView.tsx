import { useEffect, useState } from 'react'
import { api } from '../api'
import { countLabel } from '../domain'
import type { ArchiveWeekSummary } from '../types'
import { KuroPup } from './KuroPup'
import { formatMinutes } from './markdown'

interface ArchiveViewProps {
  currentWeekStart: string
  onOpenWeek: (weekStart: string) => void
  onNotice: (msg: string) => void
}

export function ArchiveView({ currentWeekStart, onOpenWeek, onNotice }: ArchiveViewProps) {
  const [weeks, setWeeks] = useState<ArchiveWeekSummary[]>([])
  const [loading, setLoading] = useState(true)

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    void api
      .listArchivedWeeks(currentWeekStart)
      .then((list) => {
        if (!cancelled) setWeeks(list)
      })
      .catch((err) => {
        if (!cancelled) onNotice(err instanceof Error ? err.message : String(err))
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [currentWeekStart, onNotice])

  return (
    <section className="backlog-view" aria-label="Archived Weeks">
      <header className="week-head">
        <div>
          <h1 className="week-title">Archive</h1>
        </div>
        <div className="week-meta">{countLabel(weeks.length, 'past week')}</div>
      </header>

      {loading ? (
        <div className="loading">Loading archive…</div>
      ) : (
        <ul className="archive-list">
          {weeks.map((w) => (
            <li key={w.weekId} className="archive-row">
              <div>
                <div>
                  <strong>Week of {w.startDate}</strong>
                </div>
                <div className="palette-meta">
                  {w.intention ? w.intention : 'No objective recorded'}
                </div>
                <div className="row-meta">
                  <span className="meta-text">{w.doneCount} done</span>
                  <span className="meta-text">{w.openCount} open</span>
                  <span className="meta-text">{formatMinutes(w.plannedMinutes)} planned</span>
                </div>
              </div>
              <button
                type="button"
                className="ghost-btn"
                aria-label={`Open week of ${w.startDate}`}
                onClick={() => onOpenWeek(w.startDate)}
              >
                Open Week
              </button>
            </li>
          ))}
          {weeks.length === 0 && (
            <li className="palette-empty kf-empty-pup">
              <KuroPup mood="resting" width={52} />
              <span>No archived weeks before {currentWeekStart}.</span>
            </li>
          )}
        </ul>
      )}
    </section>
  )
}
