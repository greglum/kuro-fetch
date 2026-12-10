import SwiftUI
import Shelfwake

public struct SettingsSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    private enum SettingsTab: String, CaseIterable {
        case general = "General"
        case ai = "AI Providers"
        case mcp = "MCP Connect"
        case connectors = "Connectors"
    }

    @State private var tab: SettingsTab
    @State private var hoursInput = "8"
    @State private var hoursError = ""
    @State private var obsidianInput = ""

    private static let themeOptions: [(value: String, label: String)] = [
        ("light", "Light"),
        ("system", "System"),
        ("dark", "Dark"),
    ]
    private static let surfaceOptions: [(value: String, label: String)] =
        KuroSurface.allCases.map { ($0.rawValue, $0.displayName) }
    private static let densityOptions: [(value: String, label: String)] = [
        ("comfortable", "Comfortable"),
        ("compact", "Compact"),
    ]

    public init(model: AppModel) {
        self.model = model
        let initial: SettingsTab
        switch model.launchConfig.settingsSection {
        case "mcp": initial = .mcp
        case "ai", "ask": initial = .ai
        case "connectors", "connector": initial = .connectors
        default: initial = .general
        }
        _tab = State(initialValue: initial)
    }

    private var settings: KuroSettings {
        model.week?.settings ?? KuroSettings()
    }

    private var currentSurface: String {
        KuroSurface.from(settings.surface).rawValue
    }

    public var body: some View {
        KuroSheetContainer(title: "Settings", maxWidth: 660, contentSized: true, onClose: { model.closeModal(.settings) }) {
            KuroSegmentedBar(
                options: SettingsTab.allCases.map { ($0, $0.rawValue) },
                selected: tab,
                onSelect: { tab = $0 }
            )

            switch tab {
            case .general:
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    appearanceSection
                    Divider().overlay(theme.border)
                    capacitySection
                    Divider().overlay(theme.border)
                    obsidianSection
                    Divider().overlay(theme.border)
                    calendarSyncSection
                    Divider().overlay(theme.border)
                    soundSection
                    Divider().overlay(theme.border)
                    backupsAndShortcutSection
                }
            case .ai:
                SettingsAiSection(model: model, settings: settings)
            case .mcp:
                SettingsMcpConnectSection(model: model, settings: settings, standalone: true)
            case .connectors:
                SettingsConnectorsSection(model: model, settings: settings)
            }
        } footer: {
            KuroSecondaryActionButton("Done") {
                model.closeModal(.settings)
            }
        }
        .onAppear { syncInputs() }
        .onChange(of: settings.dayHours) { _, next in
            hoursInput = String(next)
            hoursError = ""
        }
        .onChange(of: settings.obsidianDir) { _, next in
            obsidianInput = next ?? ""
        }
    }

    private var appearanceSection: some View {
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .top, spacing: ShelfwakeSpacing.sm) {
                segmentRow(title: "Theme", options: Self.themeOptions, active: settings.theme) { mode in
                    Task { await model.updateSettings(UpdateSettingsPatch(theme: mode)) }
                }
                segmentRow(title: "Surface", options: Self.surfaceOptions, active: currentSurface) { mode in
                    Task { await model.updateSettings(UpdateSettingsPatch(surface: mode)) }
                }
                segmentRow(title: "Density", options: Self.densityOptions, active: settings.density) { mode in
                    Task { await model.updateSettings(UpdateSettingsPatch(density: mode)) }
                }
            }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                segmentRow(title: "Theme", options: Self.themeOptions, active: settings.theme) { mode in
                    Task { await model.updateSettings(UpdateSettingsPatch(theme: mode)) }
                }
                segmentRow(title: "Surface", options: Self.surfaceOptions, active: currentSurface) { mode in
                    Task { await model.updateSettings(UpdateSettingsPatch(surface: mode)) }
                }
                segmentRow(title: "Density", options: Self.densityOptions, active: settings.density) { mode in
                    Task { await model.updateSettings(UpdateSettingsPatch(density: mode)) }
                }
            }
        }
    }

    private func segmentRow(
        title: String,
        options: [(value: String, label: String)],
        active: String,
        onSelect: @escaping (String) -> Void
    ) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.system(size: 12, weight: .semibold))
            KuroSegmentedBar(options: options, selected: active, onSelect: onSelect)
        }
    }

    private var capacitySection: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Daily Capacity Target")
                .font(.system(size: 12, weight: .semibold))
            HStack(spacing: ShelfwakeSpacing.xs) {
                HStack(spacing: 4) {
                    TextField(
                        text: $hoursInput,
                        prompt: Text("8").foregroundStyle(theme.mutedForeground)
                    ) {
                        EmptyView()
                    }
                    .multilineTextAlignment(.trailing)
                    .monospacedDigit()
                    .kuroModalInput(theme)
                    .frame(width: 52)
                    .onSubmit { commitHours() }
                    .accessibilityLabel("Daily capacity target")
                    Text("h")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(theme.mutedForeground)
                }
                KuroSecondaryActionButton("Save") { commitHours() }
                Text("\(settings.dayHours)h/day · \(settings.dayHours * 5)h/week workweek cap (1–24h)")
                    .font(.system(size: 12))
                    .foregroundStyle(theme.mutedForeground)
            }
            if !hoursError.isEmpty {
                Text(hoursError)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(theme.danger)
            }
        }
    }

    private var obsidianSection: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Obsidian Weekly Review Folder")
                .font(.system(size: 12, weight: .semibold))
            Text("Default desktop export folder and allowed vault directory for MCP file exports.")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)
            HStack(spacing: ShelfwakeSpacing.xs) {
                TextField(
                    text: $obsidianInput,
                    prompt: Text("/Users/you/Vault/Kuro Fetch").foregroundStyle(theme.mutedForeground)
                ) {
                    EmptyView()
                }
                .kuroModalInput(theme)
                .onSubmit { commitObsidian() }
                .accessibilityLabel("Obsidian weekly review folder")
                KuroSecondaryActionButton("Save") { commitObsidian() }
                if !obsidianInput.isEmpty {
                    KuroSecondaryActionButton("Clear") {
                        obsidianInput = ""
                        Task { await model.updateSettings(UpdateSettingsPatch(obsidianDir: "")) }
                    }
                }
            }
        }
    }

    private var calendarSyncSection: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: ShelfwakeSpacing.xs) {
                Toggle(isOn: Binding(
                    get: { settings.calendarAutoSync },
                    set: { next in
                        Task {
                            await model.updateSettings(UpdateSettingsPatch(calendarAutoSync: next))
                            if next {
                                await model.syncCalendarForegroundIfEnabled()
                            }
                        }
                    }
                )) {
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Foreground Calendar Auto-Sync")
                            .font(.system(size: 12, weight: .semibold))
                        Text("Refreshes displayed week on activation and EventKit changes after permission is granted.")
                            .font(.system(size: 11))
                            .foregroundStyle(theme.mutedForeground)
                    }
                }
                .toggleStyle(.switch)

                Spacer(minLength: ShelfwakeSpacing.xs)

                KuroSecondaryActionButton(model.calendarSyncInFlight ? "Syncing…" : "Sync Now", disabled: model.calendarSyncInFlight) {
                    Task { await model.syncCalendar() }
                }
            }

            Toggle(isOn: Binding(
                get: { settings.hideMeetingTimes },
                set: { next in
                    Task { await model.updateSettings(UpdateSettingsPatch(hideMeetingTimes: next)) }
                }
            )) {
                VStack(alignment: .leading, spacing: 1) {
                    Text("Hide start times on meetings")
                        .font(.system(size: 12, weight: .semibold))
                    Text("Shows meeting titles without bold **HH:MM** prefixes in Week and Today.")
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                }
            }
            .toggleStyle(.switch)

            if let err = model.calendarLastError {
                Text(err)
                    .font(.system(size: 11))
                    .foregroundStyle(theme.danger)
                    .lineLimit(1)
            } else if let syncedAt = model.calendarLastSyncedAt {
                Text("Last synced \(syncedAt.formatted(date: .omitted, time: .shortened))")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
            }
        }
    }

    private var soundSection: some View {
        Toggle(isOn: Binding(
            get: { settings.soundEffects },
            set: { next in
                Task { await model.updateSettings(UpdateSettingsPatch(soundEffects: next)) }
            }
        )) {
            VStack(alignment: .leading, spacing: 1) {
                Text("Play subtle sound cues")
                    .font(.system(size: 12, weight: .semibold))
                Text("A soft sound when you clear today, finish a focus session, or review the week.")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
            }
        }
        .toggleStyle(.switch)
    }

    private var backupsAndShortcutSection: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            Text("Backups & Shortcut")
                .font(.system(size: 12, weight: .semibold))
            SettingsBackupSection(model: model)
            HotkeyRecorderField(model: model, current: settings.captureShortcut)
            if !model.shortcutStatus.isEmpty {
                Text("Quick capture hotkey: \(model.shortcutStatus)")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
            }
        }
    }

    private func syncInputs() {
        hoursInput = String(settings.dayHours)
        hoursError = ""
        obsidianInput = settings.obsidianDir ?? ""
    }

    private func commitHours() {
        let clean = hoursInput.trimmingCharacters(in: .whitespacesAndNewlines)
        if let parsed = Int64(clean), parsed >= 1, parsed <= 24 {
            hoursError = ""
            if parsed != settings.dayHours {
                Task { await model.updateSettings(UpdateSettingsPatch(dayHours: parsed)) }
            }
        } else {
            hoursError = "Enter a whole number between 1 and 24."
            hoursInput = String(settings.dayHours)
        }
    }

    private func commitObsidian() {
        let clean = obsidianInput.trimmingCharacters(in: .whitespacesAndNewlines)
        if clean != (settings.obsidianDir ?? "") {
            Task { await model.updateSettings(UpdateSettingsPatch(obsidianDir: clean)) }
        }
    }
}
