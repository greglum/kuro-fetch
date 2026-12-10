import Foundation

internal struct FixtureConnectorState: Sendable {
    var cancelled = false
    var activeRunCount = 0
    var links: [ExternalLinkInfo] = []
    var tombstones: Set<String> = []
    /// Hosted connections start connected so `--seed-fixture` screenshots show the signed-in cards.
    var remote: [RemoteService: RemoteConnectorStatus] = [
        .linear: RemoteConnectorStatus(
            service: .linear, connectorId: "remote:linear", state: .connected, accountLabel: "Fixture Studio"
        ),
        .notion: RemoteConnectorStatus(
            service: .notion, connectorId: "remote:notion", state: .connected,
            accountLabel: "Mock Workspace", notionDatabaseTitle: "Team Tasks"
        ),
    ]

    let servers: [DiscoveredMcpServer] = [
        DiscoveredMcpServer(
            connectorId: "mcp:linear-a1b2c3d4e5f6",
            configFingerprint: "f1a2b3c4d5e6",
            serverName: "linear",
            sourceClient: "claude-code",
            commandDisplay: "npx -y @linear/mcp-server",
            envKeyNames: ["LINEAR_API_KEY"],
            hasSecretEnv: true
        ),
        DiscoveredMcpServer(
            connectorId: "mcp:notion-112233445566",
            configFingerprint: "f66554433221",
            serverName: "notion",
            sourceClient: "cursor",
            commandDisplay: "npx -y @notionhq/notion-mcp-server",
            envKeyNames: ["NOTION_TOKEN"],
            hasSecretEnv: true
        ),
    ]

    let toolsByConnector: [String: [McpToolSummary]] = [
        "mcp:linear-a1b2c3d4e5f6": [
            McpToolSummary(name: "list_my_issues", description: "List open issues assigned to the current user", safety: .verifiedReadOnly),
            McpToolSummary(name: "search_issues", description: "Search issues by keyword or team", safety: .readHeuristic),
            McpToolSummary(name: "create_issue", description: "Create a new Linear issue", safety: .blocked),
        ],
        "mcp:notion-112233445566": [
            McpToolSummary(name: "search_pages", description: "Search workspace pages and action items", safety: .verifiedReadOnly),
            McpToolSummary(name: "update_page", description: "Update a Notion page", safety: .blocked),
        ],
    ]
}

extension FixtureStoreClient {
    internal func recordConnectorDeletionLocked(blockId: String) {
        for link in connectorFixture.links where link.blockId == blockId {
            connectorFixture.tombstones.insert("\(link.connectorId)|\(link.externalId)")
        }
        connectorFixture.links.removeAll { $0.blockId == blockId }
    }

    internal func enrichedDraftLocked(
        connectorId: String,
        sourceKind: String,
        sourceLabel: String,
        noteName: String? = nil,
        externalId: String,
        externalUrl: String?,
        textMd: String,
        minutes: Int64?,
        dueDate: String?,
        detail: String? = nil
    ) -> ExternalPullDraft {
        let key = "\(connectorId)|\(externalId)"
        let safeUrl = externalUrl.flatMap { KuroMarkdownParser.sanitizeExternalURL($0)?.absoluteString }
        if let link = connectorFixture.links.first(where: { $0.connectorId == connectorId && $0.externalId == externalId }),
           let blk = blocks.first(where: { $0.id == link.blockId }) {
            let ws = blk.weekId == "wm-icebox" ? nil : String(blk.weekId.dropFirst(3))
            return ExternalPullDraft(
                connectorId: connectorId, sourceKind: sourceKind, sourceLabel: sourceLabel,
                noteName: noteName, externalId: externalId, externalUrl: safeUrl, textMd: textMd, detail: detail,
                minutes: minutes, dueDate: dueDate, status: .active, linkedWeekStart: ws,
                linkedDayKey: blk.dayKey, linkedDone: blk.done
            )
        }
        let state: ExternalLinkState = connectorFixture.tombstones.contains(key) ? .userDeleted : .new
        return ExternalPullDraft(
            connectorId: connectorId, sourceKind: sourceKind, sourceLabel: sourceLabel,
            noteName: noteName, externalId: externalId, externalUrl: safeUrl, textMd: textMd, detail: detail,
            minutes: minutes, dueDate: dueDate, status: state
        )
    }

    public func discoverStdioMcpServers() async throws -> [DiscoveredMcpServer] {
        try sync { connectorFixture.servers }
    }

