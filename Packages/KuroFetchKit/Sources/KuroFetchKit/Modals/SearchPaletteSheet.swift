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

    private var showEmpty: Bool {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        return settledQuery == trimmed && !trimmed.isEmpty && hits.isEmpty
    }

    public var body: some View {
        KuroSheetContainer(title: "Search items", onClose: { model.closeModal(.search) }) {
            TextField("Search tasks and notes across weeks…", text: $query)
                .textFieldStyle(.plain)
                .font(.system(size: 14))
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
                .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
                .overlay(
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.md)
                        .stroke(theme.border, lineWidth: 1)
                )
                .focused($queryFocused)
                .accessibilityLabel("Search tasks and notes across weeks")

            if showEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .puzzled, width: 48)
                    Text("No matching items.")
                        .font(.system(size: 13))
                        .foregroundStyle(theme.mutedForeground)
                }
                .padding(.vertical, ShelfwakeSpacing.sm)
            } else {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xxs) {
                    ForEach(hits) { hit in
                        hitRow(hit)
                    }
                }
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
        let weekLabel = (hit.weekStart == "1970-01-05" || hit.weekStart == "icebox") ? "backlog" : hit.weekStart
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
                Text("\(weekLabel) · \(hit.dayKey.rawValue)")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
                    .shelfwakeMonospacedDigits()
            }
            .padding(.horizontal, ShelfwakeSpacing.sm)
            .padding(.vertical, ShelfwakeSpacing.xs)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm)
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
