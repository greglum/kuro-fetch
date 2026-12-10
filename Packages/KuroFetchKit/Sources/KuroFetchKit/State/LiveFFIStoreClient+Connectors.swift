#if os(macOS) && canImport(KuroFetchFFI)
import Foundation
import KuroFetchFFI

extension LiveFFIStoreClient {
    public func discoverStdioMcpServers() async throws -> [DiscoveredMcpServer] {
        try await onConnector { $0.discoverStdioMcpServers().map(FFIMap.discoveredMcpServer) }
    }

    public func inspectMcpServerTools(
        sourceClient: String,
        serverName: String,
        expectedConnectorId fingerprint: String
    ) async throws -> McpInspectResult {
        let ticketSeq: UInt64
        do {
            ticketSeq = try engine.reserveConnectorRun()
        } catch {
            throw FFIMap.mapError(error)
        }
        return try await onConnector {
            FFIMap.mcpInspectResult(try $0.inspectMcpServerTools(
                ticketSeq: ticketSeq,
                sourceClient: sourceClient,
                serverName: serverName,
                expectedFingerprint: fingerprint
            ))
        }
    }

    public func pullMcpServerTool(
        sourceClient: String,
        serverName: String,
        expectedConnectorId fingerprint: String,
        toolName: String,
        argumentsJson: String
    ) async throws -> McpPullResult {
        let ticketSeq: UInt64
        do {
            ticketSeq = try engine.reserveConnectorRun()
        } catch {
            throw FFIMap.mapError(error)
        }
        return try await onConnector {
            FFIMap.mcpPullResult(try $0.pullMcpServerTool(
                ticketSeq: ticketSeq,
                sourceClient: sourceClient,
                serverName: serverName,
                expectedFingerprint: fingerprint,
                toolName: toolName,
                argumentsJson: argumentsJson
            ))
        }
    }

    public func scanObsidianDrafts(vaultDirOverride: String?) async throws -> ObsidianPullResult {
        try await onConnector {
            FFIMap.obsidianPullResult(try $0.scanObsidianDrafts(vaultDirOverride: vaultDirOverride))
        }
    }

    public func scanObsidianOutline(relPath: String, vaultDirOverride: String?) async throws -> [WorkbackTaskInput] {
        try await onConnector {
            try $0.scanObsidianOutline(relPath: relPath, vaultDirOverride: vaultDirOverride).map {
                WorkbackTaskInput(id: $0.id, name: $0.name, estimateHours: $0.estimateHours, dependsOn: $0.dependsOn)
            }
        }
    }

    public func exportWeekToObsidian(weekStart: String) async throws -> ExportResult {
        try await onStore {
            let r = try $0.exportWeekToObsidian(weekStart: weekStart)
            return ExportResult(path: r.path, weekStart: r.weekStart, preservedNotes: r.preservedNotes)
        }
    }

    public func importExternalItems(
        weekStart: String,
        label: String,
        actor: String,
        items: [ExternalImportItem]
    ) async throws -> ExternalImportResult {
        let ffiItems = items.map(FFIMap.ffiImportItem)
        return try await onStore {
            FFIMap.importResult(try $0.importExternalItems(
                weekStart: weekStart,
                label: label,
                actor: actor,
                items: ffiItems
            ))
        }
    }

    public func listExternalLinksForWeek(weekStart: String) async throws -> [ExternalLinkInfo] {
        try await onStore {
            try $0.listExternalLinksForWeek(weekStart: weekStart).map(FFIMap.externalLink)
        }
    }

    public func cancelConnectorRun() {
        engine.cancelConnectorRun()
    }

    public func runAiPlanWithContext(
        weekStart: String,
        provider: String,
        model: String?,
        preset: String,
        userPrompt: String,
        externalContext: [ExternalContextSnippet]
    ) async throws -> PlanProposalView {
        let ticketSeq: UInt64
        do {
            ticketSeq = try engine.reserveAiRun()
        } catch {
            throw FFIMap.mapError(error)
        }
        let ffiContext = externalContext.map(FFIMap.ffiContextSnippet)
        return try await onAi {
            FFIMap.proposal(try $0.runAiPlanWithContext(
                ticketSeq: ticketSeq,
                weekStart: weekStart,
                provider: provider,
                model: model,
                preset: preset,
                userPrompt: userPrompt,
                externalContext: ffiContext
            ))
        }
    }
}
#endif
