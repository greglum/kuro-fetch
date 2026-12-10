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
        panel.allowedContentTypes = [mdType, .plainText]
        panel.allowsOtherFileTypes = true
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

    public static func openExternalURL(_ url: URL) {
        NSWorkspace.shared.open(url)
    }
}
