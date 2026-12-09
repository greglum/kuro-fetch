import { useCallback, useEffect, useRef, useState } from 'react'
import type { Block } from '../types'
import { plainTextFromMarkdown } from './markdown'

function focusSeconds(minutes: number | null | undefined): number {
  return (minutes && minutes > 0 ? minutes : 25) * 60
}

function fmtTimer(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds))
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  const r = s % 60
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`
  return `${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`
}

export function useFocusTimer(selectedTask: Block | null, onNotice: (msg: string) => void) {
  const [timerRunning, setTimerRunning] = useState(false)
  const [timerSeconds, setTimerSeconds] = useState(25 * 60)
  const prevTaskRef = useRef<{ id: string | null; minutes: number | null }>({ id: null, minutes: null })

  useEffect(() => {
    const nextId = selectedTask?.id ?? null
    const nextMinutes = selectedTask?.minutes ?? null
    if (prevTaskRef.current.id !== nextId || prevTaskRef.current.minutes !== nextMinutes) {
      prevTaskRef.current = { id: nextId, minutes: nextMinutes }
      setTimerRunning(false)
      setTimerSeconds(focusSeconds(nextMinutes))
    }
  }, [selectedTask?.id, selectedTask?.minutes])

  useEffect(() => {
    if (!timerRunning) return
    const id = window.setInterval(() => {
      setTimerSeconds((prev) => (prev <= 1 ? 0 : prev - 1))
    }, 1000)
    return () => window.clearInterval(id)
  }, [timerRunning])

  useEffect(() => {
    if (!timerRunning || timerSeconds > 0) return
    setTimerRunning(false)
    onNotice('Focus session complete')
  }, [timerRunning, timerSeconds, onNotice])

  const toggleTimer = useCallback(() => {
    if (!selectedTask) return
    if (!timerRunning && timerSeconds === 0) {
      setTimerSeconds(focusSeconds(selectedTask.minutes))
    }
    setTimerRunning((v) => !v)
  }, [selectedTask, timerRunning, timerSeconds])

  const resetTimer = useCallback(() => {
    setTimerRunning(false)
    setTimerSeconds(focusSeconds(selectedTask?.minutes))
  }, [selectedTask?.minutes])

  const stopTimer = useCallback(() => {
    setTimerRunning(false)
  }, [])

  return { timerRunning, timerSeconds, toggleTimer, resetTimer, stopTimer }
}

interface FocusTimerBarProps {
  selectedTask: Block | null
  timerRunning: boolean
  timerSeconds: number
  onToggleTimer: () => void
  onStart?: () => void
  onResetTimer: () => void
  onCompleteTask: () => void
}

export function FocusTimerBar({
  selectedTask,
  timerRunning,
  timerSeconds,
  onToggleTimer,
  onStart,
  onResetTimer,
  onCompleteTask,
}: FocusTimerBarProps) {
  return (
    <div className="today-focus-bar" role="region" aria-label="Focus session timer">
      <div className="tool-row">
        <strong>{selectedTask ? plainTextFromMarkdown(selectedTask.textMd) : 'Select a task below'}</strong>
      </div>
      <div className="tool-row">
        <span className="focus-clock" aria-live="off">{fmtTimer(timerSeconds)}</span>
        <button
          type="button"
          className="ghost-btn active-chip"
          disabled={!selectedTask}
          onClick={() => {
            if (!timerRunning) onStart?.()
            onToggleTimer()
          }}
        >
          {timerRunning ? 'Pause' : 'Start Focus'}
        </button>
        <button type="button" className="ghost-btn" disabled={!selectedTask} onClick={onResetTimer}>
          Reset
        </button>
        {selectedTask && !selectedTask.done && (
          <button type="button" className="ghost-btn" onClick={onCompleteTask}>
            Complete Task
          </button>
        )}
      </div>
    </div>
  )
}
