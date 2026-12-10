import { addDaysIso, formatLocalIso } from './domain'
import type { Block, DayKey, Goal, Routine, Settings } from './types'

export function currentLocalMonday(d = new Date()): string {
  const local = new Date(d.getFullYear(), d.getMonth(), d.getDate())
  const shift = (local.getDay() + 6) % 7
  local.setDate(local.getDate() - shift)
  return formatLocalIso(local)
}

function queryParam(key: string): string | null {
  if (typeof window === 'undefined') return null
  return new URLSearchParams(window.location.search).get(key)
}

function initialSettings(): Settings {
  const densityParam = queryParam('density')
  const surfaceParam = queryParam('surface')
  const themeParam = queryParam('theme')
  return {
    theme: themeParam === 'light' || themeParam === 'dark' ? themeParam : 'system',
    density: densityParam === 'compact' ? 'compact' : 'comfortable',
    surface: surfaceParam === 'oceanic' ? 'oceanic' : 'slate',
    accent: 'cerulean',
    dayHours: 8,
    captureShortcut: 'CmdOrCtrl+Alt+W',
    obsidianDir: null,
    aiProvider: null,
    aiModel: null,
    aiOllamaUrl: null,
  }
}

export function createInitialState() {
  const thisMonday = currentLocalMonday()
  const prevMonday = addDaysIso(thisMonday, -7)
  const settings = initialSettings()

  const goals: Goal[] = [
    { id: 'g-core', name: 'Core Reliability', hue: 0, archived: false, updatedAt: '2026-12-07T08:00:00Z' },
    { id: 'g-ux', name: 'Design Craft', hue: 1, archived: false, updatedAt: '2026-12-07T08:00:00Z' },
    { id: 'g-perf', name: 'Fast Launch', hue: 2, archived: false, updatedAt: '2026-12-07T08:00:00Z' },
    { id: 'g-ios', name: 'iOS Companion', hue: 4, archived: false, updatedAt: '2026-12-07T08:00:00Z' },
  ]

  const routines: Routine[] = [
    {
      id: 'rt-plan',
      textMd: 'Review calendar capacity & top 2 priorities',
      days: ['mon', 'wed', 'fri'],
      minutes: 15,
      goalId: 'g-core',
      updatedAt: '2026-12-07T08:00:00Z',
    },
  ]

  const mk = (
    id: string,
    weekId: string,
    dayKey: DayKey,
    kind: Block['kind'],
    textMd: string,
    done: boolean,
    minutes: number | null,
    carries: number,
    goalId: string | null,
    sortKey: string,
  ): Block => ({
    id,
    weekId,
    dayKey,
    kind,
    textMd,
    done,
    minutes,
    carries,
    goalId,
    sortKey,
    updatedAt: '2026-12-07T09:00:00Z',
  })

  const curId = `wk-${thisMonday}`
  const prevId = `wk-${prevMonday}`

  const blocks: Block[] = [
    mk('b-1', curId, 'mon', 'event', '**09:30** Architecture sync', false, 60, 0, null, 'a'),
    mk('b-2', curId, 'mon', 'todo', 'Ship **SQLite WAL** undo log & FTS5 sync', true, 90, 0, 'g-core', 'b'),
    mk('b-3', curId, 'mon', 'todo', 'Benchmark 10k block `search_blocks` latency', false, 45, 0, 'g-perf', 'c'),
    mk('b-4', curId, 'tue', 'event', '**11:00** Design critique with team', false, 60, 0, null, 'a'),
    mk('b-5', curId, 'tue', 'todo', 'Refine Shelfwake capacity bars & schedule shelf', false, 120, 0, 'g-ux', 'b'),
    mk('b-6', curId, 'tue', 'todo', 'Migrate dialogs to native `<dialog>`', false, 60, 2, 'g-ux', 'c'),
    mk('b-7', curId, 'wed', 'todo', 'Wire capacity-aware workback DAG scheduler', false, 120, 0, 'g-core', 'a'),
    mk('b-8', curId, 'thu', 'todo', 'Profile release `.app` startup timing', false, 90, 0, 'g-perf', 'a'),
    mk('b-9', curId, 'fri', 'todo', 'Export Obsidian weekly digest & close week', false, 45, 0, 'g-core', 'a'),
    mk('b-10', curId, 'weekend', 'text', 'Long trail run + sketch iOS widget cards', false, 60, 0, null, 'a'),
    mk('b-11', curId, 'notes', 'todo', 'Triage carried backlog from last sprint', false, 30, 3, 'g-core', 'a'),
    mk('b-12', curId, 'notes', 'text', 'Keep `kuro-fetch-core` zero-Tauri for [UniFFI](https://mozilla.github.io/uniffi-rs/)', false, null, 0, null, 'b'),
    mk('b-prev-1', prevId, 'mon', 'todo', 'Scaffold pure-Rust planner core', true, 180, 0, 'g-core', 'a'),
    mk('b-prev-2', prevId, 'thu', 'todo', 'Wire EventKit Obj-C bridge', true, 120, 0, 'g-core', 'b'),
    mk('ice-1', 'wm-icebox', 'notes', 'todo', 'Prototype SwiftUI WidgetKit timeline provider', false, 120, 0, 'g-ios', 'a'),
    mk('ice-2', 'wm-icebox', 'notes', 'todo', 'Add keyboard voice capture hook', false, 90, 0, 'g-ux', 'b'),
  ]

  const intentions: Record<string, string> = {
    [thisMonday]: 'Ship an objectively faster, calmer, local-first planner on macOS.',
    [prevMonday]: 'Establish core SQLite schema and EventKit integration.',
  }

  return { thisMonday, settings, goals, routines, blocks, intentions }
}
