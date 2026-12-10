import XCTest
import Shelfwake
@testable import KuroFetchKit

final class WorkbackAndViewLogicTests: XCTestCase {
    func testLaunchConfigParseAndDatabaseIsolationGuard() throws {
        let cfg = KuroLaunchConfig.parse(arguments: [
            "KuroFetch",
            "--harness",
            "--seed-fixture",
            "--view", "icebox",
            "--modal", "settings",
            "--surface", "oceanic",
            "--theme", "dark",
            "--density", "compact",
            "--high-contrast",
            "--size", "900x700",
            "--fixed-date", "2026-12-09",
            "--snapshot-out", "/tmp/kf_test.png",
            "--close-day-preview",
            "--settings-section", "ai",
        ])
        XCTAssertTrue(cfg.harnessMode)
        XCTAssertTrue(cfg.seedFixture)
        XCTAssertEqual(cfg.initialView, .backlog)
        XCTAssertEqual(cfg.initialModal, .settings)
        XCTAssertEqual(cfg.surfaceOverride, .oceanic)
        XCTAssertEqual(cfg.themeOverride, "dark")
        XCTAssertEqual(cfg.densityOverride, "compact")
        XCTAssertTrue(cfg.highContrastOverride)
        XCTAssertEqual(cfg.windowSize, CGSize(width: 900, height: 700))
        XCTAssertEqual(cfg.fixedDateIso, "2026-12-09")
        XCTAssertEqual(cfg.snapshotOut, "/tmp/kf_test.png")
        XCTAssertTrue(cfg.closeDayPreviewSample)
        XCTAssertEqual(cfg.settingsSection, "ai")

        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: [:]))
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": "   "]))
        let prodPath = (NSHomeDirectory() as NSString)
            .appendingPathComponent("Library/Application Support/com.greglum.kuro-fetch/kuro-fetch.db")
        let weekmarkPath = (NSHomeDirectory() as NSString)
            .appendingPathComponent("Library/Application Support/com.greglum.weekmark/weekmark.db")
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": prodPath]))
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": weekmarkPath]))

        let linkDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("kf_symlink_guard_\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: linkDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: linkDir) }
        let appSupportTarget = (NSHomeDirectory() as NSString)
            .appendingPathComponent("Library/Application Support/com.greglum.weekmark")
        let symlinkURL = linkDir.appendingPathComponent("alias")
        try FileManager.default.createSymbolicLink(atPath: symlinkURL.path, withDestinationPath: appSupportTarget)
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": symlinkURL.appendingPathComponent("weekmark.db").path]))

        let missingTarget = (NSHomeDirectory() as NSString)
            .appendingPathComponent("Library/Application Support/com.greglum.kuro-fetch-nonexistent-\(UUID().uuidString)")
        let danglingLink = linkDir.appendingPathComponent("dangling")
        try FileManager.default.createSymbolicLink(atPath: danglingLink.path, withDestinationPath: missingTarget)
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": danglingLink.appendingPathComponent("test.db").path]))

        let loopA = linkDir.appendingPathComponent("loopA")
        let loopB = linkDir.appendingPathComponent("loopB")
        try FileManager.default.createSymbolicLink(atPath: loopA.path, withDestinationPath: loopB.path)
        try FileManager.default.createSymbolicLink(atPath: loopB.path, withDestinationPath: loopA.path)
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": loopA.appendingPathComponent("loop.db").path]))

        let caseVariantPath = (NSHomeDirectory() as NSString)
            .appendingPathComponent("library/application support/com.greglum.kuro-fetch/kuro-fetch.db")
        XCTAssertFalse(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": caseVariantPath]))

        var liveHarness = KuroLaunchConfig()
        liveHarness.harnessMode = true
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: liveHarness, env: [:]))
        XCTAssertTrue(KuroLaunchConfig.validateIsolatedDatabase(env: ["KURO_FETCH_DB": "/tmp/kf_isolated/test.db"]))
        XCTAssertTrue(KuroLaunchConfig.parse(arguments: ["KuroFetch", "--fixed-date", "2026-12-09"]).harnessMode)

        let safeDb = "/tmp/kf_isolated/bench.db"
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: [:]))

        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_BENCH_LOG": "/tmp/bench.log"]))
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_BENCH_LOG": "/tmp/bench.log", "KURO_FETCH_DB": prodPath]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_BENCH_LOG": "/tmp/bench.log", "KURO_FETCH_DB": safeDb]))

        var seededConfig = KuroLaunchConfig()
        seededConfig.seedFixture = true
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: seededConfig, env: ["KURO_FETCH_BENCH_LOG": "/tmp/bench.log"]))
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: seededConfig, env: ["KURO_FETCH_BENCH_LOG": "/tmp/bench.log", "KURO_FETCH_DB": prodPath]))

        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_BENCH_EXIT": "1"]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_BENCH_EXIT": "1", "KURO_FETCH_DB": safeDb]))

        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": "1"]))
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": "true"]))
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": " 1 "]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": "0"]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": "false"]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["KURO_FETCH_AUTOMATION": "1", "KURO_FETCH_DB": safeDb]))

        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["XCTestConfigurationFilePath": "/tmp/test.xctestconfiguration"]))
        XCTAssertFalse(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["XCTestConfigurationFilePath": "/tmp/test.xctestconfiguration", "KURO_FETCH_DB": prodPath]))
        XCTAssertTrue(KuroLaunchConfig.validateHarnessEnvironment(config: KuroLaunchConfig(), env: ["XCTestConfigurationFilePath": "/tmp/test.xctestconfiguration", "KURO_FETCH_DB": safeDb]))
    }

    @MainActor
    func testWorkbackStateLifecyclePreservesDirtyDraftAndRejectsNonFiniteHours() async {
        let store = FixtureStoreClient()
        let model = AppModel(store: store, launchConfig: KuroLaunchConfig())
        await model.boot()
        await model.loadWorkbackPlans()
        XCTAssertNotNil(model.workback.computed)

        let beforeCount = model.workback.tasks.count
        for bad in ["inf", "nan", "1e30", "0", "1000"] {
            model.workback.newName = "Should stay in draft"
            model.workback.newHours = bad
            await model.addWorkbackTask()
            XCTAssertEqual(model.workback.tasks.count, beforeCount)
            XCTAssertEqual(model.workback.newName, "Should stay in draft")
        }

        model.workback.newName = "Final QA pass"
        model.workback.newHours = "4"
        await model.addWorkbackTask()
        XCTAssertEqual(model.workback.tasks.count, beforeCount + 1)
        XCTAssertTrue(model.workback.dirty)

        // Revisiting Workback while dirty must not overwrite unsaved steps.
        let dirtyCount = model.workback.tasks.count
        await model.loadWorkbackPlans()
        XCTAssertTrue(model.workback.dirty)
        XCTAssertEqual(model.workback.tasks.count, dirtyCount)

        let saved = await model.persistCurrentWorkbackPlan()
        XCTAssertNotNil(saved)
        XCTAssertFalse(model.workback.dirty)

        let badSave = await model.runMutation {
            throw KuroStoreError.validation("Simulated SQLite write failure")
        }
        XCTAssertFalse(badSave)
        model.shutdown()
    }

    @MainActor
    func testTop5CapacityLabelsActivityFiltersAndMcpProbe() async throws {
        let store = FixtureStoreClient()
        var cfg = KuroLaunchConfig()
        cfg.fixedDateIso = "2026-12-09"
        let model = AppModel(store: store, launchConfig: cfg)
        await model.boot()

        let thuLabel = MoveBlockCapacity.destinationLabel(for: .thu, week: model.week, todayIso: model.todayIso)
        XCTAssertTrue(thuLabel.contains("Thu Dec 10"), thuLabel)
        XCTAssertTrue(thuLabel.contains("6h30m free"), thuLabel)

        let wedLabel = MoveBlockCapacity.destinationLabel(for: .wed, week: model.week, todayIso: model.todayIso)
        XCTAssertTrue(wedLabel.contains("Today"), wedLabel)

        let mcpList = try await store.listActivityFiltered(limit: 5, actorFilter: "mcp", sinceSeq: nil)
        XCTAssertEqual(mcpList.count, 1)
        XCTAssertEqual(mcpList[0].actor, "mcp:codex")

        let probe = try await store.probeMcpServer()
        XCTAssertTrue(probe.ok)
        XCTAssertEqual(probe.toolCount, 36)

        await model.updateSettings(UpdateSettingsPatch(calendarAutoSync: true))
        XCTAssertEqual(model.week?.settings.calendarAutoSync, true)
        model.shutdown()
    }
}
