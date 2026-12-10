import Foundation
import XCTest
@testable import KuroFetchKit

final class ObsidianSetupTests: XCTestCase {
    func testVaultAccessStatusAndSubdirValidation() throws {
        XCTAssertEqual(ObsidianVaultAccessStatus.inspect(rawPath: nil), .notConfigured)
        XCTAssertEqual(ObsidianVaultAccessStatus.inspect(rawPath: "   "), .notConfigured)
        XCTAssertEqual(
            ObsidianVaultAccessStatus.displayName(for: "~/Documents/Second Brain"),
            "Second Brain"
        )

        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("kuro-obs-status-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }

        let vault = root.appendingPathComponent("My Vault", isDirectory: true)
        try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
        XCTAssertEqual(
            ObsidianVaultAccessStatus.inspect(rawPath: vault.path),
            .available(vaultName: "My Vault")
        )

        let missing = root.appendingPathComponent("Missing Vault", isDirectory: true)
        let missingStatus = ObsidianVaultAccessStatus.inspect(rawPath: missing.path)
        XCTAssertEqual(missingStatus, .missing(vaultName: "Missing Vault"))
        XCTAssertTrue(missingStatus.errorMessage?.contains("could not be found") == true)

        let filePath = root.appendingPathComponent("note.md")
        try "hello".write(to: filePath, atomically: true, encoding: .utf8)
        XCTAssertEqual(
            ObsidianVaultAccessStatus.inspect(rawPath: filePath.path),
            .notAFolder(vaultName: "note.md")
        )

        XCTAssertNil(SettingsObsidianSection.validateSubdir("Kuro Fetch"))
        XCTAssertNil(SettingsObsidianSection.validateSubdir("Reviews/Weekly"))
        XCTAssertNotNil(SettingsObsidianSection.validateSubdir("/tmp/escape"))
        XCTAssertNotNil(SettingsObsidianSection.validateSubdir("../escape"))
        XCTAssertNotNil(SettingsObsidianSection.validateSubdir("~/Vault"))
        XCTAssertNotNil(SettingsObsidianSection.validateSubdir(".obsidian"))
    }

    #if os(macOS)
    @MainActor
    func testOneClickExportSkipsSavePanelAndOverwritesSameWeek() async throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("kuro-obs-export-\(UUID().uuidString)", isDirectory: true)
        let vault = root.appendingPathComponent("Second Brain", isDirectory: true)
        let dbPath = root.appendingPathComponent("test.db").path
        try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }

        let store = try LiveFFIStoreClient.open(dbPath: dbPath)
        var config = KuroLaunchConfig()
        config.fixedDateIso = "2026-12-09"
        config.harnessMode = true
        let model = AppModel(store: store, launchConfig: config)
        defer { model.shutdown() }
        await model.boot()

        var saveDialogOpened = false
        model.onPickSaveMarkdownPath = { (_: String, _: String?) in
            saveDialogOpened = true
            return nil
        }
        model.onPickObsidianVault = { _ in vault.path }

        await model.chooseObsidianVault()
        XCTAssertEqual(model.week?.settings.obsidianDir, vault.path)
        XCTAssertEqual(model.week?.settings.obsidianExportSubdir, "Kuro Fetch")

        await model.exportReview()
        XCTAssertFalse(saveDialogOpened, "One-click export must not open NSSavePanel")

        let expectedFile = vault
            .appendingPathComponent("Kuro Fetch", isDirectory: true)
            .appendingPathComponent("2026-12-07 Week Review.md")
        XCTAssertTrue(FileManager.default.fileExists(atPath: expectedFile.path))

        let firstBody = try String(contentsOf: expectedFile, encoding: .utf8)
        try (firstBody + "\nKeep this reflection.\n").write(to: expectedFile, atomically: true, encoding: .utf8)

        await model.exportReview()
        XCTAssertFalse(saveDialogOpened)
        let secondBody = try String(contentsOf: expectedFile, encoding: .utf8)
        XCTAssertTrue(secondBody.contains("Keep this reflection."))
    }
    #endif
}
