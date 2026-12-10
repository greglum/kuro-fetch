import { useMemo, useState, type DragEvent, type FormEvent } from 'react'
import { DAY_CARD_LABELS } from '../domain'
import type { Block, BlockKind, DayBucket, DayKey, Goal } from '../types'
import { BlockRow, BLOCK_MIME, type DropHint } from './BlockRow'
import { formatMinutes } from './markdown'

interface DayCardProps {
  bucket: DayBucket
  dateLabel: string
  isToday: boolean
  dayCapacityMinutes: number
  goals: Goal[]
  goalMap?: Map<string, Goal>
  draggingId: string | null
  draggingKind: BlockKind | null
  dropHint: DropHint | null
  shelfClass?: string
  onAdd: (dayKey: DayKey, kind: BlockKind, textMd: string) => void
  onToggle: (id: string) => void
  onSaveText: (id: string, textMd: string) => void
  onDelete: (id: string) => void
  onSendToBacklog: (id: string) => void
  onAssignGoal: (id: string, goalId: string | null) => void
  onDragStart: (id: string, kind: BlockKind) => void
  onDragEnd: () => void
  onDragRowOver: (targetId: string, pos: 'before' | 'after') => void
  onClearDropHint: () => void
  onMoveBlock: (blockId: string, targetDay: DayKey, beforeBlockId: string | null) => void
}

