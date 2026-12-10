import Foundation
import Shelfwake

public struct CloseDayPlan: Hashable, Sendable {
    public let weekStart: String
    public let fromDay: DayKey
    public let toDay: DayKey
    public let openBlockIds: [String]
    public let openTitles: [String]
    public let applied: Bool
}

public struct UndoStatus: Hashable, Sendable {
    public let canUndo: Bool
    public let canRedo: Bool
    public let lastLabel: String?
}

public struct BackupInfo: Hashable, Sendable {
    public let path: String
    public let bytes: Int64
    public let prunedCount: Int64
}

public struct ParsedCapture: Hashable, Sendable {
    public let weekStart: String
    public let dayKey: DayKey
    public let kind: BlockKind
    public let textMd: String
    public let minutes: Int64?
    public let goalId: String?
    public let goalName: String?
}

public struct ActivityEntry: Identifiable, Hashable, Sendable {
    public var id: Int64 { seq }
    public let seq: Int64
    public let actor: String
    public let label: String
    public let summary: String
    public let blockCount: Int64
    public let createdAt: String
    public let undone: Bool
    public let reversible: Bool
}

public struct WorkbackTaskInput: Identifiable, Hashable, Sendable {
    public var id: String
    public var name: String
    public var estimateHours: Int64
    public var dependsOn: [String]

    public init(id: String, name: String, estimateHours: Int64, dependsOn: [String]) {
        self.id = id
        self.name = name
        self.estimateHours = estimateHours
        self.dependsOn = dependsOn
    }
}

public struct ScheduledTask: Identifiable, Hashable, Sendable {
    public let id: String
    public let name: String
    public let startDate: String
    public let endDate: String
    public let estimateHours: Int64
    public let workingDaysUsed: Int64
    public let late: Bool
    public let dependsOn: [String]
}

public struct WorkbackPlan: Hashable, Sendable {
    public let anchorDate: String
    public let mode: String
    public let finishDate: String
    public let tasks: [ScheduledTask]
    public let lateTasks: [String]
}

public struct SavedWorkbackStep: Identifiable, Hashable, Sendable {
    public let id: String
    public let stepKey: String
    public let name: String
    public let estimateHours: Int64
    public let dependsOn: [String]
    public let linkedBlockId: String?
    public let linkedWeekStart: String?
    public let linkedDayKey: DayKey?
    public let linkedDone: Bool
}

public struct SavedWorkbackPlan: Identifiable, Hashable, Sendable {
    public let id: String
    public let name: String
    public let anchorDate: String
    public let mode: String
    public let updatedAt: String
    public let holidayDates: [String]
    public let steps: [SavedWorkbackStep]
}

public struct SaveWorkbackPlanInput: Sendable {
    public let id: String?
    public let name: String
    public let anchorDate: String
    public let mode: String
    public let holidayDates: [String]
    public let steps: [WorkbackTaskInput]
    public let expectedUpdatedAt: String?

    public init(
        id: String?, name: String, anchorDate: String, mode: String, holidayDates: [String],
        steps: [WorkbackTaskInput], expectedUpdatedAt: String?
    ) {
        self.id = id
        self.name = name
        self.anchorDate = anchorDate
        self.mode = mode
        self.holidayDates = holidayDates
        self.steps = steps
        self.expectedUpdatedAt = expectedUpdatedAt
    }
}

public struct SchedulePlanResult: Hashable, Sendable {
    public let plan: SavedWorkbackPlan
    public let computed: WorkbackPlan
    public let createdBlockIds: [String]
    public let skippedAlreadyScheduled: Int64
}

public struct ProposalMutationView: Identifiable, Hashable, Sendable {
    public let id: String
    public let op: String
    public let blockId: String?
    public let targetDay: DayKey?
    public let textMd: String?
    public let minutes: Int64?
    public let goalId: String?
    public let expectedUpdatedAt: String?
    public let reason: String
    public let blockText: String?
    public let currentDay: String?
    public let goalName: String?

    public init(
        id: String = UUID().uuidString,
        op: String, blockId: String?, targetDay: DayKey?, textMd: String?, minutes: Int64?,
        goalId: String?, expectedUpdatedAt: String?, reason: String, blockText: String?,
        currentDay: String?, goalName: String?
    ) {
        self.id = id
        self.op = op
        self.blockId = blockId
        self.targetDay = targetDay
        self.textMd = textMd
        self.minutes = minutes
        self.goalId = goalId
        self.expectedUpdatedAt = expectedUpdatedAt
        self.reason = reason
        self.blockText = blockText
        self.currentDay = currentDay
        self.goalName = goalName
    }
}

