import { useEffect, useRef, useState, type FormEvent } from 'react'
import { api } from '../api'
import { DAY_LABELS, SCHEDULE_DAY_KEYS, todayDayKey } from '../domain'
import type { DayKey, ParsedCapture } from '../types'
import { formatMinutes } from './markdown'
import { ModalDialog } from './ModalDialog'

const CAPTURE_DAYS: DayKey[] = ['notes', ...SCHEDULE_DAY_KEYS]

interface QuickCaptureModalProps {
  open: boolean
  targetWeekStart: string
  onClose: () => void
  onSubmit: (rawText: string, defaultDay: DayKey) => Promise<boolean>
}

export function QuickCaptureModal({
  open,
  targetWeekStart,
  onClose,
  onSubmit,
}: QuickCaptureModalProps) {
  const [text, setText] = useState('')
  const [dayKey, setDayKey] = useState<DayKey>(todayDayKey)
  const [parsed, setParsed] = useState<ParsedCapture | null>(null)
  const [submitting, setSubmitting] = useState(false)
  const seqRef = useRef(0)

  useEffect(() => {
    if (open) {
      setDayKey(todayDayKey())
      setText('')
      setParsed(null)
    }
  }, [open])

  useEffect(() => {
    const clean = text.trim()
    if (!open || !clean || !targetWeekStart) {
      seqRef.current += 1
      setParsed(null)
      return
    }
    const seq = ++seqRef.current
    const timer = window.setTimeout(() => {
      void api
        .previewQuickCapture(clean, targetWeekStart, dayKey)
        .then((res) => {
          if (seq === seqRef.current) setParsed(res)
        })
        .catch(() => {
          if (seq === seqRef.current) setParsed(null)
        })
    }, 100)
    return () => {
      seqRef.current += 1
      window.clearTimeout(timer)
    }
  }, [open, text, targetWeekStart, dayKey])

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault()
    const clean = text.trim()
    if (!clean || submitting) return
    setSubmitting(true)
    try {
      const ok = await onSubmit(clean, dayKey)
      if (ok) {
        setText('')
        setParsed(null)
        onClose()
      }
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <ModalDialog open={open} title="Quick capture" onClose={onClose}>
      <div className="palette-meta" style={{ padding: 0 }}>
        Adding to week of <strong>{parsed?.weekStart || targetWeekStart}</strong>
      </div>
      <form className="goal-form" onSubmit={(e) => void handleSubmit(e)}>
        <input
          className="palette-input"
          autoFocus
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="e.g. tomorrow Ship spec #core 45m, or @ fri Design sync 1h…"
          aria-label="Quick capture task"
        />
        {parsed && (
          <div className="capture-preview" aria-live="polite" aria-label="Parsed shorthand preview">
            <span className="capture-chip">
              {DAY_LABELS[parsed.dayKey]} ({parsed.weekStart})
            </span>
            <span className="capture-chip">{parsed.kind}</span>
            {parsed.minutes !== null && (
              <span className="capture-chip">{formatMinutes(parsed.minutes)}</span>
            )}
            {parsed.goalName && <span className="capture-chip">#{parsed.goalName}</span>}
          </div>
        )}
        <div className="tool-row">
          {CAPTURE_DAYS.map((key) => (
            <button
              key={key}
              type="button"
              className={`ghost-btn ${dayKey === key ? 'active-chip' : ''}`}
              aria-pressed={dayKey === key}
              onClick={() => setDayKey(key)}
            >
              {DAY_LABELS[key]}
            </button>
          ))}
        </div>
        <div className="shortcut-status">
          Shorthand: leading/trailing day (today, tomorrow, next mon), kind (@ event, note:), #goal, trailing duration.
        </div>
        <div className="tool-row">
          <button type="submit" className="ghost-btn active-chip" disabled={!text.trim() || submitting}>
            Add to week <span className="kbd-hint">↵</span>
          </button>
        </div>
      </form>
    </ModalDialog>
  )
}
