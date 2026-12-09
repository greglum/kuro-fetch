import { useEffect, useRef, useState } from 'react'
import { api } from '../api'
import type { SearchHit } from '../types'
import { ModalDialog } from './ModalDialog'
import { KuroPup } from './KuroPup'
import { plainTextFromMarkdown } from './markdown'

interface SearchPaletteProps {
  open: boolean
  onClose: () => void
  onSelectWeek: (weekStart: string) => void
  onSelectBacklog: () => void
}

export function SearchPalette({
  open,
  onClose,
  onSelectWeek,
  onSelectBacklog,
}: SearchPaletteProps) {
  const [query, setQuery] = useState('')
  const [hits, setHits] = useState<SearchHit[]>([])
  const seqRef = useRef(0)

  useEffect(() => {
    if (!open) {
      seqRef.current += 1
      setQuery('')
      setHits([])
      return
    }
    const seq = ++seqRef.current
    const timer = window.setTimeout(() => {
      if (!query.trim()) {
        if (seq === seqRef.current) setHits([])
        return
      }
      void api
        .searchBlocks(query)
        .then((res) => {
          if (seq === seqRef.current) setHits(res)
        })
        .catch(() => {
          if (seq === seqRef.current) setHits([])
        })
    }, 120)
    return () => window.clearTimeout(timer)
  }, [open, query])

  return (
    <ModalDialog open={open} title="Search items" onClose={onClose}>
      <input
        className="palette-input"
        autoFocus
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder="Search tasks and notes across weeks…"
        aria-label="Search tasks and notes across weeks"
      />
      <ul className="palette-list">
        {hits.map((hit) => (
          <li key={hit.blockId}>
            <button
              type="button"
              className="palette-item"
              onClick={() => {
                if (hit.weekStart === 'icebox' || hit.weekStart === 'backlog' || hit.weekStart === '1970-01-05') {
                  onSelectBacklog()
                } else {
                  onSelectWeek(hit.weekStart)
                }
                onClose()
              }}
            >
              <span className={hit.done ? 'done-text' : ''}>{plainTextFromMarkdown(hit.textMd)}</span>
              <span className="palette-meta">
                {hit.weekStart === '1970-01-05' || hit.weekStart === 'icebox' ? 'backlog' : hit.weekStart} · {hit.dayKey}
              </span>
            </button>
          </li>
        ))}
        {query.trim() && hits.length === 0 && (
          <li className="palette-empty kf-empty-pup">
            <KuroPup mood="puzzled" width={48} />
            <span>No matching items.</span>
          </li>
        )}
      </ul>
    </ModalDialog>
  )
}
