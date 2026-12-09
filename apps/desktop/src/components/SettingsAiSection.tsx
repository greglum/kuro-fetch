import { useCallback, useEffect, useRef, useState } from 'react'
import { api, errorMessage } from '../api'
import type { AiProviderStatus, McpConnectInfo, Settings, SettingsPatch } from '../types'

interface SettingsAiSectionProps {
  open: boolean
  settings: Settings
  onUpdate: (patch: SettingsPatch) => void
  onNotice?: (msg: string) => void
}

const DEFAULT_OLLAMA = 'http://127.0.0.1:11434'

export function SettingsAiSection({ open, settings, onUpdate, onNotice }: SettingsAiSectionProps) {
  const [providers, setProviders] = useState<AiProviderStatus[]>([])
  const [mcpInfo, setMcpInfo] = useState<McpConnectInfo | null>(null)
  const [loading, setLoading] = useState(false)
  const [copiedId, setCopiedId] = useState<string | null>(null)
  const [modelInput, setModelInput] = useState(settings.aiModel || '')
  const [ollamaInput, setOllamaInput] = useState(settings.aiOllamaUrl || DEFAULT_OLLAMA)
  const seqRef = useRef(0)
  const copyTimerRef = useRef<number | null>(null)

  useEffect(() => {
    setModelInput(settings.aiModel || '')
    setOllamaInput(settings.aiOllamaUrl || DEFAULT_OLLAMA)
  }, [settings.aiModel, settings.aiOllamaUrl, open])

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current)
    }
  }, [])

  const loadAi = useCallback(
    async (overrideUrl?: string) => {
      const seq = ++seqRef.current
      setLoading(true)
      try {
        const [prov, mcp] = await Promise.all([
          api.detectAiProviders(overrideUrl || settings.aiOllamaUrl || undefined),
          api.getMcpConnectInfo(),
        ])
        if (seq !== seqRef.current) return
        setProviders(prov)
        setMcpInfo(mcp)
      } catch (err) {
        if (seq === seqRef.current) onNotice?.(errorMessage(err))
      } finally {
        if (seq === seqRef.current) setLoading(false)
      }
    },
    [onNotice, settings.aiOllamaUrl],
  )

  useEffect(() => {
    if (open) void loadAi()
    else seqRef.current += 1
    return () => {
      seqRef.current += 1
    }
  }, [open, loadAi])

  const copyText = async (id: string, value: string, label: string) => {
    try {
      if (!navigator.clipboard) throw new Error('Clipboard unavailable')
      await navigator.clipboard.writeText(value)
      setCopiedId(id)
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current)
      copyTimerRef.current = window.setTimeout(() => {
        copyTimerRef.current = null
        setCopiedId((cur) => (cur === id ? null : cur))
      }, 1800)
      onNotice?.(`Copied ${label}`)
    } catch {
      onNotice?.('Copy failed; select the command manually')
    }
  }

  const commitModel = () => {
    const clean = modelInput.trim()
    if (clean !== (settings.aiModel || '')) onUpdate({ aiModel: clean })
  }

  const commitOllamaUrl = () => {
    const clean = ollamaInput.trim()
    const target = clean === DEFAULT_OLLAMA ? '' : clean
    if (target !== (settings.aiOllamaUrl || '')) {
      onUpdate({ aiOllamaUrl: target })
    }
  }

  const activeProvider = settings.aiProvider || ''
  const ollama = providers.find((p) => p.id === 'ollama')
  const ollamaModels = ollama?.models ?? []

  return (
    <>
      <div className="settings-section">
        <div className="tool-row spread">
          <div className="settings-label">AI Providers (In-App &quot;Ask Kuro&quot;)</div>
          <button type="button" className="ghost-btn" onClick={() => void loadAi()} disabled={loading}>
            {loading ? 'Checking…' : 'Refresh'}
          </button>
        </div>
        <div className="shortcut-status">
          Connects directly to your unmodified local CLIs (claude, codex, agy, grok) using their own
          logins, or local Ollama. Proposals always preview before saving.
        </div>

        <div className="ai-provider-list" role="group" aria-label="Default AI provider">
          {providers.map((p) => {
            const selected = activeProvider === p.id
            return (
              <div key={p.id} className="ai-provider-row">
                <div className="ai-provider-main">
                  <button
                    type="button"
                    aria-pressed={selected}
                    className={selected ? 'ghost-btn active-chip' : 'ghost-btn'}
                    onClick={() => {
                      const next = selected ? '' : p.id
                      const nextModel = next === 'ollama' ? (ollamaModels[0] ?? '') : ''
                      setModelInput(nextModel)
                      onUpdate({ aiProvider: next, aiModel: nextModel })
                    }}
                  >
                    {p.label}
                  </button>
                  <span className={p.ready ? 'status-badge done' : 'status-badge'}>
                    {p.ready ? 'Ready' : p.installed ? 'Sign in' : 'Missing'}
                  </span>
                </div>
                <div className="shortcut-status">
                  {p.version ? `${p.version} · ` : ''}
                  {p.detail}
                </div>
              </div>
            )
          })}
        </div>

        <div className="tool-row">
          <div className="field-grow">
            <label className="shortcut-status" htmlFor="kf-ai-model">
              Model override (optional)
            </label>
            {activeProvider === 'ollama' && ollamaModels.length > 0 ? (
              <select
                id="kf-ai-model"
                className="row-input"
                value={settings.aiModel || ollamaModels[0] || ''}
                onChange={(e) => onUpdate({ aiModel: e.target.value })}
              >
                {ollamaModels.map((m) => (
                  <option key={m} value={m}>
                    {m}
                  </option>
                ))}
              </select>
            ) : (
              <input
                id="kf-ai-model"
                type="text"
                className="row-input"
                placeholder="CLI default model"
                value={modelInput}
                onChange={(e) => setModelInput(e.target.value)}
                onBlur={commitModel}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault()
                    commitModel()
                  }
                }}
              />
            )}
          </div>

          <div className="field-grow">
            <label className="shortcut-status" htmlFor="kf-ollama-url">
              Local Ollama URL (loopback only)
            </label>
            <input
              id="kf-ollama-url"
              type="text"
              className="row-input"
              value={ollamaInput}
              placeholder={DEFAULT_OLLAMA}
              onChange={(e) => setOllamaInput(e.target.value)}
              onBlur={commitOllamaUrl}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault()
                  commitOllamaUrl()
                }
              }}
            />
          </div>
        </div>
      </div>

      {mcpInfo && (
        <div className="settings-section">
          <div className="settings-label">Connect External CLIs via MCP</div>
          <div className="shortcut-status">
            Register kuro-fetch-mcp with your CLI so external terminal sessions read and update your
            live week with violet AI attribution and full Undo history.
          </div>
          {mcpInfo.translocated && (
            <div className="meta-pill carry">
              App is running from a temporary translocated folder. Move Kuro Fetch to Applications
              before registering this path.
            </div>
          )}
          <div className="shortcut-status">
            Binary: <code className="ai-code-line">{mcpInfo.mcpBinPath}</code>
            {!mcpInfo.mcpBinExists ? ' (build kuro-fetch-mcp first)' : ''}
          </div>
          <div className="ai-provider-list">
            {mcpInfo.clients.map((c) => (
              <div key={c.id} className="ai-command-row">
                <div className="tool-row spread">
                  <strong>{c.label}</strong>
                  <button
                    type="button"
                    className="ghost-btn"
                    onClick={() => void copyText(c.id, c.command, `${c.label} MCP command`)}
                  >
                    {copiedId === c.id ? 'Copied' : 'Copy'}
                  </button>
                </div>
                <code className="ai-code-line">{c.command}</code>
              </div>
            ))}
            <div className="ai-command-row">
              <div className="tool-row spread">
                <strong>Claude Desktop JSON</strong>
                <button
                  type="button"
                  className="ghost-btn"
                  onClick={() =>
                    void copyText('desktop-json', mcpInfo.desktopConfigJson, 'Claude Desktop JSON')
                  }
                >
                  {copiedId === 'desktop-json' ? 'Copied' : 'Copy'}
                </button>
              </div>
              <code className="ai-code-line">{mcpInfo.desktopConfigJson}</code>
            </div>
          </div>

          <div className="settings-label" style={{ marginTop: 4 }}>
            Planning Prompt Recipes
          </div>
          <div className="tool-row">
            {mcpInfo.promptRecipes.map((r) => (
              <button
                key={r.id}
                type="button"
                className="ghost-btn"
                onClick={() => void copyText(`recipe-${r.id}`, r.prompt, r.title)}
              >
                {copiedId === `recipe-${r.id}` ? 'Copied' : `Copy: ${r.title}`}
              </button>
            ))}
          </div>
        </div>
      )}
    </>
  )
}
