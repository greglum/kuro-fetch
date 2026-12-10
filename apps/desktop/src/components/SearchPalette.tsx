import { useEffect, useRef, useState } from 'react'
import { api } from '../api'
import type { SearchHit } from '../types'
import { KuroPup } from './KuroPup'
import { ModalDialog } from './ModalDialog'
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
  const [settledQuery, setSettledQuery] = useState('')
  const [hits, setHits] = useState<SearchHit[]>([])
  const seqRef = useRef(0)

  useEffect(() => {
    if (!open) {
      seqRef.current += 1
      setQuery('')
      setSettledQuery('')
      setHits([])
      return
    }
    const seq = ++seqRef.current
    const trimmed = query.trim()
    const timer = window.setTimeout(() => {
      if (!trimmed) {
        if (seq === seqRef.current) {
          setHits([])
          setSettledQuery('')
        }
        return
      }
      void api
        .searchBlocks(query)
        .then((res) => {
          if (seq === seqRef.current) {
            setHits(res)
            setSettledQuery(trimmed)
          }
        })
        .catch(() => {
          if (seq === seqRef.current) {
            setHits([])
            setSettledQuery(trimmed)
          }
        })
    }, 120)
    return () => {
      seqRef.current += 1
      window.clearTimeout(timer)
    }
  }, [open, query])

  const showEmpty = settledQuery === query.trim() && settledQuery.length > 0 && hits.length === 0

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
                if (
                  hit.weekStart === 'icebox' ||
                  hit.weekStart === 'backlog' ||
                  hit.weekStart === '1970-01-05'
                ) {
                  onSelectBacklog()
                } else {
                  onSelectWeek(hit.weekStart)
                }
                onClose()
              }}
            >
              <span className={hit.done ? 'done-text' : ''}>{plainTextFromMarkdown(hit.textMd)}</span>
              <span className="palette-meta">
                {hit.weekStart === '1970-01-05' || hit.weekStart === 'icebox' ? 'backlog' : hit.weekStart} ·{' '}
                {hit.dayKey}
              </span>
            </button>
          </li>
        ))}
        {showEmpty && (
          <li className="palette-empty kf-empty-pup">
            <KuroPup mood="puzzled" width={48} />
            <span>No matching items.</span>
          </li>
        )}
      </ul>
    </ModalDialog>
  )
}
