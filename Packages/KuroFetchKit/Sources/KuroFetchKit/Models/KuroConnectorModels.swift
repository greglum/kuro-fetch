import Foundation

public enum ExternalLinkState: String, CaseIterable, Codable, Sendable {
    case new
    case active
    case userDeleted = "user_deleted"
    case undone
}

public struct ExternalLinkInfo: Identifiable, Hashable, Sendable {
    public let id: String
    public let blockId: String
    public let connectorId: String
    public let sourceKind: String
    public let sourceLabel: String
    public let externalId: String
    public let externalUrl: String?
    public let syncedAt: String
    public let updatedAt: String

    public init(
        id: String,
        blockId: String,
        connectorId: String,
        sourceKind: String,
        sourceLabel: String,
        externalId: String,
        externalUrl: String?,
        syncedAt: String,
        updatedAt: String
    ) {
        self.id = id
        self.blockId = blockId
        self.connectorId = connectorId
        self.sourceKind = sourceKind
        self.sourceLabel = sourceLabel
        self.externalId = externalId
        self.externalUrl = externalUrl
        self.syncedAt = syncedAt
        self.updatedAt = updatedAt
    }
}

public struct ExternalImportItem: Hashable, Sendable {
    public let connectorId: String
    public let sourceKind: String
    public let sourceLabel: String
    public let externalId: String
    public let externalUrl: String?
    public let textMd: String
    public let targetDay: DayKey
    public let targetBacklog: Bool
    public let minutes: Int64?
    public let dueDate: String?
    public let goalId: String?
    public let forceRevive: Bool

    public init(
        connectorId: String,
        sourceKind: String,
        sourceLabel: String,
        externalId: String,
        externalUrl: String?,
        textMd: String,
        targetDay: DayKey,
        targetBacklog: Bool = false,
        minutes: Int64? = nil,
        dueDate: String? = nil,
        goalId: String? = nil,
        forceRevive: Bool = false
    ) {
        self.connectorId = connectorId
        self.sourceKind = sourceKind
        self.sourceLabel = sourceLabel
        self.externalId = externalId
        self.externalUrl = externalUrl
        self.textMd = textMd
        self.targetDay = targetDay
        self.targetBacklog = targetBacklog
        self.minutes = minutes
        self.dueDate = dueDate
        self.goalId = goalId
        self.forceRevive = forceRevive
    }
}

public struct ExternalImportResult: Hashable, Sendable {
    public let added: Int64
    public let updated: Int64
    public let revived: Int64
    public let skippedExisting: Int64
    public let skippedTombstoned: Int64
    public let createdBlockIds: [String]
    public let undoLabel: String

    public init(
        added: Int64,
        updated: Int64,
        revived: Int64,
        skippedExisting: Int64,
        skippedTombstoned: Int64,
        createdBlockIds: [String],
        undoLabel: String
    ) {
        self.added = added
        self.updated = updated
        self.revived = revived
        self.skippedExisting = skippedExisting
        self.skippedTombstoned = skippedTombstoned
        self.createdBlockIds = createdBlockIds
        self.undoLabel = undoLabel
    }
}

public struct ExternalContextSnippet: Hashable, Sendable {
    public let sourceLabel: String
    public let title: String
    public let body: String

    public init(sourceLabel: String, title: String, body: String) {
        self.sourceLabel = sourceLabel
        self.title = title
        self.body = body
    }
}

public struct DiscoveredMcpServer: Identifiable, Hashable, Sendable {
    public var id: String { connectorId }
    /// Persisted dedup key: app, server name, and configured command.
    public let connectorId: String
    /// Hash of the full launch config; passed back on inspect and pull so an edited config is refused.
    public let configFingerprint: String
    public let serverName: String
    public let sourceClient: String
    public let commandDisplay: String
    public let envKeyNames: [String]
    public let hasSecretEnv: Bool

    public init(
        connectorId: String,
        configFingerprint: String,
        serverName: String,
        sourceClient: String,
        commandDisplay: String,
        envKeyNames: [String],
        hasSecretEnv: Bool
    ) {
        self.connectorId = connectorId
        self.configFingerprint = configFingerprint
        self.serverName = serverName
        self.sourceClient = sourceClient
        self.commandDisplay = commandDisplay
        self.envKeyNames = envKeyNames
        self.hasSecretEnv = hasSecretEnv
    }

