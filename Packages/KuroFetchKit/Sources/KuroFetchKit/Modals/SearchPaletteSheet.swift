import Shelfwake
import SwiftUI

public struct SearchPaletteSheet: View {
    @Environment(\.kuroTheme) private var theme
    @Environment(\.colorScheme) private var systemColorScheme
    public let model: AppModel

    @State private var query = ""
    @State private var settledQuery = ""
    @State private var hits: [SearchHit] = []
    @State private var selectedIndex = 0
    @State private var searchTask: Task<Void, Never>?
    @FocusState private var queryFocused: Bool

    public init(model: AppModel) {
        self.model = model
    }

    private var trimmedQuery: String {
        query.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var matchingCommands: [PaletteCommand] {
        PaletteCommand.all.filter { $0.matches(trimmedQuery) }
    }

    private var totalRows: Int {
        matchingCommands.count + hits.count
    }

    private var showEmpty: Bool {
        settledQuery == trimmedQuery && !trimmedQuery.isEmpty && matchingCommands.isEmpty && hits.isEmpty
    }

    public var body: some View {
        KuroSheetContainer(
            title: "Command Palette",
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
                    prompt: Text("Type a command or search tasks across weeks…")
                        .foregroundStyle(theme.mutedForeground)
                ) {
                    EmptyView()
                }
                .textFieldStyle(.plain)
                .font(.system(size: 14))
                .foregroundStyle(theme.foreground)
                .focused($queryFocused)
                .onSubmit { executeSelected() }
                .accessibilityLabel("Command palette and search")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous)
                    .stroke(theme.border, lineWidth: 1)
            )
            .onKeyPress(.upArrow) {
                guard totalRows > 0 else { return .ignored }
                selectedIndex = max(0, selectedIndex - 1)
                return .handled
            }
            .onKeyPress(.downArrow) {
                guard totalRows > 0 else { return .ignored }
                selectedIndex = min(totalRows - 1, selectedIndex + 1)
                return .handled
            }

            if showEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .puzzled, width: 46)
                    Text("No matching commands or items for \"\(trimmedQuery)\".")
                        .font(.system(size: 13))
                        .foregroundStyle(theme.mutedForeground)
                }
                .padding(.vertical, ShelfwakeSpacing.xs)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                        if !matchingCommands.isEmpty {
                            Text("Commands")
                                .font(.system(size: 11, weight: .semibold))
                                .foregroundStyle(theme.mutedForeground)
                            ForEach(Array(matchingCommands.enumerated()), id: \.element.id) { idx, cmd in
                                commandRow(cmd, highlighted: idx == selectedIndex)
                            }
                        }

                        if !hits.isEmpty {
                            Text("Tasks & Notes")
                                .font(.system(size: 11, weight: .semibold))
                                .foregroundStyle(theme.mutedForeground)
                                .padding(.top, matchingCommands.isEmpty ? 0 : 4)
                            ForEach(Array(hits.enumerated()), id: \.element.id) { idx, hit in
                                hitRow(hit, highlighted: (matchingCommands.count + idx) == selectedIndex)
                            }
                        }
                    }
                }
                .frame(maxHeight: 320)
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
            selectedIndex = 0
            queryFocused = true
        }
        .onChange(of: query) { _, _ in
            selectedIndex = 0
            scheduleSearch()
        }
        .onDisappear {
            searchTask?.cancel()
        }
    }

    private func commandRow(_ cmd: PaletteCommand, highlighted: Bool) -> some View {
        Button {
            runCommand(cmd)
        } label: {
            HStack(spacing: ShelfwakeSpacing.sm) {
                Image(systemName: cmd.icon)
                    .font(.system(size: 12.5))
                    .foregroundStyle(highlighted ? theme.primary : theme.mutedForeground)
                    .frame(width: 18)
                    .accessibilityHidden(true)
                Text(cmd.title)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(theme.foreground)
                Spacer(minLength: ShelfwakeSpacing.xs)
                Text(cmd.subtitle)
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
                    .lineLimit(1)
            }
            .padding(.horizontal, ShelfwakeSpacing.sm)
            .padding(.vertical, 6)
            .background(highlighted ? theme.primarySoft : theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                    .stroke(highlighted ? theme.primaryTintBorder : theme.border, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(cmd.title): \(cmd.subtitle)")
    }

    private func hitRow(_ hit: SearchHit, highlighted: Bool) -> some View {
        let isBacklog = hit.weekStart == "icebox" || hit.weekStart == "backlog" || hit.weekStart == "1970-01-05"
        let weekLabel = isBacklog ? "Backlog" : hit.weekStart
        return Button {
            openHit(hit)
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
            .background(highlighted ? theme.primarySoft : theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                    .stroke(highlighted ? theme.primaryTintBorder : theme.border, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(KuroMarkdownParser.plainText(from: hit.textMd)) in \(weekLabel) \(hit.dayKey.label)")
    }

    private func executeSelected() {
        let cmds = matchingCommands
        if selectedIndex >= 0 && selectedIndex < cmds.count {
            runCommand(cmds[selectedIndex])
            return
        }
        let hitIdx = selectedIndex - cmds.count
        if hitIdx >= 0 && hitIdx < hits.count {
            openHit(hits[hitIdx])
        }
    }

    private func runCommand(_ cmd: PaletteCommand) {
        let scheme = systemColorScheme
        model.closeModal(.search)
        Task {
            await cmd.run(model, scheme)
        }
    }

    /// Closes Search, then opens the hit's week or Backlog and highlights the exact block.
    private func openHit(_ hit: SearchHit) {
        model.closeModal(.search)
        Task {
            await model.revealBlock(weekStart: hit.weekStart, dayKey: hit.dayKey, blockId: hit.blockId)
        }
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
                    if selectedIndex >= totalRows {
                        selectedIndex = max(0, totalRows - 1)
                    }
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
