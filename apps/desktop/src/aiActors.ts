const KNOWN_LABELS: Record<string, string> = {
  claude: 'Claude',
  'claude-code': 'Claude Code',
  codex: 'Codex',
  'openai-codex': 'Codex',
  agy: 'Antigravity',
  antigravity: 'Antigravity',
  grok: 'Grok',
  'grok-build': 'Grok Build',
  cursor: 'Grok Build',
  ollama: 'Ollama',
}

export function isExternalMcpActor(actor: string): boolean {
  const norm = actor.trim().toLowerCase()
  return norm === 'mcp' || norm.startsWith('mcp:')
}

export function isAiActor(actor: string): boolean {
  const norm = actor.trim().toLowerCase()
  return norm === 'mcp' || norm.startsWith('mcp:') || norm.startsWith('ai:')
}

export function formatActorLabel(actor: string): string {
  const norm = actor.trim().toLowerCase()
  if (norm === 'desktop') return 'Desktop'
  if (norm === 'mcp') return 'MCP'
  if (norm === 'ai') return 'AI'

  const slug = norm.startsWith('mcp:')
    ? norm.slice(4)
    : norm.startsWith('ai:')
      ? norm.slice(3)
      : ''
  if (!slug) return 'Unknown'
  if (KNOWN_LABELS[slug]) return KNOWN_LABELS[slug]

  for (const [key, label] of Object.entries(KNOWN_LABELS)) {
    if (slug.startsWith(key)) return label
  }
  return slug.charAt(0).toUpperCase() + slug.slice(1)
}