    public func inspectMcpServerTools(
        sourceClient: String,
        serverName: String,
        expectedConnectorId fingerprint: String
    ) async throws -> McpInspectResult {
        try sync {
            if connectorFixture.cancelled {
                connectorFixture.cancelled = false
                throw KuroStoreError.cancelled
            }
            guard let server = connectorFixture.servers.first(where: {
                $0.configFingerprint == fingerprint && $0.sourceClient == sourceClient && $0.serverName == serverName
            }) else {
                throw KuroStoreError.validation("MCP server is not configured")
            }
            return McpInspectResult(
                connectorId: server.connectorId,
                serverName: server.serverName,
                tools: connectorFixture.toolsByConnector[server.connectorId] ?? []
            )
        }
    }

    public func pullMcpServerTool(
        sourceClient: String,
        serverName: String,
        expectedConnectorId fingerprint: String,
        toolName: String,
        argumentsJson: String
    ) async throws -> McpPullResult {
        try sync {
            if connectorFixture.cancelled {
                connectorFixture.cancelled = false
                throw KuroStoreError.cancelled
            }
            guard let server = connectorFixture.servers.first(where: {
                $0.configFingerprint == fingerprint && $0.sourceClient == sourceClient && $0.serverName == serverName
            }) else {
                throw KuroStoreError.validation("MCP server is not configured")
            }
            let tools = connectorFixture.toolsByConnector[server.connectorId] ?? []
            guard let tool = tools.first(where: { $0.name == toolName }), tool.safety != .blocked else {
                throw KuroStoreError.validation("Tool '\(toolName)' is not allowed for read-only pull")
            }
            let drafts = [
                enrichedDraftLocked(
                    connectorId: server.connectorId,
                    sourceKind: "mcp",
                    sourceLabel: server.serverName,
                    externalId: "\(server.serverName)-101",
                    externalUrl: "https://example.com/issues/101?token=secret",
                    textMd: "Review \(server.serverName) connector rollout notes",
                    minutes: 45,
                    dueDate: "2026-12-11"
                ),
                enrichedDraftLocked(
                    connectorId: server.connectorId,
                    sourceKind: "mcp",
                    sourceLabel: server.serverName,
                    externalId: "\(server.serverName)-102",
                    externalUrl: "https://example.com/issues/102",
                    textMd: "Audit stdio MCP secret redaction",
                    minutes: 30,
                    dueDate: nil
                ),
            ]
            return McpPullResult(
                connectorId: server.connectorId,
                serverName: server.serverName,
                toolName: toolName,
                drafts: drafts,
                truncated: false
            )
        }
    }

    public func scanObsidianDrafts(vaultDirOverride: String?) async throws -> ObsidianPullResult {
        try sync {
            if connectorFixture.cancelled {
                connectorFixture.cancelled = false
                throw KuroStoreError.cancelled
            }
            let connectorId = "obsidian:vault-fixture000001"
            let vaultName = vaultDirOverride.flatMap { $0.split(separator: "/").last.map(String.init) } ?? "Vault"
            let drafts = [
                enrichedDraftLocked(
                    connectorId: connectorId,
                    sourceKind: "obsidian",
                    sourceLabel: vaultName,
                    noteName: "Inbox",
                    externalId: "Inbox.md#^obs-1",
                    externalUrl: "obsidian://open?vault=\(vaultName)&file=Inbox%23%5Eobs-1",
                    textMd: "Finalize Friday connector demo",
                    minutes: 30,
                    dueDate: "2026-12-11"
                ),
                enrichedDraftLocked(
                    connectorId: connectorId,
                    sourceKind: "obsidian",
                    sourceLabel: vaultName,
                    noteName: "Planning",
                    externalId: "Projects/Planning.md#a1b2c3d4:0",
                    externalUrl: "obsidian://open?vault=\(vaultName)&file=Projects%2FPlanning",
                    textMd: "Consolidate weekly review prompts",
                    minutes: 20,
                    dueDate: nil
                ),
            ]
            return ObsidianPullResult(
                connectorId: connectorId,
                vaultName: vaultName,
                drafts: drafts,
                scannedFiles: 4,
                noteLimit: 2000,
                skippedSymlinks: 0,
                truncated: false
            )
        }
    }

    public func scanObsidianOutline(relPath: String, vaultDirOverride: String?) async throws -> [WorkbackTaskInput] {
        [
            WorkbackTaskInput(id: "obs-1", name: "Draft outline for \(relPath)", estimateHours: 2, dependsOn: []),
            WorkbackTaskInput(id: "obs-2", name: "Review milestones", estimateHours: 3, dependsOn: ["obs-1"]),
        ]
    }

