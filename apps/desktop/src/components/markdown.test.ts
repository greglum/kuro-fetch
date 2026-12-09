import { describe, expect, it } from 'vitest'
import { formatMinutes, parseInlineMarkdown, plainTextFromMarkdown } from './markdown'

describe('parseInlineMarkdown', () => {
  it('parses bold, italic, code, and safe links without raw HTML execution', () => {
    const tokens = parseInlineMarkdown(
      'Ship **core** with *tests*, `WAL`, and [spec](https://example.com) + [note](obsidian://open?vault=main)',
    )
    expect(tokens).toEqual([
      { kind: 'text', value: 'Ship ' },
      { kind: 'bold', value: 'core' },
      { kind: 'text', value: ' with ' },
      { kind: 'italic', value: 'tests' },
      { kind: 'text', value: ', ' },
      { kind: 'code', value: 'WAL' },
      { kind: 'text', value: ', and ' },
      { kind: 'link', label: 'spec', href: 'https://example.com' },
      { kind: 'text', value: ' + ' },
      { kind: 'link', label: 'note', href: 'obsidian://open?vault=main' },
    ])
    expect(plainTextFromMarkdown('Ship **core** [spec](https://example.com)')).toBe('Ship core spec')
  })

  it('neutralizes javascript: and data: links and preserves HTML tags as inert text', () => {
    const tokens = parseInlineMarkdown(
      '<img src=x onerror=alert(1)> [click](javascript:alert(1)) [raw](data:text/html,hi) [vault](obsidian://new?file=x&overwrite=true)',
    )
    expect(tokens.every((t) => t.kind === 'text')).toBe(true)
    expect(tokens.map((t) => (t.kind === 'text' ? t.value : '')).join('')).toBe(
      '<img src=x onerror=alert(1)> click raw vault',
    )
  })

  it('handles unclosed link parentheses in linear time without backtracking freeze', () => {
    const adversarial = '[x](' + 'a'.repeat(60)
    const t0 = performance.now()
    const tokens = parseInlineMarkdown(adversarial)
    const elapsedMs = performance.now() - t0
    expect(elapsedMs).toBeLessThan(50)
    expect(tokens).toEqual([{ kind: 'text', value: adversarial }])
  })
})

describe('formatMinutes', () => {
  it('formats hours and minutes cleanly', () => {
    expect(formatMinutes(45)).toBe('45m')
    expect(formatMinutes(120)).toBe('2h')
    expect(formatMinutes(90)).toBe('1h30m')
  })
})
