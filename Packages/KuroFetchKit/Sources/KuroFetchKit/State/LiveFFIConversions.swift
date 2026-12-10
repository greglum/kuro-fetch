#if os(macOS) && canImport(KuroFetchFFI)
import Foundation
import KuroFetchFFI

enum FFIMap {
    static func mapError(_ err: Error) -> KuroStoreError {
        if let e = err as? KuroFfiError {
            switch e {
            case .InvalidDate(let m): return .invalidDate(m)
            case .InvalidDayKey(let m): return .invalidDayKey(m)
            case .InvalidBlockKind(let m): return .invalidBlockKind(m)
            case .NotFound(let m): return .notFound(m)
            case .Validation(let m): return .validation(m)
            case .Database(let m): return .database(m)
            case .Io(let m): return .io(m)
            case .Cancelled: return .cancelled
            case .Timeout(let m): return .timeout(m)
            case .Provider(let m): return .provider(m)
            case .Internal(let m): return .internalError(m)
            }
        }
        return .internalError(err.localizedDescription)
    }

    static func dayKey(_ d: FfiDayKey) -> DayKey {
        switch d {
        case .mon: return .mon
        case .tue: return .tue
        case .wed: return .wed
        case .thu: return .thu
        case .fri: return .fri
        case .weekend: return .weekend
        case .notes: return .notes
        }
    }

    static func ffiDayKey(_ d: DayKey) -> FfiDayKey {
        switch d {
        case .mon: return .mon
        case .tue: return .tue
        case .wed: return .wed
        case .thu: return .thu
        case .fri: return .fri
        case .weekend: return .weekend
        case .notes: return .notes
        }
    }

    static func blockKind(_ k: FfiBlockKind) -> BlockKind {
        switch k {
        case .todo: return .todo
        case .text: return .text
        case .event: return .event
        }
    }

    static func ffiBlockKind(_ k: BlockKind) -> FfiBlockKind {
        switch k {
        case .todo: return .todo
        case .text: return .text
        case .event: return .event
        }
    }

    static func block(_ b: FfiBlock) -> KuroBlock {
        KuroBlock(
            id: b.id, weekId: b.weekId, dayKey: dayKey(b.dayKey), kind: blockKind(b.kind),
            textMd: b.textMd, done: b.done, minutes: b.minutes, carries: b.carries,
            goalId: b.goalId, sortKey: b.sortKey, updatedAt: b.updatedAt
        )
    }

    static func goal(_ g: FfiGoal) -> KuroGoal {
        KuroGoal(id: g.id, name: g.name, hue: g.hue, archived: g.archived, updatedAt: g.updatedAt)
    }

    static func settings(_ s: FfiSettings) -> KuroSettings {
        KuroSettings(
            theme: s.theme, density: s.density, surface: s.surface,
            dayHours: s.dayHours, captureShortcut: s.captureShortcut,
            obsidianDir: s.obsidianDir, obsidianExportSubdir: s.obsidianExportSubdir,
            aiProvider: s.aiProvider,
            aiModel: s.aiModel, aiOllamaUrl: s.aiOllamaUrl,
            calendarAutoSync: s.calendarAutoSync,
            hideMeetingTimes: s.hideMeetingTimes,
            soundEffects: s.soundEffects
        )
    }

    static func weekView(_ w: FfiWeekView) -> WeekView {
        WeekView(
            id: w.id, startDate: w.startDate, intention: w.intention,
            reflectionMd: w.reflectionMd, reviewed: w.reviewed,
            days: w.days.map {
                DayBucket(
                    dayKey: dayKey($0.dayKey),
                    blocks: $0.blocks.map(block),
                    plannedMinutes: $0.plannedMinutes,
                    openTodos: $0.openTodos,
                    doneTodos: $0.doneTodos
                )
            },
            goals: w.goals.map(goal),
            settings: settings(w.settings),
            totalOpen: w.totalOpen,
            totalDone: w.totalDone,
            totalPlannedMinutes: w.totalPlannedMinutes,
            weekCapacityMinutes: w.weekCapacityMinutes,
            dataVersion: w.dataVersion
        )
    }

