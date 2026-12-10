import Foundation

public struct ConnectorState: Sendable {
    public var linksByBlockId: [String: ExternalLinkInfo] = [:]
    public var servers: [DiscoveredMcpServer] = []
    public var toolsByConnectorId: [String: [McpToolSummary]] = [:]
    public var drafts: [ExternalPullDraft] = []
    public var activeConnectorId: String = ""
    public var activeToolName: String = ""
    public var activeSourceLabel: String = ""
    public var lastObsidianScan: ObsidianPullResult?
    public var lastMcpPull: McpPullResult?
    public var discovering: Bool = false
    public var inspectingConnectorId: String?
    public var pulling: Bool = false
    public var importing: Bool = false
    public var pullGeneration: UInt64 = 0
    public var inspectGeneration: UInt64 = 0
    public var lastError: String?
    public var remote = RemoteConnectorsState()

    public init() {}
}

public extension AppModel {
    internal func refreshExternalLinks(weekStart: String) async {
        do {
            let links = try await store.listExternalLinksForWeek(weekStart: weekStart)
            guard self.weekStart == weekStart else { return }
            connectors.linksByBlockId = Dictionary(
                links.map { ($0.blockId, $0) },
                uniquingKeysWith: { first, _ in first }
            )
        } catch {
            // Keep existing link badges if link lookup fails transiently.
        }
    }

    func discoverMcpServers() async {
        connectors.discovering = true
        connectors.lastError = nil
        defer { connectors.discovering = false }
        do {
            connectors.servers = try await store.discoverStdioMcpServers()
        } catch {
            let msg = connectorErrorMessage(error)
            connectors.lastError = msg
            showNotice(msg)
        }
    }

    @discardableResult
    func inspectMcpServer(_ server: DiscoveredMcpServer) async -> McpInspectResult? {
        connectors.inspectGeneration &+= 1
        let gen = connectors.inspectGeneration
        connectors.inspectingConnectorId = server.connectorId
        connectors.lastError = nil
        defer {
            if connectors.inspectGeneration == gen && connectors.inspectingConnectorId == server.connectorId {
                connectors.inspectingConnectorId = nil
            }
        }
        do {
            let result = try await store.inspectMcpServerTools(
                sourceClient: server.sourceClient,
                serverName: server.serverName,
                expectedConnectorId: server.configFingerprint
            )
            guard connectors.inspectGeneration == gen else { return nil }
            connectors.toolsByConnectorId[server.connectorId] = result.tools
            return result
        } catch {
            guard connectors.inspectGeneration == gen else { return nil }
            if let storeErr = error as? KuroStoreError, storeErr == .cancelled {
                showNotice("Cancelled external pull.")
                return nil
            }
            let msg = connectorErrorMessage(error)
            connectors.lastError = msg
            showNotice(msg)
            return nil
        }
    }

    @discardableResult
    func pullMcpTool(
        server: DiscoveredMcpServer,
        toolName: String,
        argumentsJson: String = "{}"
    ) async -> McpPullResult? {
        connectors.pullGeneration &+= 1
        let gen = connectors.pullGeneration
        connectors.pulling = true
        connectors.lastError = nil
        defer {
            if connectors.pullGeneration == gen {
                connectors.pulling = false
            }
        }
        do {
            let result = try await store.pullMcpServerTool(
                sourceClient: server.sourceClient,
                serverName: server.serverName,
                expectedConnectorId: server.configFingerprint,
                toolName: toolName,
                argumentsJson: argumentsJson
            )
            guard connectors.pullGeneration == gen else { return nil }
            connectors.lastMcpPull = result
            connectors.activeConnectorId = result.connectorId
            connectors.activeToolName = result.toolName
            connectors.activeSourceLabel = result.serverName
            connectors.drafts = result.drafts
            return result
        } catch {
            guard connectors.pullGeneration == gen else { return nil }
            if let storeErr = error as? KuroStoreError, storeErr == .cancelled {
                showNotice("Cancelled external pull.")
                return nil
            }
            let msg = connectorErrorMessage(error)
            connectors.lastError = msg
            showNotice(msg)
            return nil
        }
    }

