import AppKit
import EventKit
import Foundation
import KuroFetchKit
import SwiftUI

@MainActor
public final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    public static func runMain() {
        let bench = BenchRecorder()
        let config = KuroLaunchConfig.parse()
        let app = NSApplication.shared
        app.setActivationPolicy(config.harnessMode ? .accessory : .regular)
        let delegate = AppDelegate(bench: bench, launchConfig: config)
        app.delegate = delegate
        withExtendedLifetime(delegate) {
            app.run()
        }
    }

    private let bench: BenchRecorder
    private let launchConfig: KuroLaunchConfig
    private let hotkeyManager = GlobalHotkeyManager()
    private lazy var updater = AppUpdater(launchConfig: launchConfig)

    private var model: AppModel?
    private var mainWindow: NSWindow?
    private var statusBar: StatusBarController?
    private var harnessRunner: HarnessRunner?
    private var backupTimer: Timer?
    private var startupBackupWorkItem: DispatchWorkItem?
    private var calendarDebounceWorkItem: DispatchWorkItem?
    private var activeObserver: NSObjectProtocol?
    private var calendarObserver: NSObjectProtocol?
    private var didDeferredSetup = false
    private var isQuitting = false

    public init(bench: BenchRecorder, launchConfig: KuroLaunchConfig) {
        self.bench = bench
        self.launchConfig = launchConfig
        super.init()
    }

    public func applicationDidFinishLaunching(_ notification: Notification) {
        if launchConfig.harnessMode {
            guard KuroLaunchConfig.validateHarnessEnvironment(config: launchConfig) else {
                fputs("error: Harness mode requires --seed-fixture or an isolated KURO_FETCH_DB outside ~/Library/Application Support\n", stderr)
                exit(2)
            }
        }

        let store: any KuroStoreClient
        do {
            store = try openStore()
        } catch {
            showFatalLaunchError(error.localizedDescription)
            return
        }
        bench.stamp("store_open")

        let appModel = AppModel(store: store, launchConfig: launchConfig)
        self.model = appModel

        if launchConfig.harnessMode && launchConfig.snapshotOut != nil {
            let runner = HarnessRunner()
            self.harnessRunner = runner
            Task { @MainActor [weak self] in
                let code = await runner.run(config: self?.launchConfig ?? KuroLaunchConfig(), model: appModel)
                appModel.shutdown()
                exit(code)
            }
            return
        }

        wireHostCallbacks(appModel)
        installMainMenu()
        presentMainWindow(appModel)
    }

    public func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag {
            revealMainWindow()
        }
        return true
    }

    public func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        isQuitting = true
        startupBackupWorkItem?.cancel()
        startupBackupWorkItem = nil
        calendarDebounceWorkItem?.cancel()
        calendarDebounceWorkItem = nil
        backupTimer?.invalidate()
        backupTimer = nil
        if let observer = activeObserver {
            NotificationCenter.default.removeObserver(observer)
            activeObserver = nil
        }
        if let observer = calendarObserver {
            NotificationCenter.default.removeObserver(observer)
            calendarObserver = nil
        }
        hotkeyManager.unregister()
        model?.shutdown()
        return .terminateNow
    }

    public func windowShouldClose(_ sender: NSWindow) -> Bool {
        if isQuitting { return true }
        sender.orderOut(nil)
        return false
    }

    private func openStore() throws -> any KuroStoreClient {
        if launchConfig.seedFixture {
            return FixtureStoreClient(fixedToday: launchConfig.fixedDateIso ?? "2026-12-09")
        }
        let env = ProcessInfo.processInfo.environment
        if let raw = env["KURO_FETCH_DB"]?.trimmingCharacters(in: .whitespacesAndNewlines),
           !raw.isEmpty {
            let expanded = (raw as NSString).expandingTildeInPath
            let parent = URL(fileURLWithPath: expanded).deletingLastPathComponent()
            try? FileManager.default.createDirectory(at: parent, withIntermediateDirectories: true)
            return try LiveFFIStoreClient.open(dbPath: expanded)
        }
        if env["XCTestConfigurationFilePath"] != nil {
            return FixtureStoreClient(fixedToday: launchConfig.fixedDateIso ?? "2026-12-09")
        }
        let store = try LiveFFIStoreClient.openDefault()
        if !launchConfig.harnessMode { store.attachKeychain() }
        return store
    }

    private func wireHostCallbacks(_ appModel: AppModel) {
        if !launchConfig.harnessMode && !launchConfig.seedFixture {
            appModel.selectedMacCalendarIDs = EventKitSyncService.selectedCalendarIDs
            appModel.onReadMacCalendarAccess = { await EventKitSyncService.calendarAccess() }
            appModel.onRequestMacCalendarAccess = { try await EventKitSyncService.requestAccess() }
            appModel.onSaveMacCalendarSelection = { EventKitSyncService.saveCalendarSelection($0) }
        }
        appModel.onSyncMacosCalendar = { [weak appModel] weekStart in
            guard let appModel, appModel.onReadMacCalendarAccess != nil else {
                throw KuroStoreError.io("Mac Calendar is unavailable in this session.")
            }
            let store = appModel.store
            return try await EventKitSyncService.syncWeek(weekStart: weekStart, store: store)
        }
        appModel.onSyncMacosCalendarIfAuthorized = { [weak appModel] weekStart in
            guard let store = appModel?.store else { return nil }
            return try await EventKitSyncService.syncWeekIfAuthorized(weekStart: weekStart, store: store)
        }
        appModel.onPickIcsFile = { await NativePanels.pickIcsFile() }
        appModel.onPickSaveMarkdownPath = { name, dir in
            await NativePanels.pickSaveMarkdown(defaultName: name, obsidianDir: dir)
        }
        appModel.onPickSaveJsonPath = { name in
            await NativePanels.pickSaveJson(defaultName: name)
        }
        appModel.onPickRestoreFile = { [weak appModel] in
            let dir = (appModel?.store as? LiveFFIStoreClient)?.engine.backupDir()
            return await NativePanels.pickRestoreBackupFile(backupDir: dir)
        }
        appModel.onPickObsidianVault = { initialDir in
            await NativePanels.pickObsidianVault(initialDir: initialDir)
        }
        appModel.onPickObsidianOutlineFile = { obsidianDir in
            try await NativePanels.pickObsidianMarkdownFile(obsidianDir: obsidianDir)
        }
        appModel.onOpenExternalURL = { url in
            NativePanels.openExternalURL(url)
        }
        appModel.onCaptureShortcutChanged = { [weak self, weak appModel] shortcut in
            guard let self, let appModel else { return "unavailable" }
            return self.hotkeyManager.register(shortcut: shortcut, onTrigger: self.captureHotkeyTrigger(appModel))
        }
        appModel.onRegisterHotkey = { [weak self, weak appModel] shortcut in
            guard let self, let appModel else {
                return .failure(HotkeyRegistrationError(shortcut: shortcut, reason: "app is closing"))
            }
            return self.hotkeyManager.registerChecked(shortcut: shortcut, onTrigger: self.captureHotkeyTrigger(appModel))
        }
        appModel.onSuspendHotkey = { [weak self, weak appModel] suspended in
            guard let self else { return }
            if suspended {
                self.hotkeyManager.suspend()
            } else if let status = self.hotkeyManager.resumeStatus() {
                appModel?.shortcutStatus = status
            }
        }
        appModel.onFirstDataPaint = { [weak self] in
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.bench.finishFrame1()
                self.runDeferredSetupIfNeeded()
            }
        }
    }

    private func presentMainWindow(_ appModel: AppModel) {
        let size = launchConfig.windowSize ?? CGSize(width: 1280, height: 840)
        let hostingView = NSHostingView(rootView: KuroRootView(model: appModel))
        let window = NSWindow(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "Kuro Fetch"
        window.minSize = NSSize(width: 720, height: 520)
        window.contentView = hostingView
        window.delegate = self
        window.center()
        if launchConfig.harnessMode {
            window.orderBack(nil)
        } else {
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: false)
        }
        self.mainWindow = window
    }

    private func captureHotkeyTrigger(_ appModel: AppModel) -> @MainActor () -> Void {
        { [weak self, weak appModel] in
            self?.revealMainWindow()
            appModel?.openModal(.capture)
        }
    }

    private func revealMainWindow() {
        statusBar?.closePopover()
        guard let window = mainWindow else { return }
        window.deminiaturize(nil)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    private func runDeferredSetupIfNeeded() {
        guard !didDeferredSetup, !launchConfig.harnessMode, let appModel = model else { return }
        didDeferredSetup = true

        if let shortcut = appModel.week?.settings.captureShortcut {
            appModel.shortcutStatus = hotkeyManager.register(shortcut: shortcut, onTrigger: captureHotkeyTrigger(appModel))
        }

        statusBar = StatusBarController(
            model: appModel,
            onShow: { [weak self] in self?.revealMainWindow() },
            onCapture: { [weak self, weak appModel] in
                self?.revealMainWindow()
                appModel?.openModal(.capture)
            },
            onSyncCalendar: { [weak self, weak appModel] in
                self?.revealMainWindow()
                Task { @MainActor in await appModel?.syncCalendar() }
            },
            onExportReview: { [weak self, weak appModel] in
                self?.revealMainWindow()
                Task { @MainActor in await appModel?.exportReview() }
            },
            onQuit: { [weak self] in
                self?.isQuitting = true
                NSApp.terminate(nil)
            }
        )

        activeObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification,
            object: nil,
            queue: .main
        ) { [weak self, weak appModel] _ in
            Task { @MainActor in
                if self?.statusBar?.consumePopoverActivation() == true {
                    await appModel?.refreshTodaySnapshot()
                    return
                }
                await appModel?.checkDataVersion()
                await appModel?.checkTodayRollover()
                await appModel?.syncCalendarForegroundIfEnabled()
            }
        }

        calendarObserver = NotificationCenter.default.addObserver(
            forName: .EKEventStoreChanged,
            object: nil,
            queue: .main
        ) { [weak self, weak appModel] _ in
            Task { @MainActor in
                guard let self, !self.isQuitting, NSApp.isActive else { return }
                self.calendarDebounceWorkItem?.cancel()
                let work = DispatchWorkItem { [weak appModel] in
                    Task { @MainActor in
                        await appModel?.syncCalendarForegroundIfEnabled()
                    }
                }
                self.calendarDebounceWorkItem = work
                DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(2), execute: work)
            }
        }
        if appModel.week?.settings.calendarAutoSync == true {
            EventKitSyncService.warmObserverIfAuthorized()
        }

        let backupWork = DispatchWorkItem { [weak appModel] in
            Task { @MainActor in
                _ = try? await appModel?.store.createBackup()
            }
        }
        startupBackupWorkItem = backupWork
        DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(15), execute: backupWork)

        backupTimer = Timer.scheduledTimer(withTimeInterval: 86_400, repeats: true) { [weak appModel] _ in
            Task { @MainActor in
                _ = try? await appModel?.store.createBackup()
            }
        }
    }

    private func showFatalLaunchError(_ message: String) {
        let alert = NSAlert()
        alert.alertStyle = .critical
        alert.messageText = "Could not open Kuro Fetch"
        alert.informativeText = message
        alert.runModal()
        NSApp.terminate(nil)
    }
}