export function DayCard({
  bucket,
  dateLabel,
  isToday,
  dayCapacityMinutes,
  goals,
  goalMap: propGoalMap,
  draggingId,
  draggingKind,
  dropHint,
  shelfClass = '',
  onAdd,
  onToggle,
  onSaveText,
  onDelete,
  onSendToBacklog,
  onAssignGoal,
  onDragStart,
  onDragEnd,
  onDragRowOver,
  onClearDropHint,
  onMoveBlock,
}: DayCardProps) {
  const [draft, setDraft] = useState('')
  const [dragOver, setDragOver] = useState(false)

  const goalMap = useMemo(
    () => propGoalMap ?? new Map(goals.map((g) => [g.id, g])),
    [propGoalMap, goals],
  )
  const isWeekday = !['weekend', 'notes'].includes(bucket.dayKey)
  const overloaded = isWeekday && bucket.plannedMinutes > dayCapacityMinutes

  const events = bucket.blocks.filter((b) => b.kind === 'event')
  const workItems = bucket.blocks.filter((b) => b.kind !== 'event')
  const meetingMinutes = events.reduce((sum, b) => sum + (b.minutes ?? 0), 0)
  const taskMinutes = Math.max(0, bucket.plannedMinutes - meetingMinutes)
  const capBase = Math.max(dayCapacityMinutes, 1)
  const meetingPct = Math.min(100, Math.round((meetingMinutes / capBase) * 100))
  const taskPct = Math.min(100 - meetingPct, Math.round((taskMinutes / capBase) * 100))

  const submit = (e: FormEvent) => {
    e.preventDefault()
    const raw = draft.trim()
    if (!raw) return
    let kind: BlockKind = bucket.dayKey === 'notes' ? 'text' : 'todo'
    let text = raw
    if (raw.startsWith('- ') || raw.startsWith('[] ')) {
      kind = 'todo'
      text = raw.replace(/^(-|\[\])\s+/, '')
    } else if (raw.startsWith('@ ')) {
      kind = 'event'
      text = raw.slice(2)
    } else if (raw.startsWith('· ')) {
      kind = 'text'
      text = raw.slice(2)
    }
    if (!text.trim()) return
    onAdd(bucket.dayKey, kind, text.trim())
    setDraft('')
  }

  const handleDragOver = (e: DragEvent) => {
    if (!e.dataTransfer.types.includes(BLOCK_MIME) && !draggingId) return
    e.preventDefault()
    if (!dragOver) setDragOver(true)
    if (!(e.target instanceof Element && e.target.closest('.block-row'))) {
      onClearDropHint()
    }
  }

  const handleDrop = (e: DragEvent) => {
    if (!e.dataTransfer.types.includes(BLOCK_MIME) && !draggingId) return
    e.preventDefault()
    setDragOver(false)
    const id = e.dataTransfer.getData(BLOCK_MIME) || draggingId
    if (id) onMoveBlock(id, bucket.dayKey, null)
    onDragEnd()
  }

  const handleDropOnRow = (
    targetId: string,
    pos: 'before' | 'after',
    dataTransferId: string | null,
  ) => {
    setDragOver(false)
    const id = dataTransferId || draggingId
    onDragEnd()
    if (!id || id === targetId) return
    const targetBlock = bucket.blocks.find((b) => b.id === targetId)
    const list = targetBlock?.kind === 'event' ? events : workItems
    const idx = list.findIndex((b) => b.id === targetId)
    if (idx < 0) {
      onMoveBlock(id, bucket.dayKey, null)
      return
    }
    const anchor =
      pos === 'before' ? list[idx].id : list[idx + 1] ? list[idx + 1].id : null
    if (anchor === id) return
    onMoveBlock(id, bucket.dayKey, anchor)
  }

  const handleKeyboardStep = (list: Block[], blockId: string, dir: -1 | 1) => {
    const idx = list.findIndex((b) => b.id === blockId)
    if (idx < 0) return
    const targetIdx = idx + dir
    if (targetIdx < 0 || targetIdx >= list.length) return
    if (dir === -1) {
      onMoveBlock(blockId, bucket.dayKey, list[targetIdx].id)
    } else {
      const nextAfter = list[targetIdx + 1]?.id ?? null
      onMoveBlock(blockId, bucket.dayKey, nextAfter)
    }
  }

  const renderRow = (block: Block, list: Block[]) => (
    <BlockRow
      key={block.id}
      block={block}
      goal={block.goalId ? (goalMap.get(block.goalId) ?? null) : null}
      goals={goals}
      draggingKind={draggingKind}
      dropHint={dropHint}
      onToggle={onToggle}
      onSaveText={onSaveText}
      onDelete={onDelete}
      onSendToIcebox={onSendToBacklog}
      onAssignGoal={onAssignGoal}
      onMoveToDay={(id, targetDay) => onMoveBlock(id, targetDay, null)}
      onKeyboardStep={(id, dir) => handleKeyboardStep(list, id, dir)}
      onDragStart={onDragStart}
      onDragEnd={onDragEnd}
      onDragRowOver={onDragRowOver}
      onClearDropHint={onClearDropHint}
      onDropOnRow={handleDropOnRow}
    />
  )

  return (
    <section
      className={`day-card ${shelfClass} ${isToday ? 'today' : ''} ${dragOver ? 'drag-over' : ''}`.trim()}
      onDragOver={handleDragOver}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDragOver(false)
      }}
      onDrop={handleDrop}
      aria-label={DAY_CARD_LABELS[bucket.dayKey]}
    >
      <header className="day-head">
        <div className="day-head-top">
          <span className="day-name">{DAY_CARD_LABELS[bucket.dayKey]}</span>
          {isWeekday ? (
            <span className={overloaded ? 'meta-pill over' : 'meta-text'}>
              {formatMinutes(bucket.plannedMinutes)} / {formatMinutes(dayCapacityMinutes)}
            </span>
          ) : (
            bucket.plannedMinutes > 0 && (
              <span className="meta-text">{formatMinutes(bucket.plannedMinutes)}</span>
            )
          )}
        </div>
        {dateLabel && (
          <div className="day-head-meta">
            <span className="day-date-badge">{dateLabel}</span>
          </div>
        )}
      </header>

      {isWeekday && (
        <div
          className={`day-cap-track ${overloaded ? 'over' : ''}`.trim()}
          role="img"
          aria-label={`Daily capacity: meetings ${formatMinutes(meetingMinutes)}, tasks ${formatMinutes(taskMinutes)}, target ${formatMinutes(dayCapacityMinutes)}`}
          title={`Meetings ${formatMinutes(meetingMinutes)}, tasks ${formatMinutes(taskMinutes)}`}
        >
          {meetingPct > 0 && (
            <div className="day-cap-seg meetings" style={{ width: `${meetingPct}%` }} />
          )}
          {taskPct > 0 && (
            <div className="day-cap-seg tasks" style={{ width: `${taskPct}%` }} />
          )}
        </div>
      )}

      <div className="day-blocks-area">
        {events.length > 0 && (
          <>
            <div className="day-subhead">Schedule</div>
            <ul className="block-list schedule-list">
              {events.map((block) => renderRow(block, events))}
            </ul>
            {workItems.length > 0 && <div className="day-subhead">Tasks</div>}
          </>
        )}
        <ul className="block-list">{workItems.map((block) => renderRow(block, workItems))}</ul>
      </div>

      <form className="add-form" onSubmit={submit}>
        <input
          className="add-input"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          placeholder={bucket.dayKey === 'notes' ? '+ Add note…' : '+ Add task (e.g. 45m)'}
          aria-label={`Add item to ${DAY_CARD_LABELS[bucket.dayKey]}`}
        />
      </form>
    </section>
  )
}
