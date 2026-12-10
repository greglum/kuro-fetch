import XCTest
@testable import KuroFetchKit

final class ConnectorTests: XCTestCase {
    func testSanitizeExternalURLSecurityBoundaries() {
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("https://user:pass@example.com/issue/1"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("https://token@example.com/issue/1"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("https://example.com/auth#access_token=secret"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("https://example.com/auth#id_token=jwt"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("javascript:alert(1)"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("file:///etc/passwd"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("https://example.com/bad\nline"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("https://example.com/" + String(repeating: "a", count: 2050)))

        let signed = KuroMarkdownParser.sanitizeExternalURL(
            "https://example.com/doc?view=board&X-Amz-Signature=abc&token=secret&sig=123&expires=999&team=core"
        )
        XCTAssertEqual(signed?.absoluteString, "https://example.com/doc?view=board&team=core")

        let mailto = KuroMarkdownParser.sanitizeExternalURL("mailto:greg@example.com?subject=hi&body=test")
        XCTAssertEqual(mailto?.absoluteString, "mailto:greg@example.com")
        let mailtoFrag = KuroMarkdownParser.sanitizeExternalURL("mailto:a@b.com#token=SECRET")
        XCTAssertEqual(mailtoFrag?.absoluteString, "mailto:a@b.com")

        XCTAssertNotNil(KuroMarkdownParser.sanitizeExternalURL("obsidian://open?vault=Main&file=Inbox&block=obs-1"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("obsidian://open?vault=&file=Inbox"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("obsidian://open?file=Inbox"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("obsidian://open?vault=Main&cmd=eval"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("obsidian://open?vault=V\u{0D4E}&x-success=https://evil.example"))

        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("https://example.com/p\u{0D4E}#access_token=SECRET"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("https://example.com/\u{202E}evil"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("https://example.com/?q=\u{2066}hidden"))

        let fusedQuery = KuroMarkdownParser.sanitizeExternalURL("https://example.com/?a=1\u{0D4E}&token=SECRET")
        XCTAssertNotNil(fusedQuery)
        XCTAssertFalse(fusedQuery?.absoluteString.contains("SECRET") ?? true)

        let combiningEq = KuroMarkdownParser.sanitizeExternalURL("https://example.com/?q=ok&token=\u{0301}SECRET")
        XCTAssertEqual(combiningEq?.absoluteString, "https://example.com/?q=ok")

        let camelAndArray = KuroMarkdownParser.sanitizeExternalURL(
            "https://example.com/path?view=1&accessToken=a&clientSecret=b&sessionId=c&privateKey=d&secretKey=e&authKey=f&authCode=g&accessCode=h&signingKey=i&subscriptionKey=j&clientKey=k&masterKey=l&sharedKey=m&encryptionKey=n&token[]=o&token[0]=p&auth[token]=q&token%20=r"
        )
        XCTAssertEqual(camelAndArray?.absoluteString, "https://example.com/path?view=1")

        let semicolonSecret = KuroMarkdownParser.sanitizeExternalURL("https://example.com/path?view=1&q=ok;token=SECRET")
        XCTAssertEqual(semicolonSecret?.absoluteString, "https://example.com/path?view=1")

        XCTAssertEqual(
            KuroMarkdownParser.sanitizeExternalURL("https://example.com/café%20b")?.absoluteString,
            "https://example.com/caf%C3%A9%20b"
        )
        XCTAssertEqual(
            KuroMarkdownParser.sanitizeExternalURL("https://example.com/p?q=é%23z")?.absoluteString,
            "https://example.com/p?q=%C3%A9%23z"
        )
        XCTAssertEqual(
            KuroMarkdownParser.sanitizeExternalURL("obsidian://open?vault=Main&file=café%20x")?.absoluteString,
            "obsidian://open?vault=Main&file=caf%C3%A9%20x"
        )
    }

    func testConnectorActorFormattingAndFiltering() {
        XCTAssertTrue(KuroFormatters.isConnectorActor("connector:obsidian"))
        XCTAssertTrue(KuroFormatters.isConnectorActor("connector"))
        XCTAssertFalse(KuroFormatters.isConnectorActor("mcp:claude"))
        XCTAssertFalse(KuroFormatters.isConnectorActor("ai:codex"))
        XCTAssertFalse(KuroFormatters.isConnectorActor("desktop"))

        XCTAssertEqual(KuroFormatters.formatActorLabel("connector:obsidian"), "Obsidian")
        XCTAssertEqual(KuroFormatters.formatActorLabel("connector:linear"), "Linear")
        XCTAssertEqual(KuroFormatters.formatActorLabel("connector:my_tool"), "My Tool")
        XCTAssertEqual(KuroFormatters.formatActorLabel("desktop"), "Desktop")
        XCTAssertEqual(KuroFormatters.formatActorLabel("mcp:claude"), "Claude")
        XCTAssertEqual(KuroFormatters.formatActorLabel("ai:codex"), "Codex")
    }

    @MainActor
    func testFixtureConnectorFlowsAndContextSnippets() async throws {
        let store = FixtureStoreClient()
        let model = AppModel(store: store)
        await model.boot()

        await model.discoverMcpServers()
        XCTAssertEqual(model.connectors.servers.count, 2)
        let linear = try XCTUnwrap(model.connectors.servers.first { $0.serverName == "linear" })
        XCTAssertEqual(linear.envKeyNames, ["LINEAR_API_KEY"])
        XCTAssertFalse(linear.commandDisplay.contains("LINEAR_API_KEY"))

        let inspected = await model.inspectMcpServer(linear)
        XCTAssertNotNil(inspected)
        let tools = model.connectors.toolsByConnectorId[linear.connectorId] ?? []
        XCTAssertTrue(tools.contains { $0.safety == .verifiedReadOnly })
        XCTAssertTrue(tools.contains { $0.safety == .readHeuristic })
        XCTAssertTrue(tools.contains { $0.safety == .blocked })

        let pulled = await model.pullMcpTool(server: linear, toolName: "list_my_issues")
        XCTAssertEqual(pulled?.drafts.count, 2)
        let mcpSnippets = AskKuroContextStrip.buildSnippets(
            connectors: model.connectors,
            includeObsidian: false,
            includeMcpDrafts: true
        )
        XCTAssertEqual(mcpSnippets.count, 2)

        let scan1 = await model.scanObsidianDrafts()
        XCTAssertEqual(scan1?.drafts.count, 2)
        let obsDraft = try XCTUnwrap(scan1?.drafts.first)
        XCTAssertEqual(obsDraft.status, .new)

        let imported = await model.importExternalDrafts(
            connectorId: obsDraft.connectorId,
            sourceKind: obsDraft.sourceKind,
            sourceLabel: obsDraft.sourceLabel,
            actor: "connector:obsidian",
            weekStart: model.weekStart,
            targetDay: .mon,
            targetBacklog: false,
            drafts: [obsDraft],
            allowReviveTombstones: false
        )
        XCTAssertEqual(imported?.added, 1)
        let createdId = try XCTUnwrap(imported?.createdBlockIds.first)
        XCTAssertEqual(model.connectors.linksByBlockId[createdId]?.externalId, obsDraft.externalId)

        let scan2 = await model.scanObsidianDrafts()
        let activeDraft = try XCTUnwrap(scan2?.drafts.first { $0.externalId == obsDraft.externalId })
        XCTAssertEqual(activeDraft.status, .active)
        XCTAssertEqual(activeDraft.linkedWeekStart, model.weekStart)
        XCTAssertEqual(activeDraft.linkedDayKey, .mon)
        XCTAssertFalse(activeDraft.linkedDone)

        let dupImport = await model.importExternalDrafts(
            connectorId: activeDraft.connectorId,
            sourceKind: activeDraft.sourceKind,
            sourceLabel: activeDraft.sourceLabel,
            actor: "connector:obsidian",
            weekStart: model.weekStart,
            targetDay: .mon,
            targetBacklog: false,
            drafts: [activeDraft],
            allowReviveTombstones: false
        )
        XCTAssertEqual(dupImport?.added, 0)
        XCTAssertEqual(dupImport?.skippedExisting, 1)

        await model.deleteBlock(blockId: createdId)
        XCTAssertNil(model.connectors.linksByBlockId[createdId])

        let scan3 = await model.scanObsidianDrafts()
        let deletedDraft = try XCTUnwrap(scan3?.drafts.first { $0.externalId == obsDraft.externalId })
        XCTAssertEqual(deletedDraft.status, .userDeleted)

        let skippedImport = await model.importExternalDrafts(
            connectorId: deletedDraft.connectorId,
            sourceKind: deletedDraft.sourceKind,
            sourceLabel: deletedDraft.sourceLabel,
            actor: "connector:obsidian",
            weekStart: model.weekStart,
            targetDay: .mon,
            targetBacklog: false,
            drafts: [deletedDraft],
            allowReviveTombstones: false
        )
        XCTAssertEqual(skippedImport?.skippedTombstoned, 1)
        XCTAssertEqual(skippedImport?.revived, 0)

        let revivedImport = await model.importExternalDrafts(
            connectorId: deletedDraft.connectorId,
            sourceKind: deletedDraft.sourceKind,
            sourceLabel: deletedDraft.sourceLabel,
            actor: "connector:obsidian",
            weekStart: model.weekStart,
            targetDay: .mon,
            targetBacklog: false,
            drafts: [deletedDraft],
            allowReviveTombstones: true
        )
        XCTAssertEqual(revivedImport?.revived, 1)
        let revivedId = try XCTUnwrap(revivedImport?.createdBlockIds.first)
        XCTAssertNotNil(model.connectors.linksByBlockId[revivedId])

        let connectorActivity = try await store.listActivityFiltered(limit: 20, actorFilter: "connector", sinceSeq: nil)
        XCTAssertFalse(connectorActivity.isEmpty)
        XCTAssertTrue(connectorActivity.allSatisfy { KuroFormatters.isConnectorActor($0.actor) })
    }

    @MainActor
    func testSimultaneousObsidianAndMcpContextAndCancelGenerationReset() async throws {
        let store = FixtureStoreClient()
        let model = AppModel(store: store)
        await model.boot()
        await model.discoverMcpServers()
        let linear = try XCTUnwrap(model.connectors.servers.first { $0.serverName == "linear" })

        _ = await model.scanObsidianDrafts()
        _ = await model.pullMcpTool(server: linear, toolName: "list_my_issues")
        XCTAssertNotNil(model.connectors.lastObsidianScan)
        XCTAssertNotNil(model.connectors.lastMcpPull)

        let bothAfterMcp = AskKuroContextStrip.buildSnippets(
            connectors: model.connectors,
            includeObsidian: true,
            includeMcpDrafts: true
        )
        XCTAssertEqual(bothAfterMcp.count, 4)

        _ = await model.scanObsidianDrafts()
        XCTAssertNotNil(model.connectors.lastObsidianScan)
        XCTAssertNotNil(model.connectors.lastMcpPull)
        let bothAfterObsidian = AskKuroContextStrip.buildSnippets(
            connectors: model.connectors,
            includeObsidian: true,
            includeMcpDrafts: true
        )
        XCTAssertEqual(bothAfterObsidian.count, 4)

        var crowded = ConnectorState()
        let makeDraft: (String, String, String) -> ExternalPullDraft = { kind, label, id in
            ExternalPullDraft(
                connectorId: "\(kind):1", sourceKind: kind, sourceLabel: label,
                externalId: id, externalUrl: nil, textMd: id, minutes: nil, dueDate: nil, status: .new
            )
        }
        crowded.lastObsidianScan = ObsidianPullResult(
            connectorId: "obsidian:1", vaultName: "Notes",
            drafts: (1...14).map { makeDraft("obsidian", "Notes", "obs-\($0)") },
            scannedFiles: 1, skippedSymlinks: 0, truncated: false
        )
        crowded.lastMcpPull = McpPullResult(
            connectorId: "mcp:lin", serverName: "Linear", toolName: "list",
            drafts: (1...3).map { makeDraft("mcp", "Linear", "mcp-\($0)") },
            truncated: false
        )
        let fair = AskKuroContextStrip.buildSnippets(connectors: crowded, includeObsidian: true, includeMcpDrafts: true)
        XCTAssertEqual(fair.count, 12)
        XCTAssertEqual(fair.filter { $0.sourceLabel == "Notes" }.count, 9)
        XCTAssertEqual(fair.filter { $0.sourceLabel == "Linear" }.count, 3)

        let genBefore = model.connectors.pullGeneration
        let inspectBefore = model.connectors.inspectGeneration
        model.cancelConnectorRun()
        XCTAssertEqual(model.connectors.pullGeneration, genBefore &+ 1)
        XCTAssertEqual(model.connectors.inspectGeneration, inspectBefore &+ 1)
        XCTAssertFalse(model.connectors.pulling)
        XCTAssertNil(model.connectors.lastError)

        let subsequent = await model.pullMcpTool(server: linear, toolName: "list_my_issues")
        XCTAssertNotNil(subsequent)

        store.simulatePendingCancel()
        let cancelledResult = await model.pullMcpTool(server: linear, toolName: "list_my_issues")
        XCTAssertNil(cancelledResult)
        XCTAssertNil(model.connectors.lastError)
        let afterCancelled = await model.pullMcpTool(server: linear, toolName: "list_my_issues")
        XCTAssertNotNil(afterCancelled)
    }

    #if os(macOS) && canImport(KuroFetchFFI)
    @MainActor
    func testLiveObsidianImportUndoRedoRolloverAndTombstone() async throws {
        let rootDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("kuro_c4_live_\(UUID().uuidString)", isDirectory: true)
        let vaultDir = rootDir.appendingPathComponent("ObsidianVault", isDirectory: true)
        try FileManager.default.createDirectory(at: vaultDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: rootDir) }

        let noteURL = vaultDir.appendingPathComponent("Tasks.md")
        let noteBody = """
        # Sprint
        - [ ] Ship connector source badges 30m ^obs-badge
        """
        try noteBody.write(to: noteURL, atomically: true, encoding: .utf8)

        let dbURL = rootDir.appendingPathComponent("test.db")
        let store = try LiveFFIStoreClient.open(dbPath: dbURL.path)
        _ = try await store.updateSettings(UpdateSettingsPatch(obsidianDir: vaultDir.path))
        let model = AppModel(store: store)
        await model.boot()
        defer { model.shutdown() }

        let scanResult = await model.scanObsidianDrafts()
        let scan = try XCTUnwrap(scanResult)
        let draft = try XCTUnwrap(scan.drafts.first)
        XCTAssertEqual(draft.status, .new)

        let week1 = model.weekStart
        let importedResult = await model.importExternalDrafts(
            connectorId: draft.connectorId,
            sourceKind: draft.sourceKind,
            sourceLabel: draft.sourceLabel,
            actor: "connector:obsidian",
            weekStart: week1,
            targetDay: .mon,
            targetBacklog: false,
            drafts: [draft],
            allowReviveTombstones: false
        )
        let imported = try XCTUnwrap(importedResult)
        XCTAssertEqual(imported.added, 1)
        let blockId = try XCTUnwrap(imported.createdBlockIds.first)
        XCTAssertNotNil(model.connectors.linksByBlockId[blockId])

        let connectorEntries = try await store.listActivityFiltered(limit: 10, actorFilter: "connector", sinceSeq: nil)
        XCTAssertFalse(connectorEntries.isEmpty)
        XCTAssertTrue(connectorEntries.allSatisfy { KuroFormatters.isConnectorActor($0.actor) })

        await model.undo()
        XCTAssertNil(model.connectors.linksByBlockId[blockId])

        await model.redo()
        XCTAssertNotNil(model.connectors.linksByBlockId[blockId])

        let week2 = try store.shiftWeekStartDate(week1, deltaWeeks: 1)
        await model.openWeek(week2)
        await model.triggerRollover()

        let notesBlocks = model.week?.bucket(for: .notes).blocks ?? []
        let carried = try XCTUnwrap(notesBlocks.first { $0.textMd.contains("Ship connector source badges") })
        XCTAssertNotNil(model.connectors.linksByBlockId[carried.id])

        await model.deleteBlock(blockId: carried.id)
        XCTAssertNil(model.connectors.linksByBlockId[carried.id])

        let rescanResult = await model.scanObsidianDrafts()
        let rescan = try XCTUnwrap(rescanResult)
        let tombstonedDraft = try XCTUnwrap(rescan.drafts.first { $0.externalId == draft.externalId })
        XCTAssertEqual(tombstonedDraft.status, .userDeleted)

        let blockedResult = await model.importExternalDrafts(
            connectorId: tombstonedDraft.connectorId,
            sourceKind: tombstonedDraft.sourceKind,
            sourceLabel: tombstonedDraft.sourceLabel,
            actor: "connector:obsidian",
            weekStart: week2,
            targetDay: .mon,
            targetBacklog: false,
            drafts: [tombstonedDraft],
            allowReviveTombstones: false
        )
        let blockedReimport = try XCTUnwrap(blockedResult)
        XCTAssertGreaterThanOrEqual(blockedReimport.skippedTombstoned, 1)
        XCTAssertEqual(blockedReimport.added, 0)
        XCTAssertEqual(blockedReimport.revived, 0)
    }
    #endif
}
