import { useCallback, useEffect, useRef, useState } from 'react'
import { formatActorLabel } from '../aiActors'
import { api, errorMessage } from '../api'
import type { AiPreset, AiProviderStatus, PlanProposalView, Settings } from '../types'
import { AskKuroProposal } from './AskKuroProposal'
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

const FALLBACK_PROVIDERS: readonly { id: string; label: string }[] = [
  { id: 'claude', label: 'Claude Code' },
  { id: 'codex', label: 'Codex' },
  { id: 'agy', label: 'Antigravity' },
  { id: 'grok', label: 'Grok Build' },
  { id: 'ollama', label: 'Local Ollama' },
]

function defaultModelFor(
  nextProvider: string,
  list: AiProviderStatus[],
  aiProvider: string | null,
  aiModel: string | null,
): string {
  if (nextProvider === 'ollama') {
    const models = list.find((p) => p.id === 'ollama')?.models ?? []
    if (aiProvider === 'ollama' && aiModel && models.includes(aiModel)) {
      return aiModel
    }
    return models[0] ?? ''
  }
  return aiProvider === nextProvider ? (aiModel ?? '') : ''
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
  const settingsAiProvider = settings?.aiProvider ?? null
  const settingsAiModel = settings?.aiModel ?? null
  const settingsAiOllamaUrl = settings?.aiOllamaUrl ?? null

  const [providers, setProviders] = useState<AiProviderStatus[]>([])
  const [provider, setProvider] = useState(settingsAiProvider ?? 'codex')
  const [model, setModel] = useState(
    defaultModelFor(settingsAiProvider ?? 'codex', [], settingsAiProvider, settingsAiModel),
  )
  const [preset, setPreset] = useState<AiPreset>('rebalance')
  const [promptText, setPromptText] = useState('')
  const [running, setRunning] = useState(false)
  const [applying, setApplying] = useState(false)
  const [detecting, setDetecting] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [proposal, setProposal] = useState<PlanProposalView | null>(null)
  const [proposalWeek, setProposalWeek] = useState<string | null>(null)
  const [selected, setSelected] = useState<Set<number>>(new Set())

  const runSeqRef = useRef(0)
  const runningRef = useRef(false)
  const mountedRef = useRef(true)
  const wasOpenRef = useRef(false)
  const prevWeekRef = useRef(weekStart)
  const providerRef = useRef(provider)
  const providersRef = useRef(providers)
  const userChangedProviderRef = useRef(false)
  const userTypedModelRef = useRef(false)
  providerRef.current = provider
  providersRef.current = providers

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
      runSeqRef.current += 1
      if (runningRef.current) void api.cancelAiPlan()
    }
  }, [])

  const loadProviders = useCallback(async () => {
    setDetecting(true)
    try {
      const list = await api.detectAiProviders(settingsAiOllamaUrl)
      if (!wasOpenRef.current || !mountedRef.current) return
      setProviders(list)
      const cur = providerRef.current
      if (!userChangedProviderRef.current) {
        const chosen = list.some((p) => p.id === cur && p.ready)
          ? cur
          : settingsAiProvider && list.some((p) => p.id === settingsAiProvider && p.ready)
            ? settingsAiProvider
            : list.find((p) => p.ready)?.id ?? settingsAiProvider ?? list[0]?.id ?? 'codex'
        setProvider(chosen)
        if (chosen !== cur || !userTypedModelRef.current) {
          setModel(defaultModelFor(chosen, list, settingsAiProvider, settingsAiModel))
        }
      } else if (cur === 'ollama' && !userTypedModelRef.current) {
        setModel(defaultModelFor('ollama', list, settingsAiProvider, settingsAiModel))
      }
    } catch {
      // Keep current selection if detection fails.
    } finally {
      if (mountedRef.current) setDetecting(false)
    }
  }, [settingsAiOllamaUrl, settingsAiProvider, settingsAiModel])

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      wasOpenRef.current = true
      userChangedProviderRef.current = false
      userTypedModelRef.current = false
      prevWeekRef.current = weekStart
      const initProvider = settingsAiProvider ?? 'codex'
      setDetecting(true)
      setError(null)
      setProposal(null)
      setProposalWeek(null)
      setSelected(new Set())
      setProvider(initProvider)
      setModel(defaultModelFor(initProvider, providersRef.current, settingsAiProvider, settingsAiModel))
      void loadProviders()
    } else if (!open && wasOpenRef.current) {
      wasOpenRef.current = false
      runSeqRef.current += 1
    }
  }, [open, settingsAiProvider, settingsAiModel, loadProviders, weekStart])

  useEffect(() => {
    if (!open) {
      prevWeekRef.current = weekStart
      return
    }
    if (prevWeekRef.current === weekStart) return
    prevWeekRef.current = weekStart
    runSeqRef.current += 1
    if (runningRef.current) {
      runningRef.current = false
      void api.cancelAiPlan()
    }
    setRunning(false)
    setProposal(null)
    setProposalWeek(null)
    setSelected(new Set())
    setError(null)
  }, [open, weekStart])

  const cancelRun = () => {
    runSeqRef.current += 1
    runningRef.current = false
    void api.cancelAiPlan()
    setRunning(false)
  }

  const handleClose = () => {
    if (applying) return
    if (running) cancelRun()
    else runSeqRef.current += 1
    onClose()
  }

  const activeStatus = providers.find((p) => p.id === provider)
  const anyReady = providers.some((p) => p.ready)
  const providerBlocked = detecting || Boolean(activeStatus && !activeStatus.ready)
  const ollamaModels = provider === 'ollama' ? activeStatus?.models ?? [] : []
  const effectiveOllamaModel = ollamaModels.includes(model) ? model : ollamaModels[0] ?? ''

  const runPlan = async (chosenPreset: AiPreset) => {
    const targetWeek = weekStart
    if (!targetWeek || running || applying || providerBlocked) return
    const seq = ++runSeqRef.current
    const effectiveModel =
      provider === 'ollama'
        ? effectiveOllamaModel || model.trim() || null
        : model.trim() || null
    setPreset(chosenPreset)
    runningRef.current = true
    setRunning(true)
    setError(null)
    setProposal(null)
    setProposalWeek(null)
    try {
      const result = await api.runAiPlan({
        weekStart: targetWeek,
        provider,
        model: effectiveModel,
        preset: chosenPreset,
        userPrompt: promptText.trim(),
      })
      if (seq !== runSeqRef.current || !mountedRef.current) return
      setProposal(result)
      setProposalWeek(targetWeek)
      setSelected(new Set(result.mutations.map((_, idx) => idx)))
    } catch (err) {
      if (seq !== runSeqRef.current || !mountedRef.current) return
      setError(errorMessage(err))
    } finally {
      if (seq === runSeqRef.current) {
        runningRef.current = false
        if (mountedRef.current) setRunning(false)
      }
    }
  }

  const applySelected = async () => {
    const targetWeek = proposalWeek ?? weekStart
    if (!proposal || !targetWeek || applying) return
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
        weekStart: targetWeek,
        provider: proposal.provider,
        label,
        mutations: picked,
      })
      const actorLabel = formatActorLabel(`ai:${proposal.provider}`)
      if (mountedRef.current) {
        setProposal(null)
        setProposalWeek(null)
        setSelected(new Set())
      }
      const skippedMsg = res.skipped > 0 ? ` (${res.skipped} skipped due to newer edits)` : ''
      try {
        await onChanged()
        onNotice(`Applied ${res.applied} update(s) via ${actorLabel}${skippedMsg}`)
      } catch (refreshErr) {
        onNotice(
          `Applied ${res.applied} update(s) via ${actorLabel}${skippedMsg}; refresh failed: ${errorMessage(refreshErr)}`,
        )
      }
      if (!mountedRef.current) return
      onClose()
    } catch (err) {
      const msg = errorMessage(err)
      if (mountedRef.current) setError(msg)
      else onNotice(msg)
    } finally {
      if (mountedRef.current) setApplying(false)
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

  return (
    <ModalDialog
      open={open}
      title="Ask Kuro"
      onClose={handleClose}
      closeDisabled={applying}
      footer={
        <>
          <button type="button" className="ghost-btn" disabled={applying} onClick={handleClose}>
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
      <div className="tool-row">
        <div className="field-grow">
          <label className="shortcut-status" htmlFor="kf-ask-provider">
            Provider
          </label>
          <select
            id="kf-ask-provider"
            className="row-input"
            value={provider}
            disabled={running}
            onChange={(e) => {
              const next = e.target.value
              userChangedProviderRef.current = true
              userTypedModelRef.current = false
              setProvider(next)
              setModel(defaultModelFor(next, providers, settingsAiProvider, settingsAiModel))
            }}
          >
            {providers.length > 0
              ? providers.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.label} ({p.ready ? 'Ready' : 'Setup needed'})
                  </option>
                ))
              : FALLBACK_PROVIDERS.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.label} (Checking…)
                  </option>
                ))}
          </select>
        </div>

        <div className="field-grow">
          <label className="shortcut-status" htmlFor="kf-ask-model">
            Model
          </label>
          {ollamaModels.length > 0 ? (
            <select
              id="kf-ask-model"
              className="row-input"
              value={effectiveOllamaModel}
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
        <div className="tool-row spread">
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

      <div className="tool-row">
        {PRESETS.map((p) => (
          <button
            key={p.id}
            type="button"
            className={preset === p.id ? 'ghost-btn active-chip' : 'ghost-btn'}
            disabled={running || applying || providerBlocked}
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
        <div className="tool-row end">
          {running ? (
            <button type="button" className="ghost-btn" onClick={cancelRun}>
              Cancel
            </button>
          ) : (
            <button
              type="button"
              className="ghost-btn"
              disabled={applying || providerBlocked}
              onClick={() =>
                void runPlan(promptText.trim() ? 'custom' : preset === 'custom' ? 'rebalance' : preset)
              }
            >
              Generate Plan
            </button>
          )}
        </div>
      </div>

      {running && (
        <div className="loading kf-loading-pup" role="status" aria-live="polite">
          <KuroPup mood="happy" width={44} />
          <span>Asking {formatActorLabel(`ai:${provider}`)} for a weekly plan…</span>
        </div>
      )}

      {error && (
        <div className="loading kf-error-pup" role="alert">
          <KuroPup mood="sorry" width={48} />
          <div className="row-body-flex">{error}</div>
        </div>
      )}

      {proposal && (
        <AskKuroProposal
          proposal={proposal}
          selected={selected}
          onToggle={toggleIndex}
          onSelectAll={() => setSelected(new Set(proposal.mutations.map((_, i) => i)))}
          onClearSelection={() => setSelected(new Set())}
        />
      )}
    </ModalDialog>
  )
}