private extension AppDelegate {
    var isEditingText: Bool {
        (NSApp.keyWindow?.firstResponder ?? mainWindow?.firstResponder) is NSTextView
    }

    func installMainMenu() {
        let mainMenu = NSMenu()
        mainMenu.addItem(buildAppMenuItem())
        mainMenu.addItem(buildFileMenuItem())
        mainMenu.addItem(buildEditMenuItem())
        mainMenu.addItem(buildViewMenuItem())
        mainMenu.addItem(buildHelpMenuItem())
        NSApp.mainMenu = mainMenu
    }

    func buildAppMenuItem() -> NSMenuItem {
        let item = NSMenuItem()
        let menu = NSMenu(title: "Kuro Fetch")
        menu.addItem(withTitle: "About Kuro Fetch", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: "")
        menu.addItem(updater.makeMenuItem())
        menu.addItem(.separator())
        let prefs = menu.addItem(withTitle: "Settings…", action: #selector(menuOpenSettings), keyEquivalent: ",")
        prefs.target = self
        menu.addItem(.separator())
        let quit = menu.addItem(withTitle: "Quit Kuro Fetch", action: #selector(menuQuit), keyEquivalent: "q")
        quit.target = self
        item.submenu = menu
        return item
    }

    func buildFileMenuItem() -> NSMenuItem {
        let item = NSMenuItem()
        let menu = NSMenu(title: "File")
        let cap = menu.addItem(withTitle: "Quick Capture", action: #selector(menuQuickCapture), keyEquivalent: "N")
        cap.keyEquivalentModifierMask = [.command, .shift]
        cap.target = self
        let ask = menu.addItem(withTitle: "Ask Kuro…", action: #selector(menuAskKuro), keyEquivalent: "A")
        ask.keyEquivalentModifierMask = [.command, .shift]
        ask.target = self
        menu.addItem(.separator())
        let sync = menu.addItem(withTitle: "Sync Mac Calendar", action: #selector(menuSyncCalendar), keyEquivalent: "")
        sync.target = self
        let exp = menu.addItem(withTitle: "Export Weekly Review…", action: #selector(menuExportReview), keyEquivalent: "")
        exp.target = self
        item.submenu = menu
        return item
    }

    func buildEditMenuItem() -> NSMenuItem {
        let item = NSMenuItem()
        let menu = NSMenu(title: "Edit")
        let undo = menu.addItem(withTitle: "Undo", action: #selector(menuUndo(_:)), keyEquivalent: "z")
        undo.target = self
        let redo = menu.addItem(withTitle: "Redo", action: #selector(menuRedo(_:)), keyEquivalent: "Z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        redo.target = self
        menu.addItem(.separator())
        menu.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        menu.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        menu.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        menu.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        item.submenu = menu
        return item
    }

    func buildViewMenuItem() -> NSMenuItem {
        let item = NSMenuItem()
        let menu = NSMenu(title: "View")
        let today = menu.addItem(withTitle: "Today", action: #selector(menuViewToday), keyEquivalent: "1")
        today.target = self
        let week = menu.addItem(withTitle: "This Week", action: #selector(menuViewWeek), keyEquivalent: "2")
        week.target = self
        menu.addItem(.separator())
        let search = menu.addItem(withTitle: "Search…", action: #selector(menuSearch), keyEquivalent: "k")
        search.target = self
        let act = menu.addItem(withTitle: "Activity Log", action: #selector(menuActivity), keyEquivalent: "H")
        act.keyEquivalentModifierMask = [.command, .shift]
        act.target = self
        item.submenu = menu
        return item
    }

    func buildHelpMenuItem() -> NSMenuItem {
        let item = NSMenuItem()
        let menu = NSMenu(title: "Help")
        let help = menu.addItem(withTitle: "Kuro Fetch Help", action: #selector(menuOpenHelp), keyEquivalent: "?")
        help.target = self
        item.submenu = menu
        NSApp.helpMenu = menu
        return item
    }

    @objc func menuOpenHelp() { revealMainWindow(); model?.openHelp() }
    @objc func menuOpenSettings() { revealMainWindow(); model?.openModal(.settings) }
    @objc func menuQuickCapture() { revealMainWindow(); model?.openModal(.capture) }
    @objc func menuAskKuro() { revealMainWindow(); model?.openModal(.ask) }
    @objc func menuSearch() { revealMainWindow(); model?.toggleSearch() }
    @objc func menuActivity() { revealMainWindow(); model?.openModal(.activity) }
    @objc func menuViewToday() { revealMainWindow(); Task { @MainActor in await model?.selectView(.today) } }
    @objc func menuViewWeek() { revealMainWindow(); Task { @MainActor in await model?.selectView(.week) } }
    @objc func menuSyncCalendar() { revealMainWindow(); Task { @MainActor in await model?.syncCalendar() } }
    @objc func menuExportReview() { revealMainWindow(); Task { @MainActor in await model?.exportReview() } }

    @objc func menuQuit() {
        isQuitting = true
        NSApp.terminate(nil)
    }

    @objc func menuUndo(_ sender: Any?) {
        if isEditingText {
            NSApp.sendAction(Selector(("undo:")), to: nil, from: sender)
        } else {
            Task { @MainActor in await model?.undo() }
        }
    }

    @objc func menuRedo(_ sender: Any?) {
        if isEditingText {
            NSApp.sendAction(Selector(("redo:")), to: nil, from: sender)
        } else {
            Task { @MainActor in await model?.redo() }
        }
    }
}