public struct PlanProposalView: Hashable, Sendable {
    public let provider: String
    public let model: String?
    public let summary: String
    public let baseDataVersion: Int64
    public let staleWarning: Bool
    public let droppedCount: Int64
    public let mutations: [ProposalMutationView]
}

public struct ApplyPlanBatchResult: Hashable, Sendable {
    public let applied: Int64
    public let skipped: Int64
    public let skippedReasons: [String]
    public let undoLabel: String
}

public struct AiProviderStatus: Identifiable, Hashable, Sendable {
    public let id: String
    public let label: String
    public let kind: String
    public let installed: Bool
    public let loggedIn: Bool
    public let ready: Bool
    public let version: String?
    public let detail: String
    public let models: [String]
}

public struct McpClientCommand: Identifiable, Hashable, Sendable {
    public let id: String
    public let label: String
    public let command: String
    public let note: String
}

public struct PromptRecipe: Identifiable, Hashable, Sendable {
    public let id: String
    public let title: String
    public let prompt: String
}

public struct McpConnectInfo: Hashable, Sendable {
    public let mcpBinPath: String
    public let mcpBinExists: Bool
    public let translocated: Bool
    public let dbPath: String
    public let customDbEnv: Bool
    public let clients: [McpClientCommand]
    public let desktopConfigJson: String
    public let promptRecipes: [PromptRecipe]
}

public struct McpProbeResult: Hashable, Sendable {
    public let ok: Bool
    public let binaryPath: String
    public let toolCount: Int64
    public let detail: String

    public init(ok: Bool, binaryPath: String, toolCount: Int64, detail: String) {
        self.ok = ok
        self.binaryPath = binaryPath
        self.toolCount = toolCount
        self.detail = detail
    }
}

/// Guarded move of one block. The store rejects it with a `conflict:` validation error when the
/// block no longer sits in `expectedWeekId`/`expectedDayKey` or the anchor left the target bucket.
public struct PlaceBlockRequest: Sendable, Equatable {
    public var blockId: String
    public var expectedWeekId: String
    public var expectedDayKey: DayKey
    public var targetWeekStart: String
    public var targetDay: DayKey
    public var beforeBlockId: String?

    public init(
        blockId: String, expectedWeekId: String, expectedDayKey: DayKey,
        targetWeekStart: String, targetDay: DayKey, beforeBlockId: String? = nil
    ) {
        self.blockId = blockId
        self.expectedWeekId = expectedWeekId
        self.expectedDayKey = expectedDayKey
        self.targetWeekStart = targetWeekStart
        self.targetDay = targetDay
        self.beforeBlockId = beforeBlockId
    }
}

public enum KuroStoreError: Error, LocalizedError, Equatable, Sendable {
    case invalidDate(String)
    case invalidDayKey(String)
    case invalidBlockKind(String)
    case notFound(String)
    case validation(String)
    case database(String)
    case io(String)
    case cancelled
    case timeout(String)
    case provider(String)
    case internalError(String)

    public var errorDescription: String? {
        switch self {
        case .invalidDate(let m), .invalidDayKey(let m), .invalidBlockKind(let m),
             .notFound(let m), .validation(let m), .database(let m), .io(let m),
             .timeout(let m), .provider(let m), .internalError(let m):
            return m
        case .cancelled:
            return "Cancelled AI plan request"
        }
    }
}

public enum KuroAppView: String, CaseIterable, Sendable {
    case today, week, review, workback, backlog, archive
}

public enum KuroModalKind: String, CaseIterable, Identifiable, Sendable {
    case capture, ask, externalInbox = "external-inbox", search, activity, goals, routines, settings, prepMeetings = "prep-meetings"
    public var id: String { rawValue }
}

public struct KuroLaunchConfig: Sendable, Equatable {
    public var initialView: KuroAppView = .week
    public var initialModal: KuroModalKind?
    public var surfaceOverride: KuroSurface?
    public var themeOverride: String?
    public var densityOverride: String?
    public var highContrastOverride: Bool = false
    public var windowSize: CGSize?
    public var fixedDateIso: String?
    public var seedFixture: Bool = false
    public var snapshotOut: String?
    public var harnessMode: Bool = false
    public var closeDayPreviewSample: Bool = false
    public var settingsSection: String?

    public init() {}

