import Foundation
import Shelfwake
import SwiftUI

public struct SettingsBackupSection: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    private struct PendingRestore: Identifiable {
        var id: String { path }
        let path: String
        let label: String
    }

    @State private var showRecentBackups = false
    @State private var backups: [BackupEntry] = []
    @State private var loadingBackups = false
    @State private var pendingRestore: PendingRestore?
    @State private var busy = false

    public init(model: AppModel) {
        self.model = model
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            HStack(spacing: ShelfwakeSpacing.xs) {
                KuroSecondaryActionButton("Create SQLite Backup", disabled: busy) {
                    Task { await model.createBackup() }
                }
                KuroSecondaryActionButton("Export JSON Snapshot", disabled: busy) {
                    Task { await model.exportJson() }
                }
                KuroSecondaryActionButton("Restore Backup…", disabled: busy) {
                    Task {
                        if let path = await model.pickRestoreFile() {
                            let label = URL(fileURLWithPath: path).lastPathComponent
                            pendingRestore = PendingRestore(path: path, label: label)
                        }
                    }
                }
            }

            DisclosureGroup("Recent Rotating Backups", isExpanded: $showRecentBackups) {
                VStack(alignment: .leading, spacing: 6) {
                    if loadingBackups {
                        Text("Loading backups…")
                            .font(.system(size: 11))
                            .foregroundStyle(theme.mutedForeground)
                    } else if backups.isEmpty {
                        Text("No SQLite backups found yet. Backups are saved daily and before restore.")
                            .font(.system(size: 11))
                            .foregroundStyle(theme.mutedForeground)
                    } else {
                        ForEach(backups) { entry in
                            HStack(spacing: ShelfwakeSpacing.xs) {
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(entry.filename)
                                        .font(.system(size: 11.5, weight: .medium))
                                        .foregroundStyle(theme.foreground)
                                        .lineLimit(1)
                                    Text("\(ByteCountFormatter.string(fromByteCount: entry.bytes, countStyle: .file)) · \(entry.modifiedAt)")
                                        .font(.system(size: 10.5))
                                        .foregroundStyle(theme.mutedForeground)
                                        .lineLimit(1)
                                }
                                Spacer(minLength: 4)
                                KuroSecondaryActionButton("Restore", disabled: busy) {
                                    pendingRestore = PendingRestore(path: entry.path, label: entry.filename)
                                }
                                .accessibilityLabel("Restore \(entry.filename)")
                            }
                        }
                    }
                }
                .padding(.top, 4)
            }
            .font(.system(size: 11.5, weight: .medium))
            .onChange(of: showRecentBackups) { _, expanded in
                if expanded {
                    Task { await reloadBackups() }
                }
            }
        }
        .confirmationDialog(
            "Restore Backup?",
            isPresented: Binding(
                get: { pendingRestore != nil },
                set: { if !$0 { pendingRestore = nil } }
            ),
            titleVisibility: .visible,
            presenting: pendingRestore
        ) { target in
            Button("Restore \(target.label)", role: .destructive) {
                pendingRestore = nil
                Task { await executeRestore(target.path) }
            }
            Button("Cancel", role: .cancel) {
                pendingRestore = nil
            }
        } message: { target in
            Text("Replacing current planner data with \(target.label). Kuro Fetch automatically saves a pre-restore SQLite safety backup first.")
        }
    }

    private func reloadBackups() async {
        loadingBackups = true
        defer { loadingBackups = false }
        backups = await model.listBackups()
    }

    private func executeRestore(_ path: String) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        let ok = await model.restoreFromFile(path: path)
        if ok && showRecentBackups {
            await reloadBackups()
        }
    }
}
