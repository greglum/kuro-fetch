import type { ActivityEntry, Block, UndoStatus } from './types'

type BlockSnapshotMap = Record<string, Block | null>

interface FixtureActivityRecord extends ActivityEntry {
  beforeById: BlockSnapshotMap
  afterById: BlockSnapshotMap
}

function blocksEqual(a: Block | null, b: Block | null): boolean {
  if (!a && !b) return true
  if (!a || !b) return false
  return (
    a.weekId === b.weekId &&
    a.dayKey === b.dayKey &&
    a.kind === b.kind &&
    a.textMd === b.textMd &&
    a.done === b.done &&
    a.minutes === b.minutes &&
    a.carries === b.carries &&
    a.goalId === b.goalId &&
    a.sortKey === b.sortKey
  )
}

function diffBlockSnapshots(
  beforeBlocks: Block[],
  afterBlocks: Block[],
): { beforeById: BlockSnapshotMap; afterById: BlockSnapshotMap } {
  const beforeMap = new Map(beforeBlocks.map((b) => [b.id, b]))
  const afterMap = new Map(afterBlocks.map((b) => [b.id, b]))
  const beforeById: BlockSnapshotMap = {}
  const afterById: BlockSnapshotMap = {}
  for (const id of new Set([...beforeMap.keys(), ...afterMap.keys()])) {
    const b = beforeMap.get(id) ?? null
    const a = afterMap.get(id) ?? null
    if (!blocksEqual(b, a)) {
      beforeById[id] = b ? structuredClone(b) : null
      afterById[id] = a ? structuredClone(a) : null
    }
  }
  return { beforeById, afterById }
}

function blocksMatchSnapshot(blocks: Block[], expected: BlockSnapshotMap): boolean {
  const byId = new Map(blocks.map((b) => [b.id, b]))
  for (const [id, target] of Object.entries(expected)) {
    if (!blocksEqual(byId.get(id) ?? null, target)) return false
  }
  return true
}

function applyBlockSnapshots(blocks: Block[], target: BlockSnapshotMap): void {
  for (const [id, snap] of Object.entries(target)) {
    const idx = blocks.findIndex((b) => b.id === id)
    if (idx >= 0) blocks.splice(idx, 1)
    if (snap) blocks.push(structuredClone(snap))
  }
}

function hasLaterAppliedTouch(
  log: FixtureActivityRecord[],
  seq: number,
  afterById: BlockSnapshotMap,
): boolean {
  const ids = Object.keys(afterById)
  return ids.length > 0 && log.some((e) => e.seq > seq && !e.undone && ids.some((id) => id in e.afterById))
}

function maxActiveActivitySeq(log: FixtureActivityRecord[]): number {
  return log.reduce((max, e) => (!e.undone ? Math.max(max, e.seq) : max), 0)
}

function createInitialActivity(blocks: Block[]): FixtureActivityRecord[] {
  const b3 = blocks.find((b) => b.id === 'b-3')
  const b2 = blocks.find((b) => b.id === 'b-2')
  return [
    {
      seq: 3,
      actor: 'mcp:codex',
      label: 'Add item',
      summary: b3?.textMd ?? 'Benchmark 10k block `search_blocks` latency',
      blockCount: 1,
      undone: false,
      reversible: true,
      createdAt: '2026-12-07T09:14:00Z',
      beforeById: b3 ? { [b3.id]: null } : {},
      afterById: b3 ? { [b3.id]: structuredClone(b3) } : {},
    },
    {
      seq: 2,
      actor: 'mcp',
      label: 'Edit text',
      summary: 'Draft superseded API wrapper boundary note',
      blockCount: 1,
      undone: true,
      reversible: false,
      createdAt: '2026-12-07T09:10:00Z',
      beforeById: {},
      afterById: {},
    },
    {
      seq: 1,
      actor: 'desktop',
      label: 'Complete item',
      summary: b2?.textMd ?? 'Ship **SQLite WAL** undo log & FTS5 sync',
      blockCount: 1,
      undone: false,
      reversible: false,
      createdAt: '2026-12-07T09:05:00Z',
      beforeById: b2 ? { [b2.id]: { ...structuredClone(b2), done: false } } : {},
      afterById: b2 ? { [b2.id]: { ...structuredClone(b2), textMd: `${b2.textMd} (initial)` } } : {},
    },
  ]
}

