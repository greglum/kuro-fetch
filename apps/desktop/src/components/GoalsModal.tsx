import { useState, type FormEvent } from 'react'
import { GOAL_HUES, goalHueColor } from '../domain'
import type { Goal } from '../types'
import { ModalDialog } from './ModalDialog'

interface GoalsModalProps {
  open: boolean
  goals: Goal[]
  onClose: () => void
  onCreate: (name: string, hue: number) => void
  onArchive: (goalId: string) => void
}

export function GoalsModal({ open, goals, onClose, onCreate, onArchive }: GoalsModalProps) {
  const [name, setName] = useState('')
  const [hue, setHue] = useState(0)

  const submit = (e: FormEvent) => {
    e.preventDefault()
    if (!name.trim()) return
    onCreate(name.trim(), hue)
    setName('')
    setHue((h) => (h + 1) % GOAL_HUES.length)
  }

  return (
    <ModalDialog open={open} title="Goals" onClose={onClose}>
      <form className="goal-form" onSubmit={submit}>
        <input
          className="row-input"
          autoFocus
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="New goal name…"
          aria-label="New goal name"
        />
        <div className="swatch-row">
          {GOAL_HUES.map((hex, i) => (
            <button
              key={hex}
              type="button"
              className={`swatch ${hue === i ? 'active' : ''}`}
              style={{ background: hex }}
              aria-label={`Color ${i + 1}`}
              aria-pressed={hue === i}
              onClick={() => setHue(i)}
            />
          ))}
        </div>
        <button type="submit" className="ghost-btn">
          Add goal
        </button>
      </form>
      <ul className="goal-list">
        {goals.map((g) => (
          <li key={g.id} className="goal-item">
            <span
              className="goal-dot"
              style={{ background: goalHueColor(g.hue) }}
            />
            <span>{g.name}</span>
            <button
              type="button"
              className="ghost-btn"
              aria-label={`Archive ${g.name}`}
              onClick={() => onArchive(g.id)}
            >
              Archive
            </button>
          </li>
        ))}
        {goals.length === 0 && <li className="palette-empty">No active goals yet.</li>}
      </ul>
    </ModalDialog>
  )
}
