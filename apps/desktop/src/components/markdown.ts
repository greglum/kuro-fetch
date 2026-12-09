export type InlineToken =
  | { kind: 'text'; value: string }
  | { kind: 'bold'; value: string }
  | { kind: 'italic'; value: string }
  | { kind: 'code'; value: string }
  | { kind: 'link'; label: string; href: string }

// Obsidian links may only open notes: `obsidian://new` and friends can create or overwrite them.
const SAFE_URL = /^(https?:|mailto:|obsidian:\/\/open\?)/i

/**
 * Parse inline CommonMark subset (`**bold**`, `*italic*`, `` `code` ``, `[label](url)`) into
 * typed tokens so React renders elements without `dangerouslySetInnerHTML`.
 */
export function parseInlineMarkdown(input: string): InlineToken[] {
  const tokens: InlineToken[] = []
  const pattern =
    /(\*\*([^*\n]+)\*\*|\*([^*\n]+)\*|`([^`\n]+)`|\[([^\]\n]+)\]\(((?:[^()\s]|\([^()\s]*\))+)\))/g
  let cursor = 0
  let match: RegExpExecArray | null

  while ((match = pattern.exec(input)) !== null) {
    if (match.index > cursor) {
      tokens.push({ kind: 'text', value: input.slice(cursor, match.index) })
    }
    if (match[2] !== undefined) {
      tokens.push({ kind: 'bold', value: match[2] })
    } else if (match[3] !== undefined) {
      tokens.push({ kind: 'italic', value: match[3] })
    } else if (match[4] !== undefined) {
      tokens.push({ kind: 'code', value: match[4] })
    } else if (match[5] !== undefined && match[6] !== undefined) {
      if (SAFE_URL.test(match[6])) {
        tokens.push({ kind: 'link', label: match[5], href: match[6] })
      } else {
        tokens.push({ kind: 'text', value: match[5] })
      }
    }
    cursor = pattern.lastIndex
  }

  if (cursor < input.length) {
    tokens.push({ kind: 'text', value: input.slice(cursor) })
  }
  return tokens
}

export function plainTextFromMarkdown(input: string): string {
  return parseInlineMarkdown(input)
    .map((tok) => (tok.kind === 'link' ? tok.label : tok.value))
    .join('')
}

export function formatMinutes(minutes: number): string {
  if (minutes <= 0) return '0m'
  const h = Math.floor(minutes / 60)
  const m = minutes % 60
  if (h === 0) return `${m}m`
  if (m === 0) return `${h}h`
  return `${h}h${m}m`
}
