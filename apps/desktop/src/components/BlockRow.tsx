import { useState, type DragEvent, type KeyboardEvent } from 'react'
import { countLabel, DAY_KEYS, DAY_SHORT_LABELS, goalHueColor } from '../domain'
import type { Block, BlockKind, DayKey, Goal } from '../types'
import { InlineMarkdown } from './InlineMarkdown'
import { formatMinutes, plainTextFromMarkdown } from './markdown'

export const BLOCK_MIME = 'application/x-kuro-fetch-block'

export interface DropHint {
  targetId: string
  pos: 'before' | 'after'
}

interface BlockRowProps {
  block: Block
  goal: Goal | null
  goals: Goal[]
  draggingKind: BlockKind | null
  dropHint: DropHint | null
  onToggle: (id: string) => void
  onSaveText: (id: string, textMd: string) => void
  onDelete: (id: string) => void
  onSendToIcebox: (id: string) => void
  onAssignGoal: (id: string, goalId: string | null) => void
  onMoveToDay: (id: string, targetDay: DayKey) => void
  onKeyboardStep: (blockId: string, dir: -1 | 1) => void
  onDragStart: (blockId: string, kind: BlockKind) => void
  onDragEnd: () => void
  onDragRowOver: (targetId: string, pos: 'before' | 'after') => void
  onClearDropHint: () => void
  onDropOnRow: (targetId: string, pos: 'before' | 'after', draggedId: string | null) => void
}

