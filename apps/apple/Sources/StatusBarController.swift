import AppKit
import KuroFetchKit

@MainActor
public final class StatusBarController: NSObject {
    private let statusItem: NSStatusItem
    private let onShow: () -> Void
    private let onCapture: () -> Void
    private let onSyncCalendar: () -> Void
    private let onExportReview: () -> Void
    private let onQuit: () -> Void

    public init(
        onShow: @escaping () -> Void,
        onCapture: @escaping () -> Void,
        onSyncCalendar: @escaping () -> Void,
        onExportReview: @escaping () -> Void,
        onQuit: @escaping () -> Void
    ) {
        self.statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        self.onShow = onShow
        self.onCapture = onCapture
        self.onSyncCalendar = onSyncCalendar
        self.onExportReview = onExportReview
        self.onQuit = onQuit
        super.init()
        configure()
    }

    private func configure() {
        if let button = statusItem.button {
            if let cg = KuroAssets.loadCGImage(name: "logo-round-64", subdirectory: "brand") {
                let image = NSImage(cgImage: cg, size: NSSize(width: 18, height: 18))
                image.isTemplate = false
                image.accessibilityDescription = "Kuro Fetch"
                button.image = image
            } else {
                button.image = NSImage(systemSymbolName: "checkmark.circle", accessibilityDescription: "Kuro Fetch")
            }
            button.setAccessibilityTitle("Kuro Fetch")
            button.toolTip = "Kuro Fetch"
        }

        let menu = NSMenu()
        let showItem = NSMenuItem(title: "Show Kuro Fetch", action: #selector(handleShow), keyEquivalent: "")
        showItem.target = self
        menu.addItem(showItem)
        menu.addItem(.separator())

        let capItem = NSMenuItem(title: "Quick capture", action: #selector(handleCapture), keyEquivalent: "")
        capItem.target = self
        menu.addItem(capItem)

        let syncItem = NSMenuItem(title: "Sync Mac Calendar", action: #selector(handleSyncCalendar), keyEquivalent: "")
        syncItem.target = self
        menu.addItem(syncItem)

        let exportItem = NSMenuItem(title: "Export Weekly Review", action: #selector(handleExportReview), keyEquivalent: "")
        exportItem.target = self
        menu.addItem(exportItem)

        menu.addItem(.separator())
        let quitItem = NSMenuItem(title: "Quit Kuro Fetch", action: #selector(handleQuit), keyEquivalent: "")
        quitItem.target = self
        menu.addItem(quitItem)

        statusItem.menu = menu
    }

    @objc private func handleShow() { onShow() }
    @objc private func handleCapture() { onCapture() }
    @objc private func handleSyncCalendar() { onSyncCalendar() }
    @objc private func handleExportReview() { onExportReview() }
    @objc private func handleQuit() { onQuit() }
}
