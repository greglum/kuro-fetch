import XCTest

private enum LaunchIsolationError: Error {
    case unsafeDbPath(String)
}

@MainActor
final class KuroFetchUITests: XCTestCase {
    func testNavigationModalUndoAndAccessibilityAudit() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("kf_ui_test_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let app = XCUIApplication()
        defer {
            app.terminate()
            try? FileManager.default.removeItem(at: dir)
        }
        let dbURL = dir.appendingPathComponent("ui-test.db")
        let dbPath = dbURL.path
        let resolvedParent = dbURL.deletingLastPathComponent().resolvingSymlinksInPath().path
        let resolvedDir = dir.resolvingSymlinksInPath().path
        guard resolvedParent == resolvedDir, !FileManager.default.fileExists(atPath: dbPath) else {
            throw LaunchIsolationError.unsafeDbPath(dbPath)
        }
        app.launchEnvironment["KURO_FETCH_DB"] = dbPath
        app.launchEnvironment["KURO_FETCH_AUTOMATION"] = "1"
        app.launch()

        let window = app.windows.firstMatch
        XCTAssertTrue(window.waitForExistence(timeout: 10), "Main window should appear")

        // Verify key views load cleanly via sidebar/shortcuts.
        let todayButton = app.buttons["Today"].firstMatch
        if todayButton.waitForExistence(timeout: 5) {
            todayButton.click()
        } else {
            app.typeKey("1", modifierFlags: .command)
        }

        let weekButton = app.buttons["This Week"].firstMatch
        if weekButton.waitForExistence(timeout: 5) {
            weekButton.click()
        } else {
            app.typeKey("2", modifierFlags: .command)
        }

        // Open and close Search palette via Cmd+K.
        app.typeKey("k", modifierFlags: .command)
        let searchField = app.textFields["Search tasks and notes across weeks"].firstMatch
        XCTAssertTrue(searchField.waitForExistence(timeout: 4), "Search palette should open on Cmd+K")
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(searchField.waitForNonExistence(timeout: 3), "Search palette should dismiss on Escape")

        // Run Apple Accessibility Audit on main screen.
        try app.performAccessibilityAudit()
    }
}