export function BlockRow({
  block,
  goal,
  goals,
  draggingKind,
  dropHint,
  onToggle,
  onSaveText,
  onDelete,
  onSendToIcebox,
  onAssignGoal,
  onMoveToDay,
  onKeyboardStep,
  onDragStart,
  onDragEnd,
  onDragRowOver,
  onClearDropHint,
  onDropOnRow,
}: BlockRowProps) {
  const [editing, setEditing] = useState(false)
  const [draft, setDraft] = useState(block.textMd)
  const plainText = plainTextFromMarkdown(block.textMd)
  const hintId = `reorder-hint-${block.id}`

  const beginEdit = () => {
    setDraft(block.textMd)
    setEditing(true)
  }

  const commit = () => {
    setEditing(false)
    const clean = draft.trim()
    if (!clean) {
      setDraft(block.textMd)
      return
    }
    if (clean !== block.textMd) onSaveText(block.id, clean)
  }

  const onInputKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault()
      commit()
    } else if (e.key === 'Escape') {
      setDraft(block.textMd)
      setEditing(false)
    }
  }

  const onRowKeyDown = (e: KeyboardEvent<HTMLLIElement>) => {
    if (editing || !e.altKey) return
    if (e.target instanceof HTMLSelectElement) return
    if (e.key === 'ArrowUp') {
      e.preventDefault()
      onKeyboardStep(block.id, -1)
    } else if (e.key === 'ArrowDown') {
      e.preventDefault()
      onKeyboardStep(block.id, 1)
    }
  }

  const cycleGoal = () => {
    if (goals.length === 0) return
    if (!block.goalId) {
      onAssignGoal(block.id, goals[0].id)
      return
    }
    const idx = goals.findIndex((g) => g.id === block.goalId)
    const next = idx >= 0 && idx + 1 < goals.length ? goals[idx + 1].id : null
    onAssignGoal(block.id, next)
  }

  const computePos = (e: DragEvent<HTMLLIElement>): 'before' | 'after' => {
    const rect = e.currentTarget.getBoundingClientRect()
    return e.clientY - rect.top < rect.height / 2 ? 'before' : 'after'
  }

  const sameSection =
    draggingKind !== null && (draggingKind === 'event') === (block.kind === 'event')

  const dropClass =
    dropHint?.targetId === block.id
      ? dropHint.pos === 'before'
        ? 'drop-before'
        : 'drop-after'
      : ''

  return (
    <li
      className={`block-row ${block.done ? 'done' : ''} ${block.kind === 'event' ? 'event' : ''} ${dropClass}`.trim()}
      aria-describedby={hintId}
      draggable={!editing}
      onKeyDown={onRowKeyDown}
      onDragStart={(e) => {
        e.dataTransfer.setData(BLOCK_MIME, block.id)
        e.dataTransfer.effectAllowed = 'move'
        onDragStart(block.id, block.kind)
      }}
      onDragEnd={onDragEnd}
      onDragOver={(e) => {
        if (!e.dataTransfer.types.includes(BLOCK_MIME)) return
        if (!sameSection) {
          onClearDropHint()
          return
        }
        e.preventDefault()
        e.stopPropagation()
        onDragRowOver(block.id, computePos(e))
      }}
      onDrop={(e) => {
        if (!e.dataTransfer.types.includes(BLOCK_MIME) || !sameSection) return
        e.preventDefault()
        e.stopPropagation()
        const dragged = e.dataTransfer.getData(BLOCK_MIME) || null
        onDropOnRow(block.id, computePos(e), dragged)
      }}
    >
      <span id={hintId} className="sr-only">
        Press Alt+Up or Alt+Down to reorder
      </span>
      {block.kind === 'todo' ? (
        <button
          type="button"
          role="checkbox"
          className={`check ${block.done ? 'checked' : ''}`}
          aria-checked={block.done}
          aria-label={`Done: ${plainText}`}
          onClick={() => onToggle(block.id)}
        >
          {block.done && (
            <svg width="10" height="10" viewBox="0 0 12 12" fill="none" aria-hidden="true">
              <path
                d="M2.2 6.3L4.8 8.9L9.8 3.3"
                stroke="currentColor"
                strokeWidth="1.8"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          )}
        </button>
      ) : (
        <span className="row-marker" aria-hidden="true">
          {block.kind === 'event' ? '•' : '·'}
        </span>
      )}

      <div className="row-body">
        {editing ? (
          <input
            className="row-input"
            value={draft}
            autoFocus
            aria-label="Edit item text"
            onChange={(e) => setDraft(e.target.value)}
            onBlur={commit}
            onKeyDown={onInputKeyDown}
          />
        ) : (
          <div className="row-text" onClick={beginEdit}>
            <InlineMarkdown textMd={block.textMd} />
          </div>
        )}

        <div className="row-meta">
          {block.minutes != null && block.minutes > 0 && (
            <span className="meta-text">{formatMinutes(block.minutes)}</span>
          )}
          {block.carries > 0 && (
            <span className="meta-pill carry" title={`Carried over ${countLabel(block.carries, 'week')}`}>
              ↻{block.carries}
            </span>
          )}
          {goal && (
            <button
              type="button"
              className="goal-chip"
              style={{ '--goal-hue': goalHueColor(goal.hue) } as React.CSSProperties}
              title="Click to cycle goal link"
              onClick={cycleGoal}
            >
              {goal.name}
            </button>
          )}
        </div>
      </div>

      <div className="row-actions">
        <select
          className="row-day-select"
          aria-label={`Move ${plainText} to day`}
          value={block.dayKey}
          onChange={(e) => {
            const nextDay = e.target.value as DayKey
            if (nextDay !== block.dayKey) onMoveToDay(block.id, nextDay)
          }}
        >
          {DAY_KEYS.map((k) => (
            <option key={k} value={k}>
              {DAY_SHORT_LABELS[k]}
            </option>
          ))}
        </select>
        <button
          type="button"
          className="icon-btn"
          title="Edit text"
          aria-label={`Edit ${plainText}`}
          onClick={beginEdit}
        >
          <svg width="11" height="11" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <path
              d="M11.5 2.5L13.5 4.5L5.2 12.8L2.5 13.5L3.2 10.8L11.5 2.5Z"
              stroke="currentColor"
              strokeWidth="1.4"
              strokeLinejoin="round"
            />
          </svg>
        </button>
        {goals.length > 0 && !goal && (
          <button
            type="button"
            className="icon-btn"
            title="Link to goal"
            aria-label={`Link ${plainText} to goal`}
            onClick={cycleGoal}
          >
            #
          </button>
        )}
        <button
          type="button"
          className="icon-btn"
          title="Move to Backlog"
          aria-label={`Move ${plainText} to Backlog`}
          onClick={() => onSendToIcebox(block.id)}
        >
          <svg width="11" height="11" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <path
              d="M2.5 5.5L8 2.5L13.5 5.5V10.5L8 13.5L2.5 10.5V5.5Z"
              stroke="currentColor"
              strokeWidth="1.4"
              strokeLinejoin="round"
            />
            <path d="M2.5 5.5L8 8.5L13.5 5.5M8 8.5V13.5" stroke="currentColor" strokeWidth="1.4" />
          </svg>
        </button>
        <button
          type="button"
          className="icon-btn danger"
          title="Delete block"
          aria-label={`Delete ${plainText}`}
          onClick={() => onDelete(block.id)}
        >
          ×
        </button>
      </div>
    </li>
  )
}