    static func workbackPlan(_ p: FfiWorkbackPlan) -> WorkbackPlan {
        WorkbackPlan(
            anchorDate: p.anchorDate, mode: p.mode, finishDate: p.finishDate,
            tasks: p.tasks.map {
                ScheduledTask(
                    id: $0.id, name: $0.name, startDate: $0.startDate, endDate: $0.endDate,
                    estimateHours: $0.estimateHours, workingDaysUsed: $0.workingDaysUsed,
                    late: $0.late, dependsOn: $0.dependsOn
                )
            },
            lateTasks: p.lateTasks
        )
    }

    static func savedWorkbackPlan(_ p: FfiSavedWorkbackPlan) -> SavedWorkbackPlan {
        SavedWorkbackPlan(
            id: p.id, name: p.name, anchorDate: p.anchorDate, mode: p.mode,
            updatedAt: p.updatedAt, holidayDates: p.holidayDates,
            steps: p.steps.map {
                SavedWorkbackStep(
                    id: $0.id, stepKey: $0.stepKey, name: $0.name,
                    estimateHours: $0.estimateHours, dependsOn: $0.dependsOn,
                    linkedBlockId: $0.linkedBlockId, linkedWeekStart: $0.linkedWeekStart,
                    linkedDayKey: $0.linkedDayKey.map(dayKey), linkedDone: $0.linkedDone
                )
            }
        )
    }

    static func proposal(_ p: FfiPlanProposalView) -> PlanProposalView {
        PlanProposalView(
            provider: p.provider, model: p.model, summary: p.summary,
            baseDataVersion: p.baseDataVersion, staleWarning: p.staleWarning,
            droppedCount: p.droppedCount,
            mutations: p.mutations.enumerated().map { idx, m in
                ProposalMutationView(
                    id: "\(idx)-\(m.op)-\(m.blockId ?? "new")",
                    op: m.op, blockId: m.blockId, targetDay: m.targetDay.map(dayKey),
                    textMd: m.textMd, minutes: m.minutes, goalId: m.goalId,
                    expectedUpdatedAt: m.expectedUpdatedAt, reason: m.reason,
                    blockText: m.blockText, currentDay: m.currentDay, goalName: m.goalName
                )
            }
        )
    }

    static func ffiMutations(_ list: [ProposalMutationView]) -> [FfiProposalMutationView] {
        list.map {
            FfiProposalMutationView(
                op: $0.op, blockId: $0.blockId, targetDay: $0.targetDay.map(ffiDayKey),
                textMd: $0.textMd, minutes: $0.minutes, goalId: $0.goalId,
                expectedUpdatedAt: $0.expectedUpdatedAt, reason: $0.reason,
                blockText: $0.blockText, currentDay: $0.currentDay, goalName: $0.goalName
            )
        }
    }

    static func mcpInfo(_ i: FfiMcpConnectInfo) -> McpConnectInfo {
        McpConnectInfo(
            mcpBinPath: i.mcpBinPath, mcpBinExists: i.mcpBinExists, translocated: i.translocated,
            dbPath: i.dbPath, customDbEnv: i.customDbEnv,
            clients: i.clients.map { McpClientCommand(id: $0.id, label: $0.label, command: $0.command, note: $0.note) },
            desktopConfigJson: i.desktopConfigJson,
            promptRecipes: i.promptRecipes.map { PromptRecipe(id: $0.id, title: $0.title, prompt: $0.prompt) }
        )
    }

    static func mcpProbe(_ r: FfiMcpProbeResult) -> McpProbeResult {
        McpProbeResult(ok: r.ok, binaryPath: r.binaryPath, toolCount: r.toolCount, detail: r.detail)
    }
}
#endif
