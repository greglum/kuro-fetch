import SwiftUI
import Shelfwake

public struct ActivitySheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    private enum ActorFilter: String, CaseIterable {
        case all = "All"
        case desktop = "Desktop"
        case mcp = "AI"
        case connectors = "Connectors"

        var apiValue: String {
            switch self {
            case .all: return "all"
            case .desktop: return "desktop"
            case .mcp: return "ai"
            case .connectors: return "connector"
            }
        }
    }

    @State private var entries: [ActivityEntry] = []
    @State private var filter: ActorFilter = .all
    @State private var loading = false
    @State private var busySeq: Int64?
    @State private var loadSeq = 0

    public init(model: AppModel) {
        self.model = model
    }

    public var body: some View {
        KuroSheetContainer(title: "Activity Log", maxWidth: 640, onClose: { model.closeModal(.activity) }) {
            KuroSegmentedBar(
                options: ActorFilter.allCases.map { ($0, $0.rawValue) },
                selected: filter,
                onSelect: { filter = $0 }
            )

            if loading && entries.isEmpty {
                Text("Loading activity…")
                    .font(.system(size: 13))
                    .foregroundStyle(theme.mutedForeground)
            } else if entries.isEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .resting, width: 42)
                    Text("No matching activity entries yet.")
                        .font(.system(size: 13))
                        .foregroundStyle(theme.mutedForeground)
                }
                .padding(.vertical, ShelfwakeSpacing.md)
            } else {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    ForEach(entries) { entry in
                        entryRow(entry)
                    }
                }
            }
        } footer: {
            KuroSecondaryActionButton("Refresh", disabled: loading || busySeq != nil) {
                Task { await load() }
            }
            KuroSecondaryActionButton("Done") {
                model.closeModal(.activity)
            }
        }
        .task {
            model.unseenAiActivityCount = 0
            await load()
        }
        .onChange(of: filter) { _, _ in
            Task { await load() }
        }
        .onChange(of: model.uiRevision) { _, _ in
            Task { await load() }
        }
    }

    private func entryRow(_ entry: ActivityEntry) -> some View {
        let aiActor = KuroFormatters.isAiActor(entry.actor)
        let connectorActor = KuroFormatters.isConnectorActor(entry.actor)
        let badgeBg = aiActor ? theme.aiSoft : (connectorActor ? theme.primarySoft : theme.muted)
        let badgeFg = aiActor ? theme.ai : (connectorActor ? theme.primary : theme.foreground)
        let displayLabel = entry.label
            .replacingOccurrences(of: "icebox", with: "backlog")
            .replacingOccurrences(of: "Icebox", with: "Backlog")
        let cleanSummary = entry.summary.trimmingCharacters(in: .whitespacesAndNewlines)
        let duplicateCountSummary = entry.blockCount > 1 && cleanSummary == "\(entry.blockCount) items"
        return HStack(alignment: .center, spacing: ShelfwakeSpacing.sm) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: ShelfwakeSpacing.xs) {
                    Text(KuroFormatters.formatActorLabel(entry.actor))
                        .font(.system(size: 11, weight: .semibold))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(badgeBg, in: Capsule())
                        .foregroundStyle(badgeFg)
                    Text(displayLabel)
                        .font(.system(size: 13, weight: .semibold))
                    if entry.blockCount > 1 {
                        Text("(\(entry.blockCount) items)")
                            .font(.system(size: 11))
                            .foregroundStyle(theme.mutedForeground)
                    }
                }
                if !cleanSummary.isEmpty && !duplicateCountSummary {
                    KuroInlineMarkdownText(entry.summary, fontSize: 12, onOpenURL: model.openSafeURL)
                }
                HStack(spacing: ShelfwakeSpacing.xs) {
                    Text(KuroFormatters.formatActivityTime(entry.createdAt))
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                    if entry.undone {
                        Text("Reverted")
                            .font(.system(size: 11, weight: .medium))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(theme.warningSoft, in: Capsule())
                            .foregroundStyle(theme.warning)
                    } else if !entry.reversible {
                        Text("Superseded by newer edit")
                            .font(.system(size: 11))
                            .foregroundStyle(theme.mutedForeground)
                    }
                }
            }
            Spacer(minLength: ShelfwakeSpacing.xs)
            if !entry.undone && entry.reversible {
                KuroSecondaryActionButton("Revert", disabled: busySeq != nil) {
                    Task { await revert(entry.seq) }
                }
                .accessibilityLabel("Revert \(displayLabel)")
            }
        }
        .padding(ShelfwakeSpacing.sm)
        .opacity(entry.undone ? 0.65 : 1.0)
        .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
        .overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.md)
                .stroke(theme.border, lineWidth: 1)
        )
    }

    private func load() async {
        loadSeq += 1
        let seq = loadSeq
        loading = true
        model.unseenAiActivityCount = 0
        do {
            let loaded = try await model.store.listActivityFiltered(limit: 50, actorFilter: filter.apiValue, sinceSeq: nil)
            guard seq == loadSeq else { return }
            entries = loaded
            loading = false
        } catch {
            guard seq == loadSeq else { return }
            loading = false
            model.showNotice(error.localizedDescription)
        }
    }

    private func revert(_ seq: Int64) async {
        guard busySeq == nil else { return }
        busySeq = seq
        defer { busySeq = nil }
        do {
            let label = try await model.store.undoActivityEntry(seq: seq)
            if !model.weekStart.isEmpty {
                try await model.refresh(targetStart: model.weekStart)
            }
            await load()
            model.showNotice("Reverted: \(label)")
        } catch {
            model.showNotice(error.localizedDescription)
        }
    }
}
