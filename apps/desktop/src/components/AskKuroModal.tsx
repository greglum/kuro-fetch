import { useCallback, useEffect, useRef, useState } from 'react'
import { formatActorLabel } from '../aiActors'
import { api, errorMessage } from '../api'
import { DAY_LABELS } from '../domain'
import type {
  AiPreset,
  AiProviderStatus,
  PlanProposalView,
  ProposalMutationView,
  Settings,
} from '../types'
import { InlineMarkdown } from './InlineMarkdown'
import { KuroPup } from './KuroPup'
import { ModalDialog } from './ModalDialog'

interface AskKuroModalProps {
  open: boolean
  weekStart: string
  settings: Settings | null
  onClose: () => void
  onOpenSettings: () => void
  onChanged: () => Promise<void>
  onNotice: (msg: string) => void
}

const PRESETS: readonly { id: Exclude<AiPreset, 'custom'>; label: string }[] = [
  { id: 'rebalance', label: 'Rebalance Week' },
  { id: 'triage', label: 'Triage Carry-Ins' },
  { id: 'backlog', label: 'Pull Backlog' },
]

function describeMutation(item: ProposalMutationView): { badge: string; detail: string } {
  const toDay = item.targetDay ? DAY_LABELS[item.targetDay] : ''
  const fromDay = item.currentDay === 'backlog' ? 'Backlog' : item.currentDay ? DAY_LABELS[item.currentDay as keyof typeof DAY_LABELS] ?? item.currentDay : ''
  switch (item.op) {
    case 'move':
      return { badge: 'Move', detail: `${fromDay} → ${toDay}` }
    case 'pull_from_backlog':
      return { badge: 'From Backlog', detail: `Backlog → ${toDay || 'Notes'}` }
    case 'move_to_backlog':
      return { badge: 'To Backlog', detail: `${fromDay} → Backlog` }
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

function defaultModelFor(
  nextProvider: string,
  list: AiProviderStatus[],
  currentSettings: Settings | null,
): string {
  if (nextProvider === 'ollama') {
    const models = list.find((p) => p.id === 'ollama')?.models ?? []
    if (
      currentSettings?.aiProvider === 'ollama' &&
      currentSettings.aiModel &&
      models.includes(currentSettings.aiModel)
    ) {
      return currentSettings.aiModel
    }
    return models[0] ?? ''
  }
  return currentSettings?.aiProvider === nextProvider ? (currentSettings.aiModel ?? '') : ''
}

export function AskKuroModal({
  open,
  weekStart,
  settings,
  onClose,
  onOpenSettings,
  onChanged,
  onNotice,
}: AskKuroModalProps) {
  const [providers, setProviders] = useState<AiProviderStatus[]>([])
  const [provider, setProvider] = useState(settings?.aiProvider ?? 'codex')
  const [model, setModel] = useState(defaultModelFor(settings?.aiProvider ?? 'codex', [], settings))
  const [preset, setPreset] = useState<AiPreset>('rebalance')
  const [promptText, setPromptText] = useState('')
  const [running, setRunning] = useState(false)
  const [applying, setApplying] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [proposal, setProposal] = useState<PlanProposalView | null>(null)
  const [selected, setSelected] = useState<Set<number>>(new Set())
  const runSeqRef = useRef(0)
  const wasOpenRef = useRef(false)
  const providerRef = useRef(provider)
  const userChangedProviderRef = useRef(false)
  const userTypedModelRef = useRef(false)
  providerRef.current = provider

  const loadProviders = useCallback(async () => {
    try {
      const list = await api.detectAiProviders(settings?.aiOllamaUrl)
      if (!wasOpenRef.current) return
      setProviders(list)
      const cur = providerRef.current
      if (!userChangedProviderRef.current) {
        const preferred = settings?.aiProvider
        const chosen = list.some((p) => p.id === cur && p.ready)
          ? cur
          : preferred && list.some((p) => p.id === preferred && p.ready)
            ? preferred
            : list.find((p) => p.ready)?.id ?? preferred ?? list[0]?.id ?? 'codex'
        setProvider(chosen)
        if (chosen !== cur || !userTypedModelRef.current) {
          setModel(defaultModelFor(chosen, list, settings))
        }
      } else if (cur === 'ollama' && !userTypedModelRef.current) {
        setModel(defaultModelFor('ollama', list, settings))
      }
    } catch {
      // Keep current selection if detection fails.
    }
  }, [settings])

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      wasOpenRef.current = true
      userChangedProviderRef.current = false
      userTypedModelRef.current = false
      const initProvider = settings?.aiProvider ?? 'codex'
      setError(null)
      setProposal(null)
      setSelected(new Set())
      setProvider(initProvider)
      setModel(defaultModelFor(initProvider, providers, settings))
      void loadProviders()
    } else if (!open && wasOpenRef.current) {
      wasOpenRef.current = false
      runSeqRef.current += 1
    }
  }, [open, settings, providers, loadProviders])

  const cancelRun = () => {
    runSeqRef.current += 1
    void api.cancelAiPlan()
    setRunning(false)
  }

  const handleClose = () => {
    if (running) cancelRun()
    else runSeqRef.current += 1
    onClose()
  }

  const runPlan = async (chosenPreset: AiPreset) => {
    if (!weekStart || running) return
    const seq = ++runSeqRef.current
    const activeModels =
      provider === 'ollama' ? (providers.find((p) => p.id === 'ollama')?.models ?? []) : []
    const effectiveModel =
      provider === 'ollama' ? model.trim() || activeModels[0] || null : model.trim() || null
    setPreset(chosenPreset)
    setRunning(true)
    setError(null)
    setProposal(null)
    try {
      const result = await api.runAiPlan({
        weekStart,
        provider,
        model: effectiveModel,
        preset: chosenPreset,
        userPrompt: promptText.trim(),
      })
      if (seq !== runSeqRef.current) return
      setProposal(result)
      setSelected(new Set(result.mutations.map((_, idx) => idx)))
    } catch (err) {
      if (seq !== runSeqRef.current) return
      setError(errorMessage(err))
    } finally {
      if (seq === runSeqRef.current) setRunning(false)
    }
  }

  const applySelected = async () => {
    if (!proposal || !weekStart || applying) return
    const picked = proposal.mutations.filter((_, idx) => selected.has(idx))
    if (picked.length === 0) return
    setApplying(true)
    try {
      const label =
        preset === 'rebalance'
          ? 'AI: Rebalance week'
          : preset === 'triage'
            ? 'AI: Triage carry-ins'
            : preset === 'backlog'
              ? 'AI: Pull backlog'
              : 'AI: Custom plan'
      const res = await api.applyAiPlan({
        weekStart,
        provider: proposal.provider,
        label,
        mutations: picked,
      })
      await onChanged()
      const skippedMsg = res.skipped > 0 ? ` (${res.skipped} skipped due to newer edits)` : ''
      onNotice(`Applied ${res.applied} update(s) via ${formatActorLabel(`ai:${proposal.provider}`)}${skippedMsg}`)
      onClose()
    } catch (err) {
      setError(errorMessage(err))
    } finally {
      setApplying(false)
    }
  }

  const toggleIndex = (idx: number) => {
    setSelected((prev) => {
      const next = new Set(prev)
      if (next.has(idx)) next.delete(idx)
      else next.add(idx)
      return next
    })
  }

  const activeStatus = providers.find((p) => p.id === provider)
  const anyReady = providers.some((p) => p.ready)
  const ollamaModels = provider === 'ollama' ? activeStatus?.models ?? [] : []

  return (
    <ModalDialog
      open={open}
      title="Ask Kuro"
      onClose={handleClose}
      footer={
        <>
          <button type="button" className="ghost-btn" onClick={handleClose}>
            Close
          </button>
          {proposal && proposal.mutations.length > 0 && (
            <button
              type="button"
              className="ghost-btn active-chip"
              disabled={selected.size === 0 || applying}
              onClick={() => void applySelected()}
            >
              {applying ? 'Applying…' : `Apply Selected (${selected.size})`}
            </button>
          )}
        </>
      }
    >
      <div className="tool-row" style={{ gap: 8, flexWrap: 'wrap' }}>
        <div style={{ flex: 1, minWidth: 160 }}>
          <label className="shortcut-status" htmlFor="kf-ask-provider">
            Provider
          </label>
          <select
            id="kf-ask-provider"
            className="row-input"
            style={{ width: '100%' }}
            value={provider}
            disabled={running}
            onChange={(e) => {
              const next = e.target.value
              userChangedProviderRef.current = true
              userTypedModelRef.current = false
              setProvider(next)
              setModel(defaultModelFor(next, providers, settings))
            }}
          >
            {(providers.length > 0
              ? providers
              : [
                  { id: 'claude', label: 'Claude Code', ready: true },
                  { id: 'codex', label: 'Codex', ready: true },
                  { id: 'agy', label: 'Antigravity', ready: true },
                  { id: 'grok', label: 'Grok Build', ready: true },
                  { id: 'ollama', label: 'Local Ollama', ready: true },
                ]
            ).map((p) => (
              <option key={p.id} value={p.id}>
                {p.label} ({p.ready ? 'Ready' : 'Setup needed'})
              </option>
            ))}
          </select>
        </div>

        <div style={{ flex: 1, minWidth: 150 }}>
          <label className="shortcut-status" htmlFor="kf-ask-model">
            Model
          </label>
          {ollamaModels.length > 0 ? (
            <select
              id="kf-ask-model"
              className="row-input"
              style={{ width: '100%' }}
              value={model || ollamaModels[0]}
              disabled={running}
              onChange={(e) => {
                userTypedModelRef.current = true
                setModel(e.target.value)
              }}
            >
              {ollamaModels.map((m) => (
                <option key={m} value={m}>
                  {m}
                </option>
              ))}
            </select>
          ) : (
            <input
              id="kf-ask-model"
              type="text"
              className="row-input"
              style={{ width: '100%' }}
              placeholder="Provider default"
              value={model}
              disabled={running}
              onChange={(e) => {
                userTypedModelRef.current = true
                setModel(e.target.value)
              }}
            />
          )}
        </div>
      </div>

      {providers.length > 0 && !anyReady && (
        <div className="tool-row" style={{ justifyContent: 'space-between' }}>
          <span className="meta-pill over">No ready AI provider detected.</span>
          <button
            type="button"
            className="ghost-btn"
            onClick={() => {
              handleClose()
              onOpenSettings()
            }}
          >
            Open Settings
          </button>
        </div>
      )}

      <div className="tool-row" style={{ flexWrap: 'wrap' }}>
        {PRESETS.map((p) => (
          <button
            key={p.id}
            type="button"
            className={preset === p.id ? 'ghost-btn active-chip' : 'ghost-btn'}
            disabled={running}
            onClick={() => void runPlan(p.id)}
          >
            {p.label}
          </button>
        ))}
      </div>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
        <label className="shortcut-status" htmlFor="kf-ask-prompt">
          Planning instructions (sends current week context, meetings, backlog &amp; notes)
        </label>
        <textarea
          id="kf-ask-prompt"
          className="row-input"
          rows={3}
          placeholder="Optional instructions, e.g. Keep Friday afternoon light for review..."
          value={promptText}
          disabled={running}
          onChange={(e) => setPromptText(e.target.value)}
        />
        <div className="tool-row" style={{ justifyContent: 'flex-end' }}>
          {running ? (
            <button type="button" className="ghost-btn" onClick={cancelRun}>
              Cancel
            </button>
          ) : (
            <button
              type="button"
              className="ghost-btn"
              onClick={() => void runPlan(promptText.trim() ? 'custom' : preset)}
            >
              Generate Plan
            </button>
          )}
        </div>
      </div>

      {running && (
        <div className="loading kf-loading-pup">
          <KuroPup mood="happy" width={44} />
          <span>Asking {formatActorLabel(`ai:${provider}`)} for a weekly plan…</span>
        </div>
      )}

      {error && (
        <div className="loading kf-error-pup" role="alert">
          <KuroPup mood="sorry" width={48} />
          <div style={{ minWidth: 0 }}>{error}</div>
        </div>
      )}

      {proposal && (
        <div className="settings-section" style={{ borderBottom: 'none', paddingBottom: 0 }}>
          <div className="tool-row" style={{ justifyContent: 'space-between', flexWrap: 'wrap' }}>
            <div className="tool-row" style={{ gap: 6 }}>
              <span className="actor-badge mcp">{formatActorLabel(`ai:${proposal.provider}`)}</span>
              <strong>Proposed Changes</strong>
            </div>
            {proposal.mutations.length > 1 && (
              <div className="tool-row" style={{ gap: 6 }}>
                <button
                  type="button"
                  className="ghost-btn"
                  onClick={() => setSelected(new Set(proposal.mutations.map((_, i) => i)))}
                >
                  Select All
                </button>
                <button type="button" className="ghost-btn" onClick={() => setSelected(new Set())}>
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
                return (
                  <li key={`${item.op}-${item.blockId ?? idx}-${idx}`}>
                    <label className="ai-proposal-item">
                      <input
                        type="checkbox"
                        checked={selected.has(idx)}
                        onChange={() => toggleIndex(idx)}
                      />
                      <div style={{ minWidth: 0, flex: 1 }}>
                        <div className="tool-row" style={{ gap: 6, flexWrap: 'wrap' }}>
                          <span className="status-badge">{desc.badge}</span>
                          {desc.detail && <span className="meta-text">{desc.detail}</span>}
                        </div>
                        {item.blockText && (
                          <div style={{ marginTop: 3 }}>
                            <InlineMarkdown textMd={item.blockText} />
                          </div>
                        )}
                        {item.reason && <div className="shortcut-status">{item.reason}</div>}
                      </div>
                    </label>
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      )}
    </ModalDialog>
  )
}
