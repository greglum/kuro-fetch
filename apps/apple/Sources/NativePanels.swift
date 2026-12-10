import AppKit
import Foundation
import UniformTypeIdentifiers

@MainActor
public enum NativePanels {
    public static func pickIcsFile() async -> String? {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        if let icsType = UTType(filenameExtension: "ics") {
            panel.allowedContentTypes = [icsType]
        }
        panel.prompt = "Import Calendar"
        return panel.runModal() == .OK ? panel.url?.path : nil
    }

    public static func pickSaveMarkdown(defaultName: String, obsidianDir: String?) async -> String? {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = defaultName
        let mdType = UTType(filenameExtension: "md") ?? .plainText
        panel.allowedContentTypes = [mdType]
        panel.canCreateDirectories = true
        if let dir = obsidianDir?.trimmingCharacters(in: .whitespacesAndNewlines), !dir.isEmpty {
            let expanded = (dir as NSString).expandingTildeInPath
            if FileManager.default.fileExists(atPath: expanded) {
                panel.directoryURL = URL(fileURLWithPath: expanded, isDirectory: true)
            }
        }
        panel.prompt = "Export Review"
        return panel.runModal() == .OK ? panel.url?.path : nil
    }

    public static func pickSaveJson(defaultName: String) async -> String? {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = defaultName
        panel.allowedContentTypes = [.json]
        panel.canCreateDirectories = true
        panel.prompt = "Export JSON"
        return panel.runModal() == .OK ? panel.url?.path : nil
    }

    public static func pickRestoreBackupFile(backupDir: String?) async -> String? {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        var types: [UTType] = [.json]
        if let dbType = UTType(filenameExtension: "db") { types.append(dbType) }
        if let sqliteType = UTType(filenameExtension: "sqlite") { types.append(sqliteType) }
        panel.allowedContentTypes = types
        if let dir = backupDir?.trimmingCharacters(in: .whitespacesAndNewlines),
           !dir.isEmpty,
           FileManager.default.fileExists(atPath: dir) {
            panel.directoryURL = URL(fileURLWithPath: dir, isDirectory: true)
        }
        panel.prompt = "Choose Backup"
        return panel.runModal() == .OK ? panel.url?.path : nil
    }

    public static func pickObsidianMarkdownFile(obsidianDir: String) async throws -> String? {
        let expandedRoot = (obsidianDir as NSString).expandingTildeInPath
        let canonicalRoot = URL(fileURLWithPath: expandedRoot).resolvingSymlinksInPath().path
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        var types: [UTType] = [.plainText]
        if let mdType = UTType(filenameExtension: "md") { types.insert(mdType, at: 0) }
        panel.allowedContentTypes = types
        if FileManager.default.fileExists(atPath: canonicalRoot) {
            panel.directoryURL = URL(fileURLWithPath: canonicalRoot, isDirectory: true)
        }
        panel.prompt = "Import Outline"
        guard panel.runModal() == .OK, let chosenUrl = panel.url else {
            return nil
        }
        let canonicalChosen = chosenUrl.resolvingSymlinksInPath().path
        let prefix = canonicalRoot.hasSuffix("/") ? canonicalRoot : canonicalRoot + "/"
        guard canonicalChosen.hasPrefix(prefix) else {
            throw NSError(
                domain: "KuroFetch",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "Selected Markdown file must live inside your configured Obsidian folder."]
            )
        }
        return String(canonicalChosen.dropFirst(prefix.count))
    }

    public static func openExternalURL(_ url: URL) {
        NSWorkspace.shared.open(url)
    }
}
