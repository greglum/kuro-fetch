import SwiftUI
import Shelfwake

public struct ActivitySheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    private enum ActorFilter: String, CaseIterable {
        case all = "All"
        case desktop = "Desktop"
        case mcp = "AI"
    }

    @State private var entries: [ActivityEntry] = []
    @State private var filter: ActorFilter = .all
    @State private var loading = false
    @State private var busySeq: Int64?

    public init(model: AppModel) {
        self.model = model
    }

    private var visibleEntries: [ActivityEntry] {
        entries.filter { entry in
            switch filter {
            case .all: return true
            case .mcp: return KuroFormatters.isAiActor(entry.actor)
            case .desktop: return entry.actor.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == "desktop"
            }
        }
    }

    public var body: some View {
        KuroSheetContainer(title: "Activity Log", maxWidth: 620, onClose: { model.closeModal(.activity) }) {
            HStack(spacing: 4) {
                ForEach(ActorFilter.allCases, id: \.self) { tab in
                    let active = filter == tab
                    Button {
                        filter = tab
                    } label: {
                        Text(tab.rawValue)
                            .font(.system(size: 12, weight: active ? .semibold : .regular))
                            .padding(.horizontal, 12)
                            .padding(.vertical, 5)
                            .background(active ? theme.cardSurface : Color.clear, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                            .foregroundStyle(active ? theme.foreground : theme.mutedForeground)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(3)
            .background(theme.muted, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))

            if loading && entries.isEmpty {
                Text("Loading activity…")
                    .font(.system(size: 13))
                    .foregroundStyle(theme.mutedForeground)
            } else if visibleEntries.isEmpty {
                Text("No matching activity entries yet.")
                    .font(.system(size: 13))
                    .foregroundStyle(theme.mutedForeground)
                    .padding(.vertical, ShelfwakeSpacing.md)
            } else {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    ForEach(visibleEntries) { entry in
                        entryRow(entry)
                    }
                }
            }
        } footer: {
            Button("Refresh") {
                Task { await load() }
            }
            .disabled(loading || busySeq != nil)
            Button("Done") {
                model.closeModal(.activity)
            }
        }
        .task {
            await load()
        }
        .onChange(of: model.uiRevision) { _, _ in
            Task { await load() }
        }
    }

    private func entryRow(_ entry: ActivityEntry) -> some View {
        let aiActor = KuroFormatters.isAiActor(entry.actor)
        return HStack(alignment: .top, spacing: ShelfwakeSpacing.sm) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: ShelfwakeSpacing.xs) {
                    Text(KuroFormatters.formatActorLabel(entry.actor))
                        .font(.system(size: 11, weight: .semibold))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(aiActor ? theme.aiSoft : theme.muted, in: Capsule())
                        .foregroundStyle(aiActor ? theme.ai : theme.foreground)
                    Text(entry.label)
                        .font(.system(size: 13, weight: .semibold))
                    if entry.blockCount > 1 {
                        Text("(\(entry.blockCount) items)")
                            .font(.system(size: 11))
                            .foregroundStyle(theme.mutedForeground)
                    }
                }
                KuroInlineMarkdownText(entry.summary, fontSize: 12, onOpenURL: model.openSafeURL)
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
                Button("Revert") {
                    Task { await revert(entry.seq) }
                }
                .buttonStyle(.bordered)
                .disabled(busySeq != nil)
                .accessibilityLabel("Revert \(entry.label)")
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
        loading = true
        defer { loading = false }
        do {
            entries = try await model.store.listActivity(limit: 50)
        } catch {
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
