import { api, isTauriRuntime } from '../api'
import { parseInlineMarkdown } from './markdown'

export function InlineMarkdown({ textMd }: { textMd: string }) {
  return (
    <>
      {parseInlineMarkdown(textMd).map((tok, i) => {
        switch (tok.kind) {
          case 'bold':
            return <strong key={i}>{tok.value}</strong>
          case 'italic':
            return <em key={i}>{tok.value}</em>
          case 'code':
            return <code key={i}>{tok.value}</code>
          case 'link':
            return (
              <a
                key={i}
                href={tok.href}
                target="_blank"
                rel="noopener noreferrer"
                onClick={(e) => {
                  e.stopPropagation()
                  if (isTauriRuntime()) {
                    e.preventDefault()
                    void api.openExternalUrl(tok.href)
                  }
                }}
              >
                {tok.label}
              </a>
            )
          default:
            return <span key={i}>{tok.value}</span>
        }
      })}
    </>
  )
}