    public func importExternalItems(
        weekStart: String,
        label: String,
        actor: String,
        items: [ExternalImportItem]
    ) async throws -> ExternalImportResult {
        try sync {
            let normWeek = WeekDateHelpers.mondayOf(iso: weekStart)
            var added: Int64 = 0, updated: Int64 = 0, revived: Int64 = 0
            var skippedExisting: Int64 = 0, skippedTombstoned: Int64 = 0
            var createdIds: [String] = []
            var seen: Set<String> = []
            for item in items {
                let key = "\(item.connectorId)|\(item.externalId)"
                if !seen.insert(key).inserted { skippedExisting += 1; continue }
                // Mirrors core: blocks have no due column, so the date rides in the text.
                let due = item.dueDate?.trimmingCharacters(in: .whitespaces) ?? ""
                let text = due.isEmpty || item.textMd.contains("📅") ? item.textMd : "\(item.textMd) 📅 \(due)"
                let safeUrl = try item.externalUrl.map { raw -> String in
                    guard let u = KuroMarkdownParser.sanitizeExternalURL(raw) else {
                        throw KuroStoreError.validation("invalid external URL")
                    }
                    return u.absoluteString
                }
                if let idx = connectorFixture.links.firstIndex(where: { $0.connectorId == item.connectorId && $0.externalId == item.externalId }),
                   let bIdx = blocks.firstIndex(where: { $0.id == connectorFixture.links[idx].blockId }) {
                    if blocks[bIdx].textMd != text || blocks[bIdx].minutes != item.minutes {
                        blocks[bIdx].textMd = text
                        blocks[bIdx].minutes = item.minutes
                        updated += 1
                    } else {
                        skippedExisting += 1
                    }
                    continue
                }
                if connectorFixture.tombstones.contains(key) && !item.forceRevive {
                    skippedTombstoned += 1
                    continue
                }
                let weekId = item.targetBacklog ? "wm-icebox" : "wk-\(normWeek)"
                let dayKey = item.targetBacklog ? .notes : item.targetDay
                let blockId = "ext-\(UUID().uuidString.prefix(8))"
                blocks.append(KuroBlock(
                    id: blockId, weekId: weekId, dayKey: dayKey, kind: .todo,
                    textMd: text, done: false, minutes: item.minutes, carries: 0,
                    goalId: item.goalId, sortKey: "z\(blocks.count)", updatedAt: "2026-12-09T12:00:00Z"
                ))
                connectorFixture.links.append(ExternalLinkInfo(
                    id: "lnk-\(UUID().uuidString.prefix(8))", blockId: blockId,
                    connectorId: item.connectorId, sourceKind: item.sourceKind,
                    sourceLabel: item.sourceLabel, externalId: item.externalId,
                    externalUrl: safeUrl, syncedAt: "2026-12-09T12:00:00Z", updatedAt: "2026-12-09T12:00:00Z"
                ))
                createdIds.append(blockId)
                if connectorFixture.tombstones.remove(key) != nil { revived += 1 } else { added += 1 }
            }
            let changed = added + updated + revived
            if changed > 0 {
                version += 1
                let nextSeq = (activity.map(\.seq).max() ?? 0) + 1
                let entryLabel = label.isEmpty ? "Import external items" : label
                activity.insert(
                    ActivityEntry(
                        seq: nextSeq,
                        actor: actor.isEmpty ? "connector:external" : actor,
                        label: entryLabel,
                        summary: "\(entryLabel) (\(changed) item\(changed == 1 ? "" : "s"))",
                        blockCount: changed,
                        createdAt: "2026-12-09T12:00:00Z",
                        undone: false,
                        reversible: true
                    ),
                    at: 0
                )
            }
            return ExternalImportResult(
                added: added, updated: updated, revived: revived,
                skippedExisting: skippedExisting, skippedTombstoned: skippedTombstoned,
                createdBlockIds: createdIds, undoLabel: label.isEmpty ? "Import external items" : label
            )
        }
    }

    public func listExternalLinksForWeek(weekStart: String) async throws -> [ExternalLinkInfo] {
        try sync {
            let norm = "wk-\(WeekDateHelpers.mondayOf(iso: weekStart))"
            let validBlockIds = Set(blocks.filter { $0.weekId == norm || $0.weekId == "wm-icebox" }.map(\.id))
            return connectorFixture.links.filter { validBlockIds.contains($0.blockId) }
        }
    }

    public func cancelConnectorRun() {
        lock.withLock {
            if connectorFixture.activeRunCount > 0 {
                connectorFixture.cancelled = true
            } else {
                connectorFixture.cancelled = false
            }
        }
    }

    internal func simulatePendingCancel() {
        lock.withLock { connectorFixture.cancelled = true }
    }

    public func runAiPlanWithContext(
        weekStart: String,
        provider: String,
        model: String?,
        preset: String,
        userPrompt: String,
        externalContext: [ExternalContextSnippet]
    ) async throws -> PlanProposalView {
        try await runAiPlan(weekStart: weekStart, provider: provider, model: model, preset: preset, userPrompt: userPrompt)
    }
}
