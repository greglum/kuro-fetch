import Foundation
import SwiftUI
import Shelfwake

public enum ObsidianVaultAccessStatus: Equatable, Sendable {
    case notConfigured
    case available(vaultName: String)
    case missing(vaultName: String)
    case notAFolder(vaultName: String)
    case permissionDenied(vaultName: String)

    public static func expandTilde(_ rawPath: String) -> String {
        let trimmed = rawPath.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return "" }
        return (trimmed as NSString).expandingTildeInPath
    }

    public static func displayName(for rawPath: String) -> String {
        let expanded = expandTilde(rawPath)
        guard !expanded.isEmpty else { return "" }
        let name = URL(fileURLWithPath: expanded).lastPathComponent
        if name.isEmpty || name == "/" {
            return "Obsidian Vault"
        }
        return name
    }

    public static func inspect(rawPath: String?) -> ObsidianVaultAccessStatus {
        guard let rawPath else { return .notConfigured }
        let expanded = expandTilde(rawPath)
        guard !expanded.isEmpty else { return .notConfigured }
        let name = displayName(for: expanded)

        var isDir: ObjCBool = false
        guard FileManager.default.fileExists(atPath: expanded, isDirectory: &isDir) else {
            return .missing(vaultName: name)
        }
        guard isDir.boolValue else {
            return .notAFolder(vaultName: name)
        }
        do {
            _ = try FileManager.default.contentsOfDirectory(atPath: expanded)
            return .available(vaultName: name)
        } catch let err as NSError {
            if isPermissionDenied(err) {
                return .permissionDenied(vaultName: name)
            }
            if err.domain == NSCocoaErrorDomain && err.code == NSFileReadNoSuchFileError {
                return .missing(vaultName: name)
            }
            return .permissionDenied(vaultName: name)
        }
    }

    private static func isPermissionDenied(_ err: NSError) -> Bool {
        if err.domain == NSCocoaErrorDomain && err.code == NSFileReadNoPermissionError {
            return true
        }
        if err.domain == NSPOSIXErrorDomain && (err.code == Int(EACCES) || err.code == Int(EPERM)) {
            return true
        }
        if let underlying = err.userInfo[NSUnderlyingErrorKey] as? NSError {
            return isPermissionDenied(underlying)
        }
        return false
    }

    public var errorMessage: String? {
        switch self {
        case .notConfigured, .available:
            return nil
        case .missing:
            return "This vault folder could not be found. It may have been moved, renamed, or disconnected."
        case .notAFolder:
            return "The chosen Obsidian path is not a folder. Choose your Obsidian vault folder again."
        case .permissionDenied:
            return "Kuro Fetch does not have permission to read this folder. Allow access in System Settings > Privacy & Security, or choose your vault again."
        }
    }
}

