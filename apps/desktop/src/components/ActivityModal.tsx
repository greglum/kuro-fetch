import { useCallback, useEffect, useRef, useState } from 'react'
import { formatActorLabel, isAiActor } from '../aiActors'
import { api } from '../api'
import type { ActivityEntry } from '../types'
import { InlineMarkdown } from './InlineMarkdown'
import { ModalDialog } from './ModalDialog'

interface ActivityModalProps {
  open: boolean
  dataVersion: number
  initialFilter?: ActorFilter
  onClose: () => void
  onChanged: () => Promise<void>
  onNotice: (msg: string) => void
}

export type ActorFilter = 'all' | 'desktop' | 'mcp'

function formatActivityTime(raw: string): string {
  const hlc = /^(\d{13})-\d+$/.exec(raw.trim())
  const date = hlc ? new Date(Number(hlc[1])) : new Date(raw)
  if (Number.isNaN(date.getTime())) return raw.slice(0, 19).replace('T', ' ')
  return date.toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
  })
}

export function ActivityModal({
  open,
  dataVersion,
  initialFilter,
  onClose,
  onChanged,
  onNotice,
}: ActivityModalProps) {
  const [entries, setEntries] = useState<ActivityEntry[]>([])
  const [filter, setFilter] = useState<ActorFilter>(initialFilter ?? 'all')
  const [loading, setLoading] = useState(false)
  const [busySeq, setBusySeq] = useState<number | null>(null)
  const loadSeqRef = useRef(0)

  const load = useCallback(async () => {
    const seq = ++loadSeqRef.current
    setLoading(true)
    try {
      const next = await api.listActivity(50)
      if (seq === loadSeqRef.current) setEntries(next)
    } catch (err) {
      if (seq === loadSeqRef.current) onNotice(err instanceof Error ? err.message : String(err))
    } finally {
      if (seq === loadSeqRef.current) setLoading(false)
    }
  }, [onNotice])

  useEffect(() => {
    if (open) {
      if (initialFilter) setFilter(initialFilter)
      void load()
    } else loadSeqRef.current += 1
  }, [open, dataVersion, initialFilter, load])

  const revert = async (seq: number) => {
    setBusySeq(seq)
    try {
      const label = await api.undoActivityEntry(seq)
      await onChanged()
      await load()
      onNotice(`Reverted: ${label}`)
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err))
    } finally {
      setBusySeq(null)
    }
  }

  const visible = entries.filter((e) => {
    if (filter === 'all') return true
    if (filter === 'mcp') return isAiActor(e.actor)
    return e.actor.trim().toLowerCase() === 'desktop'
  })

  return (
    <ModalDialog
      open={open}
      title="Activity Log"
      onClose={onClose}
      footer={
        <>
          <button type="button" className="ghost-btn" onClick={() => void load()} disabled={loading}>
            Refresh
          </button>
          <button type="button" className="ghost-btn" onClick={onClose}>
            Done
          </button>
        </>
      }
    >
      <div className="segment" role="group" aria-label="Filter activity by actor">
        {(
          [
            ['all', 'All'],
            ['desktop', 'Desktop'],
            ['mcp', 'AI'],
          ] as const
        ).map(([id, label]) => (
          <button
            key={id}
            type="button"
            className={filter === id ? 'active' : ''}
            aria-pressed={filter === id}
            onClick={() => setFilter(id)}
          >
            {label}
          </button>
        ))}
      </div>

      {loading && entries.length === 0 ? (
        <div className="loading">Loading activity…</div>
      ) : (
        <ul className="goal-list" style={{ marginTop: 0 }}>
          {visible.map((entry) => {
            const aiActor = isAiActor(entry.actor)
            const actorLabel = formatActorLabel(entry.actor)
            return (
              <li key={entry.seq} className={`activity-row ${entry.undone ? 'undone' : ''}`.trim()}>
                <div style={{ minWidth: 0, flex: 1 }}>
                  <div className="tool-row" style={{ gap: 6 }}>
                    <span className={aiActor ? 'actor-badge mcp' : 'actor-badge'}>
                      {actorLabel}
                    </span>
                    <strong>{entry.label}</strong>
                    {entry.blockCount > 1 && (
                      <span className="meta-text">({entry.blockCount} items)</span>
                    )}
                  </div>
                  <div style={{ marginTop: 3 }}>
                    <InlineMarkdown textMd={entry.summary} />
                  </div>
                  <div className="row-meta">
                    <span className="meta-text">{formatActivityTime(entry.createdAt)}</span>
                    {entry.undone && <span className="meta-pill carry">Reverted</span>}
                    {!entry.undone && !entry.reversible && (
                      <span className="meta-text">Superseded by newer edit</span>
                    )}
                  </div>
                </div>
                {!entry.undone && entry.reversible && (
                  <button
                    type="button"
                    className="ghost-btn"
                    disabled={busySeq === entry.seq}
                    onClick={() => void revert(entry.seq)}
                  >
                    Revert
                  </button>
                )}
              </li>
            )
          })}
          {visible.length === 0 && (
            <li className="palette-empty">No matching activity entries yet.</li>
          )}
        </ul>
      )}
    </ModalDialog>
  )
}
