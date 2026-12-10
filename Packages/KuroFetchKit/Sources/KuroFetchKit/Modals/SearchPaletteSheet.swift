import SwiftUI
import Shelfwake

public struct SearchPaletteSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    @State private var query = ""
    @State private var settledQuery = ""
    @State private var hits: [SearchHit] = []
    @State private var searchTask: Task<Void, Never>?
    @FocusState private var queryFocused: Bool

    public init(model: AppModel) {
        self.model = model
    }

    private var trimmedQuery: String {
        query.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var showEmpty: Bool {
        settledQuery == trimmedQuery && !trimmedQuery.isEmpty && hits.isEmpty
    }

    public var body: some View {
        KuroSheetContainer(
            title: "Search",
            maxWidth: 560,
            contentSized: true,
            onClose: { model.closeModal(.search) }
        ) {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .font(.system(size: 13.5, weight: .medium))
                    .foregroundStyle(theme.mutedForeground)
                    .accessibilityHidden(true)

                TextField(
                    text: $query,
                    prompt: Text("Search tasks, notes, and backlog across weeks…")
                        .foregroundStyle(theme.mutedForeground)
                ) {
                    EmptyView()
                }
                .textFieldStyle(.plain)
                .font(.system(size: 14))
                .foregroundStyle(theme.foreground)
                .focused($queryFocused)
                .accessibilityLabel("Search tasks and notes across weeks")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous)
                    .stroke(theme.border, lineWidth: 1)
            )

            if trimmedQuery.isEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .happy, width: 42)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Instant FTS5 Search")
                            .font(.system(size: 12.5, weight: .semibold))
                            .foregroundStyle(theme.foreground)
                        Text("Type any keyword, goal, or note phrase to jump straight to that week. Press Esc to close.")
                            .font(.system(size: 11.5))
                            .foregroundStyle(theme.mutedForeground)
                    }
                }
                .padding(.vertical, ShelfwakeSpacing.xs)
            } else if showEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .puzzled, width: 46)
                    Text("No matching items for \"\(trimmedQuery)\".")
                        .font(.system(size: 13))
                        .foregroundStyle(theme.mutedForeground)
                }
                .padding(.vertical, ShelfwakeSpacing.xs)
            } else {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xxs) {
                    ForEach(hits) { hit in
                        hitRow(hit)
                    }
                }
            }
        } footer: {
            KuroSecondaryActionButton("Close") {
                model.closeModal(.search)
            }
        }
        .onAppear {
            query = ""
            settledQuery = ""
            hits = []
            queryFocused = true
        }
        .onChange(of: query) { _, _ in
            scheduleSearch()
        }
        .onDisappear {
            searchTask?.cancel()
        }
    }

    private func hitRow(_ hit: SearchHit) -> some View {
        let isBacklog = hit.weekStart == "icebox" || hit.weekStart == "backlog" || hit.weekStart == "1970-01-05"
        let weekLabel = isBacklog ? "Backlog" : hit.weekStart
        return Button {
            Task {
                if isBacklog {
                    await model.selectView(.backlog)
                } else {
                    await model.openWeek(hit.weekStart)
                }
                model.closeModal(.search)
            }
        } label: {
            HStack(spacing: ShelfwakeSpacing.sm) {
                Text(KuroMarkdownParser.plainText(from: hit.textMd))
                    .font(.system(size: 13))
                    .strikethrough(hit.done)
                    .foregroundStyle(hit.done ? theme.mutedForeground : theme.foreground)
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text("\(weekLabel) · \(hit.dayKey.shortLabel)")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(theme.mutedForeground)
                    .shelfwakeMonospacedDigits()
            }
            .padding(.horizontal, ShelfwakeSpacing.sm)
            .padding(.vertical, ShelfwakeSpacing.xs)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                    .stroke(theme.border, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
    }

    private func scheduleSearch() {
        searchTask?.cancel()
        let raw = query
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            hits = []
            settledQuery = ""
            return
        }
        searchTask = Task {
            try? await Task.sleep(for: .milliseconds(120))
            guard !Task.isCancelled else { return }
            do {
                let res = try await model.store.searchBlocks(query: raw, limit: 30)
                if !Task.isCancelled {
                    hits = res
                    settledQuery = trimmed
                }
            } catch {
                if !Task.isCancelled {
                    hits = []
                    settledQuery = trimmed
                }
            }
        }
    }
}
