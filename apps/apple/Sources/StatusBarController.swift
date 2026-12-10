import AppKit
import KuroFetchKit
import SwiftUI

/// Menu bar item: left-click toggles the Today popover, right-click or Control-click shows the menu.
@MainActor
public final class StatusBarController: NSObject {
    private let statusItem: NSStatusItem
    private let model: AppModel
    private let popover = NSPopover()
    private let contextMenu = NSMenu()
    private var hostingController: NSHostingController<MenuBarTodayPopoverView>?
    private var activatedForPopover = false
    private let onShow: () -> Void
    private let onCapture: () -> Void
    private let onSyncCalendar: () -> Void
    private let onExportReview: () -> Void
    private let onQuit: () -> Void

    public init(
        model: AppModel,
        onShow: @escaping () -> Void,
        onCapture: @escaping () -> Void,
        onSyncCalendar: @escaping () -> Void,
        onExportReview: @escaping () -> Void,
        onQuit: @escaping () -> Void
    ) {
        self.statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        self.model = model
        self.onShow = onShow
        self.onCapture = onCapture
        self.onSyncCalendar = onSyncCalendar
        self.onExportReview = onExportReview
        self.onQuit = onQuit
        super.init()
        configureButton()
        configureContextMenu()
        configurePopover()
    }

    public func closePopover() {
        if popover.isShown { popover.performClose(nil) }
    }

    private func configureButton() {
        guard let button = statusItem.button else { return }
        if let cg = KuroAssets.loadCGImage(name: "logo-round-64", subdirectory: "brand") {
            let image = NSImage(cgImage: cg, size: NSSize(width: 18, height: 18))
            image.isTemplate = false
            button.image = image
        } else {
            button.image = NSImage(systemSymbolName: "checkmark.circle", accessibilityDescription: "Kuro Fetch")
        }
        button.toolTip = "Kuro Fetch"
        button.setAccessibilityLabel("Kuro Fetch Today")
        button.target = self
        button.action = #selector(handleStatusBarClick(_:))
        _ = button.sendAction(on: [.leftMouseUp, .rightMouseUp])
    }

    private func configureContextMenu() {
        addMenuItem("Show Kuro Fetch", #selector(handleShow))
        contextMenu.addItem(.separator())
        addMenuItem("Quick capture", #selector(handleCapture))
        addMenuItem("Sync Mac Calendar", #selector(handleSyncCalendar))
        addMenuItem("Export Weekly Review", #selector(handleExportReview))
        contextMenu.addItem(.separator())
        addMenuItem("Quit Kuro Fetch", #selector(handleQuit))
    }

    private func addMenuItem(_ title: String, _ action: Selector) {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
        item.target = self
        contextMenu.addItem(item)
    }

    private func configurePopover() {
        let view = MenuBarTodayPopoverView(
            model: model,
            onOpenMainWindow: { [weak self] in
                self?.closePopover()
                self?.onShow()
            },
            onClosePopover: { [weak self] in self?.closePopover() }
        )
        let controller = NSHostingController(rootView: view)
        hostingController = controller
        popover.contentViewController = controller
        popover.contentSize = MenuBarTodayPopoverView.size
        popover.behavior = .transient
        popover.animates = true
    }

    @objc private func handleStatusBarClick(_ sender: Any?) {
        let event = NSApp.currentEvent
        let isContextClick = event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true
        if isContextClick {
            showContextMenu()
        } else if popover.isShown {
            closePopover()
        } else {
            showPopover()
        }
    }

    /// Consumes whether `NSApp` became active specifically to display the Today popover.
    public func consumePopoverActivation() -> Bool {
        defer { activatedForPopover = false }
        return activatedForPopover
    }

    private func showPopover() {
        guard let button = statusItem.button else { return }
        popover.appearance = popoverAppearance()
        activatedForPopover = !NSApp.isActive
        NSApp.activate(ignoringOtherApps: true)
        popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
        popover.contentViewController?.view.window?.makeKey()
        // Read-only refresh: peeks the current week and never creates a week row.
        Task { @MainActor [weak model] in await model?.refreshTodaySnapshot() }
    }

    private func showContextMenu() {
        closePopover()
        statusItem.menu = contextMenu
        statusItem.button?.performClick(nil)
        statusItem.menu = nil
    }

    /// Matches the app's explicit light or dark setting; "system" follows macOS.
    private func popoverAppearance() -> NSAppearance? {
        switch model.effectiveThemeSetting {
        case "light": return NSAppearance(named: .aqua)
        case "dark": return NSAppearance(named: .darkAqua)
        default: return nil
        }
    }

    @objc private func handleShow() { activatedForPopover = false; closePopover(); onShow() }
    @objc private func handleCapture() { activatedForPopover = false; closePopover(); onCapture() }
    @objc private func handleSyncCalendar() { activatedForPopover = false; closePopover(); onSyncCalendar() }
    @objc private func handleExportReview() { activatedForPopover = false; closePopover(); onExportReview() }
    @objc private func handleQuit() { closePopover(); onQuit() }
}
