#if os(macOS) && canImport(KuroFetchFFI)
import Foundation
import KuroFetchFFI

extension FFIMap {
    static func externalLinkState(_ s: FfiExternalLinkState) -> ExternalLinkState {
        switch s {
        case .new: return .new
        case .active: return .active
        case .userDeleted: return .userDeleted
        case .undone: return .undone
        }
    }

    static func externalLink(_ l: FfiExternalLink) -> ExternalLinkInfo {
        ExternalLinkInfo(
            id: l.id,
            blockId: l.blockId,
            connectorId: l.connectorId,
            sourceKind: l.sourceKind,
            sourceLabel: l.sourceLabel,
            externalId: l.externalId,
            externalUrl: l.externalUrl,
            syncedAt: l.syncedAt,
            updatedAt: l.updatedAt
        )
    }

    static func ffiImportItem(_ i: ExternalImportItem) -> FfiExternalImportItem {
        FfiExternalImportItem(
            connectorId: i.connectorId,
            sourceKind: i.sourceKind,
            sourceLabel: i.sourceLabel,
            externalId: i.externalId,
            externalUrl: i.externalUrl,
            textMd: i.textMd,
            targetDay: ffiDayKey(i.targetDay),
            targetBacklog: i.targetBacklog,
            minutes: i.minutes,
            dueDate: i.dueDate,
            goalId: i.goalId,
            forceRevive: i.forceRevive
        )
    }

    static func importResult(_ r: FfiExternalImportResult) -> ExternalImportResult {
        ExternalImportResult(
            added: r.added,
            updated: r.updated,
            revived: r.revived,
            skippedExisting: r.skippedExisting,
            skippedTombstoned: r.skippedTombstoned,
            createdBlockIds: r.createdBlockIds,
            undoLabel: r.undoLabel
        )
    }

    static func ffiContextSnippet(_ s: ExternalContextSnippet) -> FfiExternalContextSnippet {
        FfiExternalContextSnippet(sourceLabel: s.sourceLabel, title: s.title, body: s.body)
    }

    static func discoveredMcpServer(_ s: FfiDiscoveredMcpServer) -> DiscoveredMcpServer {
        DiscoveredMcpServer(
            connectorId: s.connectorId,
            configFingerprint: s.configFingerprint,
            serverName: s.serverName,
            sourceClient: s.sourceClient,
            commandDisplay: s.commandDisplay,
            envKeyNames: s.envKeyNames,
            hasSecretEnv: s.hasSecretEnv
        )
    }

    static func mcpToolSafety(_ s: FfiMcpToolSafety) -> McpToolSafety {
        switch s {
        case .verifiedReadOnly: return .verifiedReadOnly
        case .readHeuristic: return .readHeuristic
        case .blocked: return .blocked
        }
    }

    static func mcpToolSummary(_ t: FfiMcpToolSummary) -> McpToolSummary {
        McpToolSummary(name: t.name, description: t.description, safety: mcpToolSafety(t.safety))
    }

    static func mcpInspectResult(_ r: FfiMcpInspectResult) -> McpInspectResult {
        McpInspectResult(
            connectorId: r.connectorId,
            serverName: r.serverName,
            tools: r.tools.map(mcpToolSummary)
        )
    }

    static func pullDraft(_ d: FfiExternalPullDraft) -> ExternalPullDraft {
        ExternalPullDraft(
            connectorId: d.connectorId,
            sourceKind: d.sourceKind,
            sourceLabel: d.sourceLabel,
            noteName: d.noteName,
            externalId: d.externalId,
            externalUrl: d.externalUrl,
            textMd: d.textMd,
            detail: d.detail,
            minutes: d.minutes,
            dueDate: d.dueDate,
            status: externalLinkState(d.status),
            linkedWeekStart: d.linkedWeekStart,
            linkedDayKey: d.linkedDayKey.map(dayKey),
            linkedDone: d.linkedDone
        )
    }

    static func obsidianPullResult(_ r: FfiObsidianPullResult) -> ObsidianPullResult {
        ObsidianPullResult(
            connectorId: r.connectorId,
            vaultName: r.vaultName,
            drafts: r.drafts.map(pullDraft),
            scannedFiles: r.scannedFiles,
            noteLimit: r.noteLimit,
            skippedSymlinks: r.skippedSymlinks,
            truncated: r.truncated
        )
    }

    static func mcpPullResult(_ r: FfiMcpPullResult) -> McpPullResult {
        McpPullResult(
            connectorId: r.connectorId,
            serverName: r.serverName,
            toolName: r.toolName,
            drafts: r.drafts.map(pullDraft),
            truncated: r.truncated
        )
    }
}
#endif
