import AppKit
import SwiftUI
import XCTest
@testable import KuroFetchKit

@MainActor
final class AccessibilityAndFlowTests: XCTestCase {
    private func makeIsolatedDB() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("kf_host_flow_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("test.db")
    }

    func testLiveHostFlowsViewsModalsAndAccessibilityLabels() async throws {
        _ = NSApplication.shared
        NSApp.setActivationPolicy(.accessory)
        let dbURL = try makeIsolatedDB()
        defer { try? FileManager.default.removeItem(at: dbURL.deletingLastPathComponent()) }

        let store = try LiveFFIStoreClient.open(dbPath: dbURL.path)
        var config = KuroLaunchConfig()
        config.harnessMode = true
        let model = AppModel(store: store, launchConfig: config)

        let hosting = NSHostingView(rootView: KuroRootView(model: model))
        hosting.frame = NSRect(origin: .zero, size: CGSize(width: 1280, height: 840))
        let window = NSWindow(
            contentRect: NSRect(x: 40, y: 40, width: 1280, height: 840),
            styleMask: [.titled, .closable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.appearance = NSAppearance(named: .aqua)
        window.contentView = hosting
        window.setContentSize(CGSize(width: 1280, height: 840))
        window.orderBack(nil)
        defer {
            model.shutdown()
            window.orderOut(nil)
        }

        await model.boot()
        XCTAssertTrue(model.isBooted)
        XCTAssertNotNil(model.week)

        await model.addBlock(dayKey: .mon, kind: .todo, textMd: "Inspect host accessibility", minutes: 30, goalId: nil)
        guard let block = model.week?.bucket(for: .mon).blocks.first(where: { $0.textMd == "Inspect host accessibility" }) else {
            return XCTFail("Expected newly added block in Monday bucket")
        }

        await model.toggleTodo(blockId: block.id)
        XCTAssertEqual(model.week?.bucket(for: .mon).blocks.first(where: { $0.id == block.id })?.done, true)

        await model.undo()
        XCTAssertEqual(model.week?.bucket(for: .mon).blocks.first(where: { $0.id == block.id })?.done, false)

        await model.redo()
        XCTAssertEqual(model.week?.bucket(for: .mon).blocks.first(where: { $0.id == block.id })?.done, true)

        await model.sendToBacklog(blockId: block.id)
        XCTAssertNil(model.week?.bucket(for: .mon).blocks.first(where: { $0.id == block.id }))

        await model.moveToToday(blockId: block.id)
        XCTAssertNotNil(model.week?.bucket(for: model.todayDayKey).blocks.first(where: { $0.id == block.id }))

        await model.triggerRollover()
        await model.updateSettings(UpdateSettingsPatch(density: "compact", surface: "oceanic"))
        XCTAssertEqual(model.week?.settings.surface, "oceanic")
        XCTAssertEqual(model.effectiveDensity, "compact")

        for view in [KuroAppView.week, .today, .workback, .review, .backlog, .archive] {
            await model.selectView(view)
            try? await Task.sleep(for: .milliseconds(150))
            window.displayIfNeeded()
            hosting.layoutSubtreeIfNeeded()
            let rep = hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds)
            XCTAssertNotNil(rep, "Expected raster bitmap rep for view \(view.rawValue)")
            if let rep {
                hosting.cacheDisplay(in: hosting.bounds, to: rep)
                let pngBytes = rep.representation(using: .png, properties: [:])?.count ?? 0
                XCTAssertGreaterThan(pngBytes, 10_000, "Rendered PNG unexpectedly tiny for view \(view.rawValue)")
            }
            if [.week, .today, .workback, .review].contains(view) {
                // Offscreen `.accessory` SwiftUI `NSHostingView` windows expose 0 `AXButton` children;
                // AppKit buttons remain checked here, while live SwiftUI AX audits run in `KuroFetchUITests`.
                let unlabeled = collectButtonAudit(root: hosting, window: window)
                XCTAssertTrue(unlabeled.isEmpty, "Unlabeled AXButtons in \(view.rawValue): \(unlabeled)")
            }
        }

        for modal in KuroModalKind.allCases {
            model.openModal(modal)
            try? await Task.sleep(for: .milliseconds(60))
            window.displayIfNeeded()
            hosting.layoutSubtreeIfNeeded()
            XCTAssertEqual(model.activeModal, modal, "Expected activeModal == \(modal)")
            model.closeModal(modal)
            XCTAssertNil(model.activeModal, "Expected activeModal cleared after closing \(modal)")
        }
    }

    private func collectButtonAudit(root: NSView, window: NSWindow) -> [String] {
        var queue: [AnyObject] = [window, root]
        var cursor = 0
        var seen: Set<ObjectIdentifier> = []
        var unlabeled: [String] = []
        let ignoredSubroles: Set<String> = [
            "AXCloseButton", "AXMinimizeButton", "AXZoomButton", "AXFullScreenButton",
            "AXIncrementArrow", "AXDecrementArrow", "AXIncrementPage", "AXDecrementPage"
        ]

        while cursor < queue.count && seen.count < 4000 {
            let current = queue[cursor]
            cursor += 1
            let oid = ObjectIdentifier(current)
            guard !seen.contains(oid) else { continue }
            seen.insert(oid)

            if let view = current as? NSView {
                for sub in view.subviews {
                    queue.append(sub)
                }
            }
            if let el = current as? any NSAccessibilityProtocol {
                let role = el.accessibilityRole()?.rawValue ?? ""
                let subrole = el.accessibilitySubrole()?.rawValue ?? ""
                if role == NSAccessibility.Role.button.rawValue && !ignoredSubroles.contains(subrole) {
                    let title = el.accessibilityTitle()?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    let label = el.accessibilityLabel()?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    let help = el.accessibilityHelp()?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    if title.isEmpty && label.isEmpty && help.isEmpty {
                        unlabeled.append("\(type(of: current)) subrole=\(subrole)")
                    }
                }
                if let children = el.accessibilityChildren() {
                    for child in children { queue.append(child as AnyObject) }
                }
            }
        }
        return unlabeled
    }
}
