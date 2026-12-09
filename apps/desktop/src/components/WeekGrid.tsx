import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { addLocalDays, parseIsoLocal, sameLocalDate } from '../domain'
import type { BlockKind, DayBucket, DayKey, UndoStatus, WeekView } from '../types'
import type { DropHint } from './BlockRow'
import { DayCard } from './DayCard'
import { formatMinutes } from './markdown'

const WEEKDAY_OFFSETS: Partial<Record<DayKey, number>> = {
  mon: 0,
  tue: 1,
  wed: 2,
  thu: 3,
  fri: 4,
  weekend: 5,
}
const WEEKDAY_KEYS: DayKey[] = ['mon', 'tue', 'wed', 'thu', 'fri']

interface WeekGridProps {
  week: WeekView
  undoStatus: UndoStatus
  onShiftWeek: (delta: number) => void
  onJumpToday: () => void
  onSaveIntention: (intention: string) => void
  onRollover: () => void
  onSyncCalendar: () => void
  onImportIcs: () => void
  onExportReview: () => void
  onUndo: () => void
  onRedo: () => void
  onAddBlock: (dayKey: DayKey, kind: BlockKind, textMd: string) => void
  onToggleTodo: (id: string) => void
  onSaveBlockText: (id: string, textMd: string) => void
  onDeleteBlock: (id: string) => void
  onSendToBacklog: (id: string) => void
  onAssignGoal: (id: string, goalId: string | null) => void
  onMoveBlock: (id: string, targetDay: DayKey, beforeBlockId: string | null) => void
}

