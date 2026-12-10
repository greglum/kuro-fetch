import { useId } from 'react'
import { formatActorLabel } from '../aiActors'
import { DAY_LABELS } from '../domain'
import type { PlanProposalView, ProposalMutationView } from '../types'
import { InlineMarkdown } from './InlineMarkdown'

interface AskKuroProposalProps {
  proposal: PlanProposalView
  selected: Set<number>
  onToggle: (index: number) => void
  onSelectAll: () => void
  onClearSelection: () => void
}

function describeMutation(item: ProposalMutationView): { badge: string; detail: string } {
  const toDay = item.targetDay ? DAY_LABELS[item.targetDay] : ''
  const fromDay =
    item.currentDay === 'backlog'
      ? 'Backlog'
      : item.currentDay
        ? DAY_LABELS[item.currentDay as keyof typeof DAY_LABELS] ?? item.currentDay
        : ''
  switch (item.op) {
    case 'move':
      return { badge: 'Move', detail: fromDay ? `${fromDay} → ${toDay}` : toDay }
    case 'pull_from_backlog':
      return { badge: 'From Backlog', detail: `Backlog → ${toDay || 'Notes'}` }
    case 'move_to_backlog':
      return { badge: 'To Backlog', detail: fromDay ? `${fromDay} → Backlog` : 'Backlog' }
    case 'add':
      return {
        badge: 'Add',
        detail: `${toDay || 'Notes'}${item.minutes ? ` · ${item.minutes}m` : ''}`,
      }
    case 'set_minutes':
      return {
        badge: 'Duration',
        detail: item.minutes !== null ? `${item.minutes}m` : 'Clear duration',
      }
    case 'set_goal':
      return { badge: 'Goal', detail: item.goalName ?? 'Clear goal' }
    case 'delete':
      return { badge: 'Remove', detail: fromDay }
    default:
      return { badge: item.op, detail: toDay }
  }
}

export function AskKuroProposal({
  proposal,
  selected,
  onToggle,
  onSelectAll,
  onClearSelection,
}: AskKuroProposalProps) {
  const listId = useId()

  return (
    <div className="settings-section">
      <div className="tool-row spread">
        <div className="tool-row">
          <span className="actor-badge mcp">{formatActorLabel(`ai:${proposal.provider}`)}</span>
          <strong>Proposed Changes</strong>
        </div>
        {proposal.mutations.length > 1 && (
          <div className="tool-row">
            <button type="button" className="ghost-btn" onClick={onSelectAll}>
              Select All
            </button>
            <button type="button" className="ghost-btn" onClick={onClearSelection}>
              Clear
            </button>
          </div>
        )}
      </div>

      <div className="shortcut-status">
        <InlineMarkdown textMd={proposal.summary} />
      </div>

      {proposal.staleWarning && (
        <div className="meta-pill carry">
          Week data changed while planning; stale items will be skipped automatically on apply.
        </div>
      )}
      {proposal.droppedCount > 0 && (
        <div className="meta-text">
          Filtered {proposal.droppedCount} ungrounded or calendar-event suggestion(s).
        </div>
      )}

      {proposal.mutations.length === 0 ? (
        <div className="palette-empty">No valid block updates proposed for this request.</div>
      ) : (
        <ul className="ai-proposal-list">
          {proposal.mutations.map((item, idx) => {
            const desc = describeMutation(item)
            const checkId = `${listId}-item-${idx}`
            return (
              <li key={`${item.op}-${item.blockId ?? idx}-${idx}`}>
                <div className="ai-proposal-item">
                  <input
                    id={checkId}
                    type="checkbox"
                    aria-labelledby={
                      item.blockText ? `${checkId}-label ${checkId}-text` : `${checkId}-label`
                    }
                    checked={selected.has(idx)}
                    onChange={() => onToggle(idx)}
                  />
                  <div className="row-body-flex">
                    <label id={`${checkId}-label`} htmlFor={checkId} className="tool-row">
                      <span className="status-badge">{desc.badge}</span>
                      {desc.detail && <span className="meta-text">{desc.detail}</span>}
                    </label>
                    {item.blockText && (
                      <div id={`${checkId}-text`} style={{ marginTop: 3 }}>
                        <InlineMarkdown textMd={item.blockText} />
                      </div>
                    )}
                    {item.reason && <div className="shortcut-status">{item.reason}</div>}
                  </div>
                </div>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
