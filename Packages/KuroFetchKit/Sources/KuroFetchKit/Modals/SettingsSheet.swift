import SwiftUI
import Shelfwake

public struct SettingsSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    @State private var hoursInput = "8"
    @State private var hoursError = ""
    @State private var obsidianInput = ""
    @State private var shortcutInput = "CmdOrCtrl+Alt+W"

    private static let themes = ["light", "system", "dark"]
    private static let surfaces = ["slate", "oceanic"]
    private static let densities = ["comfortable", "compact"]

    public init(model: AppModel) {
        self.model = model
    }

    private var settings: KuroSettings {
        model.week?.settings ?? KuroSettings()
    }

    private var currentSurface: String {
        settings.surface == "oceanic" ? "oceanic" : "slate"
    }

    public var body: some View {
        KuroSheetContainer(title: "Settings", maxWidth: 640, onClose: { model.closeModal(.settings) }) {
            appearanceSection
            Divider().overlay(theme.border)
            capacitySection
            Divider().overlay(theme.border)
            obsidianSection
            Divider().overlay(theme.border)
            SettingsAiSection(model: model, settings: settings)
            Divider().overlay(theme.border)
            backupsAndShortcutSection
        } footer: {
            Button("Done") {
                model.closeModal(.settings)
            }
        }
        .onAppear { syncInputs() }
        .onChange(of: settings) { _, _ in syncInputs() }
    }

    private var appearanceSection: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            segmentRow(title: "Theme", options: Self.themes, active: settings.theme) { mode in
                Task { await model.updateSettings(UpdateSettingsPatch(theme: mode)) }
            }
            segmentRow(title: "Surface", options: Self.surfaces, active: currentSurface) { mode in
                Task { await model.updateSettings(UpdateSettingsPatch(surface: mode)) }
            }
            segmentRow(title: "Density", options: Self.densities, active: settings.density) { mode in
                Task { await model.updateSettings(UpdateSettingsPatch(density: mode)) }
            }
        }
    }

    private func segmentRow(
        title: String,
        options: [String],
        active: String,
        onSelect: @escaping (String) -> Void
    ) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.system(size: 12, weight: .semibold))
            HStack(spacing: 4) {
                ForEach(options, id: \.self) { option in
                    let isSelected = active == option
                    Button {
                        onSelect(option)
                    } label: {
                        Text(option)
                            .font(.system(size: 12, weight: isSelected ? .semibold : .regular))
                            .padding(.horizontal, 12)
                            .padding(.vertical, 5)
                            .background(isSelected ? theme.cardSurface : Color.clear, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                            .foregroundStyle(isSelected ? theme.foreground : theme.mutedForeground)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(3)
            .background(theme.muted, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
        }
    }

    private var capacitySection: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Daily capacity target")
                .font(.system(size: 12, weight: .semibold))
            HStack(spacing: ShelfwakeSpacing.xs) {
                TextField("8", text: $hoursInput)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 72)
                    .onSubmit { commitHours() }
                    .accessibilityLabel("Daily capacity target")
                Button("Save") { commitHours() }
                    .buttonStyle(.bordered)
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
        VStack(alignment: .leading, spacing: 6) {
            Text("Obsidian weekly review folder")
                .font(.system(size: 12, weight: .semibold))
            Text("Default desktop export folder and allowed vault directory for MCP file exports.")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)
            HStack(spacing: ShelfwakeSpacing.xs) {
                TextField("/Users/you/Vault/Kuro Fetch", text: $obsidianInput)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { commitObsidian() }
                    .accessibilityLabel("Obsidian weekly review folder")
                Button("Save") { commitObsidian() }
                    .buttonStyle(.bordered)
                if !obsidianInput.isEmpty {
                    Button("Clear") {
                        obsidianInput = ""
                        Task { await model.updateSettings(UpdateSettingsPatch(obsidianDir: "")) }
                    }
                    .buttonStyle(.bordered)
                }
            }
        }
    }

    private var backupsAndShortcutSection: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            Text("Backups & Shortcut")
                .font(.system(size: 12, weight: .semibold))
            HStack(spacing: ShelfwakeSpacing.xs) {
                Button("Create SQLite Backup") {
                    Task { await model.createBackup() }
                }
                .buttonStyle(.bordered)
                Button("Export JSON Snapshot") {
                    Task { await model.exportJson() }
                }
                .buttonStyle(.bordered)
            }
            HStack(spacing: ShelfwakeSpacing.xs) {
                TextField("CmdOrCtrl+Alt+W", text: $shortcutInput)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { commitShortcut() }
                    .accessibilityLabel("Quick capture shortcut")
                Button("Update Hotkey") { commitShortcut() }
                    .buttonStyle(.bordered)
            }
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
        shortcutInput = settings.captureShortcut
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

    private func commitShortcut() {
        let clean = shortcutInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, clean != settings.captureShortcut else { return }
        Task { await model.updateSettings(UpdateSettingsPatch(captureShortcut: clean)) }
    }
}