export function createFixtureActivity(blocks: Block[], now: () => string, onMutate: () => void) {
  const activityLog: FixtureActivityRecord[] = createInitialActivity(blocks)
  let seqCounter = 3

  function recordActivity(
    label: string,
    summary: string,
    beforeBlocks: Block[],
    blockCount = 1,
    actor = 'desktop',
  ) {
    for (let i = activityLog.length - 1; i >= 0; i--) {
      if (activityLog[i].undone) activityLog.splice(i, 1)
    }
    const { beforeById, afterById } = diffBlockSnapshots(beforeBlocks, blocks)
    activityLog.unshift({
      seq: ++seqCounter,
      actor,
      label,
      summary,
      blockCount,
      undone: false,
      reversible: true,
      createdAt: now(),
      beforeById,
      afterById,
    })
    if (activityLog.length > 50) activityLog.pop()
    onMutate()
  }

  return {
    recordActivity,

    undoLast: async (): Promise<string | null> => {
      const idx = activityLog.findIndex((a) => !a.undone)
      if (idx < 0) return null
      const entry = activityLog[idx]
      if (!blocksMatchSnapshot(blocks, entry.afterById)) {
        activityLog.splice(idx, 1)
        throw new Error(`'${entry.label}' changed elsewhere since then, so it was skipped`)
      }
      applyBlockSnapshots(blocks, entry.beforeById)
      entry.undone = true
      onMutate()
      return entry.label
    },

    redoLast: async (): Promise<string | null> => {
      const floor = maxActiveActivitySeq(activityLog)
      const revIdx = [...activityLog].reverse().findIndex((a) => a.undone && a.seq > floor)
      if (revIdx < 0) return null
      const idx = activityLog.length - 1 - revIdx
      const entry = activityLog[idx]
      if (!blocksMatchSnapshot(blocks, entry.beforeById)) {
        activityLog.splice(idx, 1)
        throw new Error(`'${entry.label}' changed elsewhere since then, so it was skipped`)
      }
      applyBlockSnapshots(blocks, entry.afterById)
      entry.undone = false
      onMutate()
      return entry.label
    },

    getUndoStatus: async (): Promise<UndoStatus> => {
      const topUndo = activityLog.find((a) => !a.undone)
      const floor = maxActiveActivitySeq(activityLog)
      return {
        canUndo: Boolean(topUndo),
        canRedo: activityLog.some((a) => a.undone && a.seq > floor),
        lastLabel: topUndo?.label ?? null,
      }
    },

    listActivity: async (limit = 40): Promise<ActivityEntry[]> =>
      activityLog.slice(0, limit).map(({ beforeById: _b, afterById, ...entry }) => ({
        ...entry,
        reversible:
          !entry.undone &&
          !hasLaterAppliedTouch(activityLog, entry.seq, afterById) &&
          blocksMatchSnapshot(blocks, afterById),
      })),

    undoActivityEntry: async (seq: number): Promise<string> => {
      const entry = activityLog.find((a) => a.seq === seq)
      if (!entry) throw new Error(`activity entry ${seq} not found`)
      if (entry.undone) throw new Error(`'${entry.label}' is already undone`)
      if (
        hasLaterAppliedTouch(activityLog, entry.seq, entry.afterById) ||
        !blocksMatchSnapshot(blocks, entry.afterById)
      ) {
        throw new Error(`Cannot undo '${entry.label}': one or more items changed since this activity`)
      }
      applyBlockSnapshots(blocks, entry.beforeById)
      entry.undone = true
      onMutate()
      return entry.label
    },
  }
}
