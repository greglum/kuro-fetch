import { describe, expect, it } from 'vitest'
import { formatActorLabel } from './aiActors'

describe('formatActorLabel', () => {
  it('maps known providers and ignores Object.prototype keys', () => {
    expect(formatActorLabel('desktop')).toBe('Desktop')
    expect(formatActorLabel('ai:claude')).toBe('Claude')
    expect(formatActorLabel('mcp:codex')).toBe('Codex')
    expect(formatActorLabel('mcp:__proto__')).toBe('__proto__')
    expect(formatActorLabel('mcp:constructor')).toBe('Constructor')
    expect(typeof formatActorLabel('mcp:__proto__')).toBe('string')
  })
})