export function WeekGrid({
  week,
  undoStatus,
  onShiftWeek,
  onJumpToday,
  onSaveIntention,
  onRollover,
  onSyncCalendar,
  onImportIcs,
  onExportReview,
  onUndo,
  onRedo,
  onAddBlock,
  onToggleTodo,
  onSaveBlockText,
  onDeleteBlock,
  onSendToBacklog,
  onAssignGoal,
  onMoveBlock,
}: WeekGridProps) {
  const [intention, setIntention] = useState(week.intention)
  const [draggingId, setDraggingId] = useState<string | null>(null)
  const [draggingKind, setDraggingKind] = useState<BlockKind | null>(null)
  const [dropHint, setDropHint] = useState<DropHint | null>(null)
  const [actionsOpen, setActionsOpen] = useState(false)
  const actionsWrapRef = useRef<HTMLDivElement>(null)
  const actionsToggleRef = useRef<HTMLButtonElement>(null)
  const actionsMenuId = useId()

  useEffect(() => {
    setIntention(week.intention)
  }, [week.id, week.intention])

  useEffect(() => {
    if (!actionsOpen) return
    const onPointerDown = (e: PointerEvent) => {
      if (actionsWrapRef.current && !actionsWrapRef.current.contains(e.target as Node)) {
        setActionsOpen(false)
      }
    }
    window.addEventListener('pointerdown', onPointerDown)
    return () => window.removeEventListener('pointerdown', onPointerDown)
  }, [actionsOpen])

  const runWeekAction = (action: () => void) => {
    setActionsOpen(false)
    actionsToggleRef.current?.focus()
    action()
  }

  const monday = parseIsoLocal(week.startDate)
  const sunday = addLocalDays(monday, 6)
  const today = new Date()

  const range = `${monday.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })} – ${sunday.toLocaleDateString(undefined, { month: 'short', day: 'numeric' })}`
  const dayCapacityMinutes = week.settings.dayHours * 60
  const weekOver = week.totalPlannedMinutes > week.weekCapacityMinutes

  const weekdayBuckets = WEEKDAY_KEYS.map((k) => week.days.find((d) => d.dayKey === k)).filter(
    (b): b is DayBucket => Boolean(b),
  )
  const notesBucket = week.days.find((d) => d.dayKey === 'notes')
  const weekendBucket = week.days.find((d) => d.dayKey === 'weekend')

  const totalMeetingMins = weekdayBuckets
    .flatMap((b) => b.blocks)
    .filter((b) => b.kind === 'event')
    .reduce((sum, b) => sum + (b.minutes ?? 0), 0)
  const totalTaskMins = Math.max(0, week.totalPlannedMinutes - totalMeetingMins)
  const weekCapBase = Math.max(week.weekCapacityMinutes, 1)
  const weekMeetPct = Math.min(100, Math.round((totalMeetingMins / weekCapBase) * 100))
  const weekTaskPct = Math.min(100 - weekMeetPct, Math.round((totalTaskMins / weekCapBase) * 100))
  const goalMap = useMemo(() => new Map(week.goals.map((g) => [g.id, g])), [week.goals])

  const renderCard = (bucket: DayBucket, shelfClass = '') => {
    const offset = WEEKDAY_OFFSETS[bucket.dayKey]
    let dateLabel = ''
    let isToday = false
    if (offset !== undefined) {
      const d = addLocalDays(monday, offset)
      if (bucket.dayKey === 'weekend') {
        const sun = addLocalDays(monday, 6)
        const satMonth = d.toLocaleDateString(undefined, { month: 'short' })
        const sunMonth = sun.toLocaleDateString(undefined, { month: 'short' })
        dateLabel =
          d.getMonth() !== sun.getMonth()
            ? `${satMonth} ${d.getDate()}–${sunMonth} ${sun.getDate()}`
            : `${satMonth} ${d.getDate()}–${sun.getDate()}`
        isToday = sameLocalDate(d, today) || sameLocalDate(sun, today)
      } else {
        const mShort = d.toLocaleDateString(undefined, { month: 'short' })
        dateLabel = `${mShort} ${d.getDate()}`
        isToday = sameLocalDate(d, today)
      }
    }
    return (
      <DayCard
        key={bucket.dayKey}
        bucket={bucket}
        dateLabel={dateLabel}
        isToday={isToday}
        dayCapacityMinutes={dayCapacityMinutes}
        goals={week.goals}
        goalMap={goalMap}
        draggingId={draggingId}
        draggingKind={draggingKind}
        dropHint={dropHint}
        shelfClass={shelfClass}
        onAdd={onAddBlock}
        onToggle={onToggleTodo}
        onSaveText={onSaveBlockText}
        onDelete={onDeleteBlock}
        onSendToBacklog={onSendToBacklog}
        onAssignGoal={onAssignGoal}
        onDragStart={(id, kind) => {
          setDraggingId(id)
          setDraggingKind(kind)
        }}
        onDragEnd={() => {
          setDraggingId(null)
          setDraggingKind(null)
          setDropHint(null)
        }}
        onDragRowOver={(targetId, pos) => setDropHint({ targetId, pos })}
        onClearDropHint={() => setDropHint(null)}
        onMoveBlock={onMoveBlock}
      />
    )
  }

  return (
    <div className="week-view">
      <header className="week-head">
        <div>
          <h1 className="week-title">Week of {range}</h1>
          <div className="objective-callout">
            <textarea
              className="objective-input"
              rows={1}
              value={intention}
              onChange={(e) => setIntention(e.target.value)}
              onBlur={() => {
                if (intention.trim() !== week.intention) onSaveIntention(intention.trim())
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault()
                  e.currentTarget.blur()
                }
              }}
              placeholder="Set the main objective for this week…"
              aria-label="Week objective"
            />
          </div>
        </div>

        <div className="week-tools">
          <div className="week-cap-strip">
            <div className="week-meta">
              <span>
                {week.totalOpen} open · {week.totalDone} done
              </span>
              {week.totalPlannedMinutes > 0 && (
                <span className={weekOver ? 'over' : ''}>
                  {' · '}
                  {formatMinutes(week.totalPlannedMinutes)} /{' '}
                  {formatMinutes(week.weekCapacityMinutes)}
                </span>
              )}
            </div>
            <div
              className={`week-cap-track ${weekOver ? 'over' : ''}`.trim()}
              role="img"
              aria-label={`Weekly capacity: meetings ${formatMinutes(totalMeetingMins)}, tasks ${formatMinutes(totalTaskMins)}, target ${formatMinutes(week.weekCapacityMinutes)}`}
              title={`Meetings ${formatMinutes(totalMeetingMins)}, tasks ${formatMinutes(totalTaskMins)}`}
            >
              {weekMeetPct > 0 && (
                <div className="day-cap-seg meetings" style={{ width: `${weekMeetPct}%` }} />
              )}
              {weekTaskPct > 0 && (
                <div className="day-cap-seg tasks" style={{ width: `${weekTaskPct}%` }} />
              )}
            </div>
          </div>

          <div className="tool-row">
            <button type="button" className="ghost-btn" onClick={() => onShiftWeek(-1)}>
              Prev
            </button>
            <button type="button" className="ghost-btn" onClick={onJumpToday}>
              This Week
            </button>
            <button type="button" className="ghost-btn" onClick={() => onShiftWeek(1)}>
              Next
            </button>

            <span className="toolbar-divider" aria-hidden="true" />

            <button
              type="button"
              className="ghost-btn"
              disabled={!undoStatus.canUndo}
              title={undoStatus.lastLabel ? `Undo: ${undoStatus.lastLabel} (⌘Z)` : 'Nothing to undo'}
              onClick={onUndo}
            >
              Undo
            </button>
            <button
              type="button"
              className="ghost-btn"
              disabled={!undoStatus.canRedo}
              title="Redo (⇧⌘Z)"
              onClick={onRedo}
            >
              Redo
            </button>

            <span className="toolbar-divider" aria-hidden="true" />

            <div
              className="week-actions-wrap"
              ref={actionsWrapRef}
              onKeyDown={(e) => {
                if (e.key === 'Escape' && actionsOpen) {
                  e.preventDefault()
                  e.stopPropagation()
                  setActionsOpen(false)
                  actionsToggleRef.current?.focus()
                }
              }}
              onBlur={(e) => {
                if (actionsOpen && e.relatedTarget && !e.currentTarget.contains(e.relatedTarget as Node)) {
                  setActionsOpen(false)
                }
              }}
            >
              <button
                ref={actionsToggleRef}
                type="button"
                className={`ghost-btn ${actionsOpen ? 'active-chip' : ''}`.trim()}
                aria-expanded={actionsOpen}
                aria-controls={actionsOpen ? actionsMenuId : undefined}
                onClick={() => setActionsOpen((o) => !o)}
              >
                Actions
              </button>
              {actionsOpen && (
                <div id={actionsMenuId} className="week-actions-menu" role="group" aria-label="Week actions">
                  <button
                    type="button"
                    className="week-action-item"
                    title="Copy unfinished weekday to-dos from the previous week into Notes"
                    onClick={() => runWeekAction(onRollover)}
                  >
                    Roll over unfinished
                  </button>
                  <button
                    type="button"
                    className="week-action-item"
                    title="Import busy meetings from macOS Calendar (EventKit)"
                    onClick={() => runWeekAction(onSyncCalendar)}
                  >
                    Sync Mac Calendar
                  </button>
                  <button
                    type="button"
                    className="week-action-item"
                    title="Import meetings from an .ics calendar file"
                    onClick={() => runWeekAction(onImportIcs)}
                  >
                    Import .ics
                  </button>
                  <button
                    type="button"
                    className="week-action-item"
                    title="Export collision-safe Obsidian weekly review Markdown"
                    onClick={() => runWeekAction(onExportReview)}
                  >
                    Export .md
                  </button>
                </div>
              )}
            </div>
          </div>
        </div>
      </header>

      <div className="weekday-grid">{weekdayBuckets.map((b) => renderCard(b))}</div>

      {(notesBucket || weekendBucket) && (
        <div className="week-shelf">
          {notesBucket && renderCard(notesBucket, 'shelf-notes')}
          {weekendBucket && renderCard(weekendBucket, 'shelf-weekend')}
        </div>
      )}
    </div>
  )
}