public struct SettingsObsidianSection: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel
    public let settings: KuroSettings

    @State private var subdirInput = ""
    @State private var subdirError = ""
    @State private var accessStatus: ObsidianVaultAccessStatus = .notConfigured

    public init(model: AppModel, settings: KuroSettings) {
        self.model = model
        self.settings = settings
    }

    private var hasVault: Bool {
        !(settings.obsidianDir ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private var vaultName: String {
        ObsidianVaultAccessStatus.displayName(for: settings.obsidianDir ?? "")
    }

    private var effectiveSubdir: String {
        let trimmed = settings.obsidianExportSubdir.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "Kuro Fetch" : trimmed
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Obsidian Vault")
                .font(.system(size: 12, weight: .semibold))

            if !hasVault {
                HStack(alignment: .center, spacing: ShelfwakeSpacing.xs) {
                    Text("Choose your Obsidian vault to bring in open tasks and save weekly reviews.")
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                    Spacer(minLength: ShelfwakeSpacing.xs)
                    KuroSecondaryActionButton("Choose Vault…") {
                        Task {
                            await model.chooseObsidianVault()
                            refreshVaultStatus()
                        }
                    }
                    .accessibilityLabel("Choose Obsidian vault")
                }
            } else {
                HStack(alignment: .center, spacing: ShelfwakeSpacing.xs) {
                    Image(systemName: "folder")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(theme.primary)
                        .accessibilityHidden(true)
                    Text(vaultName)
                        .font(.system(size: 12.5, weight: .semibold))
                        .foregroundStyle(theme.foreground)
                        .lineLimit(1)
                        .truncationMode(.tail)
                    Spacer(minLength: ShelfwakeSpacing.xs)
                    KuroSecondaryActionButton("Choose Vault…") {
                        Task {
                            await model.chooseObsidianVault()
                            refreshVaultStatus()
                        }
                    }
                    .accessibilityLabel("Change Obsidian vault")
                    KuroSecondaryActionButton("Remove") {
                        subdirError = ""
                        Task { await model.updateSettings(UpdateSettingsPatch(obsidianDir: "")) }
                    }
                    .accessibilityLabel("Remove Obsidian vault")
                }

                if let errorMessage = accessStatus.errorMessage {
                    Text(errorMessage)
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(theme.danger)
                        .padding(.horizontal, ShelfwakeSpacing.xs)
                        .padding(.vertical, 6)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(theme.dangerSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                }

                VStack(alignment: .leading, spacing: 4) {
                    Text("Weekly review subfolder")
                        .font(.system(size: 11.5, weight: .medium))
                    Text("Weekly reviews save straight into \(vaultName)/\(effectiveSubdir)/ with one click.")
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                    HStack(spacing: ShelfwakeSpacing.xs) {
                        TextField(
                            text: $subdirInput,
                            prompt: Text("Kuro Fetch").foregroundStyle(theme.mutedForeground)
                        ) {
                            EmptyView()
                        }
                        .kuroModalInput(theme)
                        .onSubmit { commitSubdir() }
                        .accessibilityLabel("Weekly review export subfolder")
                        KuroSecondaryActionButton("Save") { commitSubdir() }
                    }
                    if !subdirError.isEmpty {
                        Text(subdirError)
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(theme.danger)
                    }
                }
            }
        }
        .onAppear { syncState() }
        .onChange(of: settings.obsidianDir) { _, _ in
            refreshVaultStatus()
        }
        .onChange(of: settings.obsidianExportSubdir) { _, next in
            subdirInput = next
            subdirError = ""
        }
    }

    private func syncState() {
        subdirInput = settings.obsidianExportSubdir
        subdirError = ""
        refreshVaultStatus()
    }

    private func refreshVaultStatus() {
        accessStatus = ObsidianVaultAccessStatus.inspect(rawPath: settings.obsidianDir)
    }

    private func commitSubdir() {
        let raw = subdirInput.trimmingCharacters(in: .whitespacesAndNewlines)
        if raw.isEmpty {
            subdirInput = "Kuro Fetch"
            subdirError = ""
            if settings.obsidianExportSubdir != "Kuro Fetch" {
                Task { await model.updateSettings(UpdateSettingsPatch(obsidianExportSubdir: "Kuro Fetch")) }
            }
            return
        }
        if let validationError = Self.validateSubdir(raw) {
            subdirError = validationError
            return
        }
        let clean = raw.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        subdirError = ""
        subdirInput = clean
        if clean != settings.obsidianExportSubdir {
            Task { await model.updateSettings(UpdateSettingsPatch(obsidianExportSubdir: clean)) }
        }
    }

    nonisolated public static func validateSubdir(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if trimmed.hasPrefix("/") || trimmed.hasPrefix("\\") || trimmed.hasPrefix("~") {
            return "Use a folder name inside your Obsidian vault, not a full path."
        }
        if trimmed.contains("\\") || trimmed.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }) {
            return "Export subfolder contains unsupported characters."
        }
        let clean = trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        if clean.count > 120 {
            return "Export subfolder must be 120 characters or fewer."
        }
        for segment in clean.split(separator: "/", omittingEmptySubsequences: false) {
            if segment.isEmpty || segment == "." || segment == ".." {
                return "Use a folder name inside your Obsidian vault."
            }
            if segment.hasPrefix(".") {
                return "Export subfolder cannot use a hidden folder name."
            }
        }
        return nil
    }
}