    /// The app whose settings list this tool, in words a non-developer recognizes.
    public var appName: String {
        switch sourceClient {
        case "claude-code": return "Claude Code"
        case "claude-desktop": return "Claude Desktop"
        case "cursor": return "Cursor"
        case "gemini": return "Gemini CLI"
        case "antigravity": return "Antigravity"
        case "codex": return "Codex"
        default: return sourceClient
        }
    }
}

public enum McpToolSafety: String, CaseIterable, Codable, Sendable {
    case verifiedReadOnly = "verified_read_only"
    case readHeuristic = "read_heuristic"
    case blocked
}

public struct McpToolSummary: Identifiable, Hashable, Sendable {
    public var id: String { name }
    public let name: String
    public let description: String
    public let safety: McpToolSafety

    public init(name: String, description: String, safety: McpToolSafety) {
        self.name = name
        self.description = description
        self.safety = safety
    }
}

public struct McpInspectResult: Hashable, Sendable {
    public let connectorId: String
    public let serverName: String
    public let tools: [McpToolSummary]

    public init(connectorId: String, serverName: String, tools: [McpToolSummary]) {
        self.connectorId = connectorId
        self.serverName = serverName
        self.tools = tools
    }
}

public struct ExternalPullDraft: Identifiable, Hashable, Sendable {
    public var id: String { "\(connectorId)|\(externalId)" }
    public let connectorId: String
    public let sourceKind: String
    public let sourceLabel: String
    public let noteName: String?
    public let externalId: String
    public let externalUrl: String?
    public let textMd: String
    /// Short plain-text context, such as an issue key and status.
    public let detail: String?
    public let minutes: Int64?
    public let dueDate: String?
    public let status: ExternalLinkState
    public let linkedWeekStart: String?
    public let linkedDayKey: DayKey?
    public let linkedDone: Bool

    public init(
        connectorId: String,
        sourceKind: String,
        sourceLabel: String,
        noteName: String? = nil,
        externalId: String,
        externalUrl: String?,
        textMd: String,
        detail: String? = nil,
        minutes: Int64? = nil,
        dueDate: String? = nil,
        status: ExternalLinkState = .new,
        linkedWeekStart: String? = nil,
        linkedDayKey: DayKey? = nil,
        linkedDone: Bool = false
    ) {
        self.connectorId = connectorId
        self.sourceKind = sourceKind
        self.sourceLabel = sourceLabel
        self.noteName = noteName
        self.externalId = externalId
        self.externalUrl = externalUrl
        self.textMd = textMd
        self.detail = detail
        self.minutes = minutes
        self.dueDate = dueDate
        self.status = status
        self.linkedWeekStart = linkedWeekStart
        self.linkedDayKey = linkedDayKey
        self.linkedDone = linkedDone
    }
}

public struct ObsidianPullResult: Hashable, Sendable {
    public let connectorId: String
    public let vaultName: String
    public let drafts: [ExternalPullDraft]
    public let scannedFiles: Int64
    public let noteLimit: Int64
    public let skippedSymlinks: Int64
    public let truncated: Bool

    public init(
        connectorId: String,
        vaultName: String,
        drafts: [ExternalPullDraft],
        scannedFiles: Int64,
        noteLimit: Int64 = 2000,
        skippedSymlinks: Int64,
        truncated: Bool
    ) {
        self.connectorId = connectorId
        self.vaultName = vaultName
        self.drafts = drafts
        self.scannedFiles = scannedFiles
        self.noteLimit = noteLimit
        self.skippedSymlinks = skippedSymlinks
        self.truncated = truncated
    }
}

public struct McpPullResult: Hashable, Sendable {
    public let connectorId: String
    public let serverName: String
    public let toolName: String
    public let drafts: [ExternalPullDraft]
    public let truncated: Bool

    public init(
        connectorId: String,
        serverName: String,
        toolName: String,
        drafts: [ExternalPullDraft],
        truncated: Bool
    ) {
        self.connectorId = connectorId
        self.serverName = serverName
        self.toolName = toolName
        self.drafts = drafts
        self.truncated = truncated
    }
}
