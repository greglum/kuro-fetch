// Live UI gate: 68 cells (48 slate view + 8 slate desktop modal + 2 slate 390px ask modal + 10 oceanic spot-checks).
// Each cell must have zero serious/critical axe violations, no horizontal overflow, and no
// console or page errors. Usage: node scripts/ui-matrix.mjs [--shots <dir>] [--base <url>]
import { spawn } from 'node:child_process'
import { mkdirSync, readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright-core'

const args = process.argv.slice(2)
const flag = (name) => {
  const i = args.indexOf(name)
  return i >= 0 ? args[i + 1] : undefined
}
const base = flag('--base') ?? 'http://127.0.0.1:1420'
const shots = flag('--shots')
const chromePath = process.env.CHROME_PATH
if (!chromePath) {
  console.error('Set CHROME_PATH to a Chromium or headless-shell binary (never installed Google Chrome).')
  process.exit(2)
}

const THEMES = ['light', 'dark']
const require = createRequire(import.meta.url)
const axeSource = readFileSync(require.resolve('axe-core/axe.min.js'), 'utf8')

// One declarative list of every cell: [route query, surface, density, theme, width, height].
const cells = []
const addCell = (name, query, surface, density, theme, width, height) =>
  cells.push({ name: `${name}/${surface}/${density}/${theme}/${width}`, query, surface, density, theme, width, height })
for (const theme of THEMES) {
  for (const view of ['today', 'week', 'review', 'workback'])
    for (const density of ['comfortable', 'compact'])
      for (const [w, h] of [[1280, 840], [900, 700], [390, 844]])
        addCell(view, `view=${view}`, 'slate', density, theme, w, h)
  for (const modal of ['settings', 'activity', 'capture', 'ask'])
    addCell(modal, `view=week&modal=${modal}`, 'slate', 'comfortable', theme, 1280, 840)
  addCell('ask', 'view=week&modal=ask', 'slate', 'comfortable', theme, 390, 844)
  for (const view of ['today', 'week', 'workback'])
    addCell(view, `view=${view}`, 'oceanic', 'comfortable', theme, 1280, 840)
  for (const modal of ['settings', 'activity'])
    addCell(modal, `view=week&modal=${modal}`, 'oceanic', 'comfortable', theme, 1280, 840)
}

async function reachable(url) {
  try {
    return (await fetch(url)).ok
  } catch {
    return false
  }
}

let server = null
if (!(await reachable(base))) {
  const vite = join(dirname(require.resolve('vite/package.json')), 'bin', 'vite.js')
  server = spawn(process.execPath, [vite, '--port', new URL(base).port || '1420', '--strictPort'], {
    cwd: fileURLToPath(new URL('..', import.meta.url)),
    stdio: 'ignore',
  })
  for (let i = 0; i < 50 && !(await reachable(base)); i++) await new Promise((r) => setTimeout(r, 200))
  if (!(await reachable(base))) {
    server.kill()
    throw new Error(`Vite dev server not reachable at ${base} after 10s`)
  }
}

let browser = null
const failures = []

async function checkPage({ name, query, surface, density, theme, width, height }) {
  const page = await browser.newPage({ viewport: { width, height }, colorScheme: theme })
  try {
    const errors = []
    page.on('console', (m) => m.type() === 'error' && errors.push(m.text()))
    page.on('pageerror', (e) => errors.push(e.message))
    const url = `${base}/?${query}&surface=${surface}&density=${density}&theme=${theme}`
    const expectsModal = url.includes('modal=')
    await page.goto(url, {
      waitUntil: 'networkidle',
    })
    await page.waitForFunction(
      ([d, s, t, m]) => {
        const root = document.documentElement
        return (
          Boolean(document.querySelector('.app-shell')) &&
          !document.querySelector('.loading') &&
          (!m || Boolean(document.querySelector('dialog.kf-dialog[open]'))) &&
          (root.getAttribute('data-density') || 'comfortable') === d &&
          (root.getAttribute('data-surface') || 'oceanic') === s &&
          root.getAttribute('data-theme') === t
        )
      },
      [density, surface, theme, expectsModal],
    )
    await page.addScriptTag({ content: axeSource })
    const result = await page.evaluate(async () => {
      const axe = await window.axe.run(document, { runOnly: ['wcag2a', 'wcag2aa', 'wcag21aa'] })
      const root = document.documentElement
      return {
        violations: axe.violations
          .filter((v) => v.impact === 'serious' || v.impact === 'critical')
          .map((v) => `${v.id} (${v.nodes.length})`),
        overflow: root.scrollWidth > root.clientWidth,
      }
    })
    if (shots) {
      mkdirSync(shots, { recursive: true })
      await page.screenshot({ path: join(shots, `${name.replaceAll('/', '-')}.png`), fullPage: true })
    }
    if (result.violations.length || result.overflow || errors.length)
      failures.push({ cell: name, ...result, errors })
  } catch (e) {
    failures.push({ cell: name, violations: [], overflow: false, errors: [`cell aborted: ${e.message}`] })
  } finally {
    await page.close()
  }
}

try {
  browser = await chromium.launch({ executablePath: chromePath })
  for (const cell of cells) await checkPage(cell)
} finally {
  await browser?.close()
  server?.kill()
}

console.log(JSON.stringify({ cells: cells.length, failed: failures.length, failures }, null, 2))
process.exit(failures.length ? 1 : 0)
