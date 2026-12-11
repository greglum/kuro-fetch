import XCTest

/// Runs Xcode's accessibility audit on each main surface with `--seed-fixture` data.
/// The fixture store is in memory, so no run touches a real database.
@MainActor
final class KuroFetchAccessibilityAuditTests: XCTestCase {
    private struct Surface {
        let name: String
        let args: [String]
    }

    private static let surfaces: [Surface] = [
        Surface(name: "Today", args: ["--view", "today"]),
        Surface(name: "This Week", args: ["--view", "week"]),
        Surface(name: "Backlog", args: ["--view", "backlog"]),
        Surface(name: "Quick Capture", args: ["--view", "today", "--modal", "capture"]),
        Surface(name: "Ask Kuro", args: ["--view", "today", "--modal", "ask"]),
        Surface(name: "Activity", args: ["--view", "today", "--modal", "activity"]),
        Surface(name: "Search", args: ["--view", "today", "--modal", "search"]),
        Surface(name: "Settings General", args: ["--modal", "settings", "--settings-section", "general"]),
        Surface(name: "Settings Ask Kuro", args: ["--modal", "settings", "--settings-section", "ai"]),
        Surface(name: "Settings Connect AI App", args: ["--modal", "settings", "--settings-section", "mcp"]),
        Surface(name: "Settings Connected Tools", args: ["--modal", "settings", "--settings-section", "connectors"]),
    ]

    override func setUp() {
        continueAfterFailure = true
    }

    func testAuditLightComfortable() throws {
        try auditAll(variant: ["--theme", "light", "--density", "comfortable"])
    }

    func testAuditDarkCompact() throws {
        try auditAll(variant: ["--theme", "dark", "--density", "compact"])
    }

    func testAuditIncreasedContrast() throws {
        try auditAll(variant: ["--theme", "dark", "--high-contrast"])
    }

    /// Core loop by keyboard only, on real sheets (no harness overlay), with an isolated database.
    func testKeyboardCaptureDoneUndo() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("kf_a11y_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let app = XCUIApplication()
        defer {
            app.terminate()
            try? FileManager.default.removeItem(at: dir)
        }
        app.launchEnvironment["KURO_FETCH_DB"] = dir.appendingPathComponent("a11y.db").path
        app.launchArguments = ["--view", "today", "--size", "1280x840"]
        app.launch()
        XCTAssertTrue(app.windows.firstMatch.waitForExistence(timeout: 10))

        let title = "Keyboard loop task"
        app.typeKey("n", modifierFlags: [.command, .shift])
        let field = app.textFields["Quick capture task"].firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 4), "Quick Capture should open with a focused field")
        app.typeText("today \(title) 30m")
        app.typeKey(.return, modifierFlags: [])
        XCTAssertTrue(field.waitForNonExistence(timeout: 4), "Return should add the task and close Quick Capture")

        let checkbox = app.buttons["Done: \(title)"].firstMatch
        XCTAssertTrue(checkbox.waitForExistence(timeout: 5), "Captured task should appear on Today")
        XCTAssertEqual(checkbox.value as? String, "Open")
        app.typeKey(.downArrow, modifierFlags: [])
        app.typeKey("x", modifierFlags: [])
        XCTAssertTrue(waitForValue(checkbox, "Completed"), "x should mark the selected task done")
        app.typeKey("z", modifierFlags: .command)
        XCTAssertTrue(waitForValue(checkbox, "Open"), "Cmd+Z should undo the completion")
    }

    private func waitForValue(_ element: XCUIElement, _ value: String) -> Bool {
        let predicate = NSPredicate(format: "value == %@", value)
        let exp = XCTNSPredicateExpectation(predicate: predicate, object: element)
        return XCTWaiter().wait(for: [exp], timeout: 5) == .completed
    }

    /// Narrow suppressions for audit findings confirmed as false positives.
    /// Each entry needs a comment with its evidence. None are confirmed yet.
    private static func isKnownFalsePositive(_ issue: XCUIAccessibilityAuditIssue) -> Bool {
        false
    }

    private func auditAll(variant: [String]) throws {
        var total = 0
        for surface in Self.surfaces {
            let app = XCUIApplication()
            app.launchArguments = ["--seed-fixture", "--size", "1280x840"] + variant + surface.args
            app.launch()
            app.activate()
            XCTAssertTrue(app.windows.firstMatch.waitForExistence(timeout: 10), "\(surface.name): window")
            var count = 0
            try app.performAccessibilityAudit(for: .all) { issue in
                count += 1
                print("A11Y-AUDIT surface=\(surface.name) variant=\(variant.joined(separator: " ")) type=\(issue.auditType.rawValue) desc=\(issue.compactDescription) | \(issue.detailedDescription)")
                // Returning false lets XCTest record the issue as a test failure.
                return Self.isKnownFalsePositive(issue)
            }
            print("A11Y-AUDIT-COUNT surface=\(surface.name) count=\(count)")
            total += count
            app.terminate()
        }
        print("A11Y-AUDIT-TOTAL \(total)")
    }
}
