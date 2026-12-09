// Live UI gate: 58 slate cells (views x densities x themes x widths + 4 desktop + 2 mobile modals) + 10 oceanic spot-checks = 68 cells.
// Each cell must have zero serious/critical axe violations, no horizontal overflow, and no
// console or page errors. Usage: node scripts/ui-matrix.mjs [--shots <dir>] [--base <url>]
import { spawn } from 'node:child_process'
import { mkdirSync, readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join } from 'node:path'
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

const VIEWS = ['today', 'week', 'review', 'workback']
const DENSITIES = ['comfortable', 'compact']
const THEMES = ['light', 'dark']
const SIZES = [
  [1280, 840],
  [900, 700],
  [390, 844],
]
const MODALS = ['settings', 'activity', 'capture', 'ask']
const axeSource = readFileSync(createRequire(import.meta.url).resolve('axe-core/axe.min.js'), 'utf8')

async function reachable(url) {
  try {
    return (await fetch(url)).ok
  } catch {
    return false
  }
}

let server = null
if (!(await reachable(base))) {
  server = spawn('pnpm', ['exec', 'vite', '--port', '1420', '--strictPort'], { stdio: 'ignore' })
  for (let i = 0; i < 50 && !(await reachable(base)); i++) await new Promise((r) => setTimeout(r, 200))
}

const browser = await chromium.launch({ executablePath: chromePath })
const failures = []
let cells = 0

async function checkPage(cell, url, surface, density, theme, width, height) {
  cells++
  const page = await browser.newPage({ viewport: { width, height }, colorScheme: theme })
  const errors = []
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()))
  page.on('pageerror', (e) => errors.push(e.message))
  await page.goto(url, { waitUntil: 'networkidle' })
  await page.waitForFunction(
    ([d, s, t]) => {
      const root = document.documentElement
      return (
        Boolean(document.querySelector('.app-shell')) &&
        (root.getAttribute('data-density') || 'comfortable') === d &&
        (root.getAttribute('data-surface') || 'oceanic') === s &&
        root.getAttribute('data-theme') === t
      )
    },
    [density, surface, theme],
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
    await page.screenshot({ path: join(shots, `${cell.replaceAll('/', '-')}.png`), fullPage: true })
  }
  if (result.violations.length || result.overflow || errors.length)
    failures.push({ cell, ...result, errors })
  await page.close()
}

try {
  for (const view of VIEWS)
    for (const density of DENSITIES)
      for (const theme of THEMES)
        for (const [width, height] of SIZES) {
          const cell = `${view}/slate/${density}/${theme}/${width}`
          await checkPage(
            cell,
            `${base}/?view=${view}&surface=slate&density=${density}&theme=${theme}`,
            'slate',
            density,
            theme,
            width,
            height,
          )
        }
  for (const modal of MODALS)
    for (const theme of THEMES) {
      await checkPage(
        `${modal}/slate/comfortable/${theme}/1280`,
        `${base}/?view=week&modal=${modal}&surface=slate&density=comfortable&theme=${theme}`,
        'slate',
        'comfortable',
        theme,
        1280,
        840,
      )
    }
  for (const theme of THEMES) {
    await checkPage(
      `ask/slate/comfortable/${theme}/390`,
      `${base}/?view=week&modal=ask&surface=slate&density=comfortable&theme=${theme}`,
      'slate',
      'comfortable',
      theme,
      390,
      844,
    )
  }
  for (const view of ['today', 'week', 'workback'])
    for (const theme of THEMES) {
      await checkPage(
        `${view}/oceanic/comfortable/${theme}/1280`,
        `${base}/?view=${view}&surface=oceanic&density=comfortable&theme=${theme}`,
        'oceanic',
        'comfortable',
        theme,
        1280,
        840,
      )
    }
  for (const modal of ['settings', 'activity'])
    for (const theme of THEMES) {
      await checkPage(
        `${modal}/oceanic/comfortable/${theme}/1280`,
        `${base}/?view=week&modal=${modal}&surface=oceanic&density=comfortable&theme=${theme}`,
        'oceanic',
        'comfortable',
        theme,
        1280,
        840,
      )
    }
} finally {
  await browser.close()
  server?.kill()
}

console.log(JSON.stringify({ cells, failed: failures.length, failures }, null, 2))
process.exit(failures.length ? 1 : 0)