    @discardableResult
    func scanObsidianDrafts(vaultDirOverride: String? = nil) async -> ObsidianPullResult? {
        connectors.pullGeneration &+= 1
        let gen = connectors.pullGeneration
        connectors.pulling = true
        connectors.lastError = nil
        defer {
            if connectors.pullGeneration == gen {
                connectors.pulling = false
            }
        }
        do {
            let result = try await store.scanObsidianDrafts(vaultDirOverride: vaultDirOverride)
            guard connectors.pullGeneration == gen else { return nil }
            connectors.lastObsidianScan = result
            connectors.activeConnectorId = result.connectorId
            connectors.activeToolName = ""
            connectors.activeSourceLabel = result.vaultName
            connectors.drafts = result.drafts
            return result
        } catch {
            guard connectors.pullGeneration == gen else { return nil }
            if let storeErr = error as? KuroStoreError, storeErr == .cancelled {
                showNotice("Cancelled external pull.")
                return nil
            }
            let msg = connectorErrorMessage(error)
            connectors.lastError = msg
            showNotice(msg)
            return nil
        }
    }

    @discardableResult
    func importExternalDrafts(
        connectorId: String,
        sourceKind: String,
        sourceLabel: String,
        actor: String,
        weekStart: String,
        targetDay: DayKey,
        targetBacklog: Bool,
        drafts: [ExternalPullDraft],
        allowReviveTombstones: Bool
    ) async -> ExternalImportResult? {
        guard !drafts.isEmpty else { return nil }
        connectors.importing = true
        connectors.lastError = nil
        defer { connectors.importing = false }
        let items = drafts.map { draft in
            ExternalImportItem(
                connectorId: connectorId,
                sourceKind: sourceKind,
                sourceLabel: sourceLabel,
                externalId: draft.externalId,
                externalUrl: draft.externalUrl,
                textMd: draft.textMd,
                targetDay: targetDay,
                targetBacklog: targetBacklog,
                minutes: draft.minutes,
                dueDate: draft.dueDate,
                goalId: nil,
                forceRevive: allowReviveTombstones && draft.status == .userDeleted
            )
        }
        let label = sourceLabel.isEmpty ? "Import external items" : "Import from \(sourceLabel)"
        do {
            let res = try await store.importExternalItems(
                weekStart: weekStart,
                label: label,
                actor: actor,
                items: items
            )
            if !self.weekStart.isEmpty {
                try? await refresh(targetStart: self.weekStart)
            }
            let summary = formatImportToast(res, sourceLabel: sourceLabel)
            showNotice(summary)
            return res
        } catch {
            let msg = connectorErrorMessage(error)
            connectors.lastError = msg
            showNotice(msg)
            return nil
        }
    }

    func cancelConnectorRun() {
        connectors.pullGeneration &+= 1
        connectors.inspectGeneration &+= 1
        connectors.pulling = false
        connectors.inspectingConnectorId = nil
        store.cancelConnectorRun()
        showNotice("Cancelled external pull.")
    }

    func clearConnectorDrafts() {
        connectors.drafts = []
        connectors.lastObsidianScan = nil
        connectors.lastMcpPull = nil
        connectors.activeConnectorId = ""
        connectors.activeToolName = ""
        connectors.activeSourceLabel = ""
        connectors.lastError = nil
    }

    private func connectorErrorMessage(_ error: Error) -> String {
        if let storeErr = error as? KuroStoreError, storeErr == .cancelled {
            return "Cancelled external pull."
        }
        return error.localizedDescription
    }

    private func formatImportToast(_ res: ExternalImportResult, sourceLabel: String) -> String {
        var parts: [String] = []
        if res.added > 0 { parts.append("+\(res.added) added") }
        if res.updated > 0 { parts.append("\(res.updated) updated") }
        if res.revived > 0 { parts.append("\(res.revived) revived") }
        if res.skippedExisting > 0 { parts.append("\(res.skippedExisting) unchanged") }
        if res.skippedTombstoned > 0 { parts.append("\(res.skippedTombstoned) deleted skipped") }
        let detail = parts.isEmpty ? "no changes" : parts.joined(separator: ", ")
        let origin = sourceLabel.isEmpty ? "external source" : sourceLabel
        return "Imported from \(origin): \(detail)"
    }
}