    public static func parse(arguments: [String] = ProcessInfo.processInfo.arguments) -> KuroLaunchConfig {
        var cfg = KuroLaunchConfig()
        var i = 1
        while i < arguments.count {
            let arg = arguments[i]
            let next: String? = (i + 1 < arguments.count) ? arguments[i + 1] : nil
            switch arg {
            case "--harness": cfg.harnessMode = true
            case "--seed-fixture": cfg.seedFixture = true; cfg.harnessMode = true
            case "--close-day-preview": cfg.closeDayPreviewSample = true
            case "--high-contrast": cfg.highContrastOverride = true
            case "--view":
                if let v = next, let view = KuroAppView(rawValue: v == "icebox" ? "backlog" : v) {
                    cfg.initialView = view
                    i += 1
                }
            case "--modal":
                if let m = next, let modal = KuroModalKind(rawValue: m) {
                    cfg.initialModal = modal
                    i += 1
                }
            case "--surface":
                if let s = next, let surf = KuroSurface(rawValue: s) {
                    cfg.surfaceOverride = surf
                    i += 1
                }
            case "--theme":
                if let t = next, ["light", "dark", "system"].contains(t) {
                    cfg.themeOverride = t
                    i += 1
                }
            case "--density":
                if let d = next, ["comfortable", "compact"].contains(d) {
                    cfg.densityOverride = d
                    i += 1
                }
            case "--size":
                if let s = next {
                    let parts = s.split(separator: "x").compactMap { Double($0) }
                    if parts.count == 2, parts[0] > 0, parts[1] > 0 {
                        cfg.windowSize = CGSize(width: parts[0], height: parts[1])
                    }
                    i += 1
                }
            case "--fixed-date":
                if let d = next { cfg.fixedDateIso = d; cfg.harnessMode = true; i += 1 }
            case "--snapshot-out":
                if let p = next { cfg.snapshotOut = p; cfg.harnessMode = true; i += 1 }
            case "--settings-section":
                if let s = next { cfg.settingsSection = s.lowercased(); i += 1 }
            default: break
            }
            i += 1
        }
        return cfg
    }

    private static func resolveCanonicalPath(_ path: String) -> String? {
        var remaining = path.split(separator: "/").map(String.init)
        var resolved: [String] = []
        var hops = 0
        let maxHops = 40
        let fm = FileManager.default

        while !remaining.isEmpty {
            let component = remaining.removeFirst()
            if component.isEmpty || component == "." {
                continue
            }
            if component == ".." {
                if !resolved.isEmpty {
                    resolved.removeLast()
                }
                continue
            }
            let candidate = "/" + (resolved + [component]).joined(separator: "/")
            if let target = try? fm.destinationOfSymbolicLink(atPath: candidate) {
                hops += 1
                if hops > maxHops {
                    return nil
                }
                if target.hasPrefix("/") {
                    resolved.removeAll()
                }
                let targetParts = target.split(separator: "/").map(String.init)
                remaining.insert(contentsOf: targetParts, at: 0)
            } else {
                resolved.append(component)
            }
        }
        return resolved.isEmpty ? "/" : "/" + resolved.joined(separator: "/")
    }

    public static func validateIsolatedDatabase(env: [String: String] = ProcessInfo.processInfo.environment) -> Bool {
        guard let raw = env["KURO_FETCH_DB"]?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else {
            return false
        }
        let expanded = (raw as NSString).expandingTildeInPath
        guard expanded.hasPrefix("/") else {
            return false
        }
        let appSupportRaw = (NSHomeDirectory() as NSString).appendingPathComponent("Library/Application Support")
        guard let resolvedDb = resolveCanonicalPath(expanded),
              let resolvedAppSupport = resolveCanonicalPath(appSupportRaw) else {
            return false
        }
        let dbLower = resolvedDb.lowercased()
        let appLower = resolvedAppSupport.lowercased()
        if dbLower == appLower || dbLower.hasPrefix(appLower + "/") {
            return false
        }
        return true
    }

    private static func hasNonEmpty(_ key: String, in env: [String: String]) -> Bool {
        guard let raw = env[key]?.trimmingCharacters(in: .whitespacesAndNewlines) else {
            return false
        }
        return !raw.isEmpty
    }

    private static func isTruthyFlag(_ key: String, in env: [String: String]) -> Bool {
        guard let raw = env[key]?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else {
            return false
        }
        let lower = raw.lowercased()
        return lower != "0" && lower != "false"
    }

    public static func validateHarnessEnvironment(
        config: KuroLaunchConfig,
        env: [String: String] = ProcessInfo.processInfo.environment
    ) -> Bool {
        let isAutomated = config.harnessMode
            || hasNonEmpty("KURO_FETCH_BENCH_LOG", in: env)
            || env["KURO_FETCH_BENCH_EXIT"] == "1"
            || isTruthyFlag("KURO_FETCH_AUTOMATION", in: env)
        let hasDbOverride = hasNonEmpty("KURO_FETCH_DB", in: env)

        if isAutomated {
            if config.seedFixture {
                return !hasDbOverride || validateIsolatedDatabase(env: env)
            }
            return validateIsolatedDatabase(env: env)
        }
        if env["XCTestConfigurationFilePath"] != nil {
            return !hasDbOverride || validateIsolatedDatabase(env: env)
        }
        return true
    }
}
