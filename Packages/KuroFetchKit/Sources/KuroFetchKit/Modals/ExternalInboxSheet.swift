import SwiftUI
import Shelfwake

public struct ExternalInboxSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    private enum ImportBucket: String, CaseIterable, Hashable {
        case notes = "Notes"
        case backlog = "Backlog"
        case mon = "Mon"
        case tue = "Tue"
        case wed = "Wed"
        case thu = "Thu"
        case fri = "Fri"

        var targetDay: DayKey {
            switch self {
            case .notes, .backlog: return .notes
            case .mon: return .mon
            case .tue: return .tue
            case .wed: return .wed
            case .thu: return .thu
            case .fri: return .fri
            }
        }

        var targetBacklog: Bool { self == .backlog }
    }

    private struct McpToolOption: Identifiable, Hashable {
        var id: String { "mcp:\(server.connectorId)|\(tool.name)" }
        let server: DiscoveredMcpServer
        let tool: McpToolSummary
    }

    @State private var selectedSourceId = "obsidian"
    @State private var argumentsJson = "{}"
    @State private var bucket: ImportBucket = .notes
    @State private var selectedIds: Set<String> = []
    @State private var allowReviveTombstones = false

    public init(model: AppModel) {
        self.model = model
    }

    private var mcpToolOptions: [McpToolOption] {
        model.connectors.servers.flatMap { server in
            (model.connectors.toolsByConnectorId[server.connectorId] ?? [])
                .filter { $0.safety != .blocked }
                .map { McpToolOption(server: server, tool: $0) }
        }
    }

    private var selectedMcpOption: McpToolOption? {
        mcpToolOptions.first { $0.id == selectedSourceId }
    }

    /// Notion or Linear, when the picker is on a hosted connection.
    private var selectedRemote: RemoteService? {
        model.connectors.remote.pullable.first { "remote:\($0.rawValue)" == selectedSourceId }
    }

    private var hasDeletedDrafts: Bool {
        model.connectors.drafts.contains { $0.status == .userDeleted }
    }

    private var selectedDrafts: [ExternalPullDraft] {
        model.connectors.drafts.filter { draft in
            guard selectedIds.contains(draft.id) else { return false }
            if draft.status == .userDeleted && !allowReviveTombstones { return false }
            return true
        }
    }

    private var isBusy: Bool {
        model.connectors.pulling || model.connectors.importing || model.connectors.discovering
            || model.connectors.inspectingConnectorId != nil || model.connectors.remote.connecting != nil
    }

    public var body: some View {
        KuroSheetContainer(
            title: "Import Tasks",
            closeDisabled: model.connectors.importing,
            maxWidth: 660,
            contentSized: model.connectors.drafts.isEmpty,
            onClose: handleClose
        ) {
            sourceControls
            bucketControls
            if let err = model.connectors.lastError, !err.isEmpty {
                Text(err)
                    .font(.system(size: 12))
                    .foregroundStyle(theme.danger)
                    .padding(ShelfwakeSpacing.xs)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(theme.dangerSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
            }
            if let service = model.connectors.remote.connecting {
                Text("Finish signing in to \(service.label) first, or cancel it in Settings > Connected Tools.")
                    .font(.system(size: 11.5))
                    .foregroundStyle(theme.mutedForeground)
            }
            draftsSection
        } footer: {
            KuroSecondaryActionButton(model.connectors.pulling ? "Cancel Pull" : "Cancel", disabled: model.connectors.importing) {
                if model.connectors.pulling || model.connectors.inspectingConnectorId != nil {
                    model.cancelConnectorRun()
                } else {
                    model.closeModal(.externalInbox)
                }
            }
            KuroPrimaryActionButton(
                model.connectors.importing ? "Importing…" : "Import Selected (\(selectedDrafts.count))",
                disabled: selectedDrafts.isEmpty || isBusy || model.weekStart.isEmpty
            ) {
                Task { await commitImport() }
            }
        }
        .onAppear {
            let exact = mcpToolOptions.first(where: {
                $0.server.connectorId == model.connectors.activeConnectorId
                    && $0.tool.name == model.connectors.activeToolName
            })
            let fallback = model.connectors.activeToolName.isEmpty
                ? mcpToolOptions.first(where: { $0.server.connectorId == model.connectors.activeConnectorId })
                : nil
            if let match = exact ?? fallback {
                selectedSourceId = match.id
            } else if model.connectors.activeConnectorId.hasPrefix("remote:") {
                selectedSourceId = model.connectors.activeConnectorId
            }
            syncSelectionFromDrafts(model.connectors.drafts)
        }
        .task {
            if RemoteService.isAvailableInThisBuild { await model.refreshRemoteStatuses() }
        }
        .onChange(of: selectedSourceId) { _, _ in
            argumentsJson = "{}"
        }
        .onChange(of: model.connectors.drafts) { _, next in
            syncSelectionFromDrafts(next)
        }
        .onChange(of: allowReviveTombstones) { _, allowed in
            if !allowed {
                let deletedIds = Set(model.connectors.drafts.filter { $0.status == .userDeleted }.map(\.id))
                selectedIds.subtract(deletedIds)
            }
        }
    }

    private var sourceControls: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            HStack(spacing: ShelfwakeSpacing.xs) {
                Text("Source")
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                KuroSecondaryActionButton(model.connectors.discovering ? "Looking…" : "Find Connected Tools", disabled: isBusy) {
                    Task { await model.discoverMcpServers() }
                }
                if !model.connectors.servers.isEmpty {
                    Menu {
                        ForEach(model.connectors.servers) { server in
                            Button("\(server.serverName) · \(server.appName)") {
                                Task {
                                    if let res = await model.inspectMcpServer(server),
                                       let firstAllowed = res.tools.first(where: { $0.safety != .blocked }) {
                                        selectedSourceId = "mcp:\(server.connectorId)|\(firstAllowed.name)"
                                    }
                                }
                            }
                        }
                    } label: {
                        Text(model.connectors.inspectingConnectorId != nil ? "Checking…" : "Load Tool ▾")
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(theme.foreground)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5.5)
                            .background(theme.elevated, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
                    }
                    #if os(macOS)
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    #endif
                    .disabled(isBusy)
                    .accessibilityLabel("Load what a connected tool can read")
                }
            }

            HStack(spacing: ShelfwakeSpacing.xs) {
                Picker("External source", selection: $selectedSourceId) {
                    Text("Obsidian Vault").tag("obsidian")
                    ForEach(model.connectors.remote.pullable) { service in
                        Text(service.label).tag("remote:\(service.rawValue)")
                    }
                    ForEach(mcpToolOptions) { opt in
                        Text("\(opt.server.serverName) · \(opt.tool.name)").tag(opt.id)
                    }
                }
                .labelsHidden()
                .disabled(isBusy)

                KuroPrimaryActionButton(
                    model.connectors.pulling ? "Loading…" : "Preview Tasks",
                    disabled: isBusy
                ) {
                    Task { await fetchItems() }
                }
            }

            if let mcp = selectedMcpOption {
                HStack(spacing: ShelfwakeSpacing.xs) {
                    let isVerified = mcp.tool.safety == .verifiedReadOnly
                    Text(isVerified ? "Read-only" : "Likely read-only")
                        .font(.system(size: 10.5, weight: .semibold))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(isVerified ? theme.successSoft : theme.warningSoft, in: Capsule())
                        .foregroundStyle(isVerified ? theme.success : theme.warning)
                    Text("Advanced options")
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                    TextField(
                        text: $argumentsJson,
                        prompt: Text("{}").foregroundStyle(theme.mutedForeground)
                    ) {
                        EmptyView()
                    }
                    .font(.system(size: 11.5, design: .monospaced))
                    .kuroModalInput(theme, fontSize: 11.5)
                    .disabled(isBusy)
                    .accessibilityLabel("Tool options as JSON")
                }
            }
        }
    }

    private var bucketControls: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Put Them In")
                .font(.system(size: 12, weight: .semibold))
            KuroSegmentedBar(
                options: ImportBucket.allCases.map { ($0, $0.rawValue) },
                selected: bucket,
                onSelect: { bucket = $0 }
            )
        }
    }

    private var draftsSection: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            if model.connectors.drafts.isEmpty {
                Text("Pick a source and click Preview Tasks to see open tasks before you import them.")
                    .font(.system(size: 12))
                    .foregroundStyle(theme.mutedForeground)
                    .padding(.vertical, ShelfwakeSpacing.sm)
            } else {
                HStack(spacing: ShelfwakeSpacing.xs) {
                    Text(KuroFormatters.countLabel(model.connectors.drafts.count, "item") + " fetched")
                        .font(.system(size: 12, weight: .semibold))
                    if let scan = model.connectors.lastObsidianScan, scan.truncated {
                        Text("Showed tasks from the \(scan.scannedFiles) most recent notes")
                            .font(.system(size: 11))
                            .foregroundStyle(theme.warning)
                    }
                    Spacer()
                    if model.connectors.drafts.count > 1 {
                        KuroSecondaryActionButton("Select New") {
                            selectedIds = Set(
                                model.connectors.drafts
                                    .filter { $0.status == .new || $0.status == .undone }
                                    .map(\.id)
                            )
                        }
                        KuroSecondaryActionButton("Clear") {
                            selectedIds = []
                        }
                    }
                }

                if hasDeletedDrafts {
                    Toggle("Allow reviving previously deleted items", isOn: $allowReviveTombstones)
                        .toggleStyle(.switch)
                        .font(.system(size: 11.5, weight: .medium))
                }

                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    ForEach(model.connectors.drafts) { draft in
                        draftRow(draft)
                    }
                }
            }
        }
    }

    private func draftRow(_ draft: ExternalPullDraft) -> some View {
        let isDeleted = draft.status == .userDeleted
        let isDimmed = draft.status == .active || isDeleted
        let isLockedDeleted = isDeleted && !allowReviveTombstones
        let checked = selectedIds.contains(draft.id) && !isLockedDeleted
        let plainTitle = KuroMarkdownParser.plainText(from: draft.textMd)

        return Button {
            guard !isLockedDeleted else { return }
            if checked {
                selectedIds.remove(draft.id)
            } else {
                selectedIds.insert(draft.id)
            }
        } label: {
            HStack(alignment: .top, spacing: ShelfwakeSpacing.xs) {
                Image(systemName: checked ? "checkmark.square.fill" : "square")
                    .font(.system(size: 15))
                    .foregroundStyle(checked ? theme.primary : theme.mutedForeground)
                    .padding(.top, 2)

                VStack(alignment: .leading, spacing: 3) {
                    KuroInlineMarkdownText(draft.textMd, fontSize: 13, onOpenURL: model.openSafeURL)
                        .foregroundStyle(isDimmed ? theme.mutedForeground : theme.foreground)

                    HStack(spacing: 6) {
                        if draft.status == .active {
                            Text("Linked")
                                .font(.system(size: 10.5, weight: .semibold))
                                .padding(.horizontal, 6)
                                .padding(.vertical, 1.5)
                                .background(theme.primarySoft, in: Capsule())
                                .foregroundStyle(theme.primary)
                            Text(activeLocationNote(draft))
                                .font(.system(size: 11))
                                .foregroundStyle(theme.mutedForeground)
                        } else if isDeleted {
                            Text("Previously Deleted")
                                .font(.system(size: 10.5, weight: .semibold))
                                .padding(.horizontal, 6)
                                .padding(.vertical, 1.5)
                                .background(theme.warningSoft, in: Capsule())
                                .foregroundStyle(theme.warning)
                        }
                        if let mins = draft.minutes, mins > 0 {
                            Text(KuroFormatters.formatMinutes(mins))
                                .font(.system(size: 11, design: .monospaced))
                                .monospacedDigit()
                                .foregroundStyle(theme.mutedForeground)
                        }
                        if let due = draft.dueDate, !due.isEmpty {
                            Text("Due \(due)")
                                .font(.system(size: 11))
                                .foregroundStyle(theme.mutedForeground)
                        }
                        if let detail = draft.detail, !detail.isEmpty {
                            Text(detail)
                                .font(.system(size: 11))
                                .foregroundStyle(theme.mutedForeground)
                                .lineLimit(1)
                        }
                        if let note = draft.noteName, !note.isEmpty {
                            Text("From \(note)")
                                .font(.system(size: 11))
                                .foregroundStyle(theme.mutedForeground)
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(ShelfwakeSpacing.xs)
            .background(isDimmed ? theme.cardSurface : theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.md)
                    .stroke(checked ? theme.primaryTintBorder : theme.border, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .disabled(isLockedDeleted)
        .accessibilityLabel(draftAccessibilityLabel(draft, plainTitle: plainTitle))
        .accessibilityAddTraits(checked ? .isSelected : [])
    }

    private func draftAccessibilityLabel(_ draft: ExternalPullDraft, plainTitle: String) -> String {
        var parts = [plainTitle]
        switch draft.status {
        case .active: parts.append("Linked, \(activeLocationNote(draft))")
        case .userDeleted: parts.append("Previously deleted")
        case .new, .undone: parts.append("New")
        }
        if let mins = draft.minutes, mins > 0 { parts.append(KuroFormatters.formatMinutes(mins)) }
        if let due = draft.dueDate, !due.isEmpty { parts.append("Due \(due)") }
        if let detail = draft.detail, !detail.isEmpty { parts.append(detail) }
        if let note = draft.noteName, !note.isEmpty { parts.append("From \(note)") }
        return parts.joined(separator: ", ")
    }

    private func activeLocationNote(_ draft: ExternalPullDraft) -> String {
        var parts: [String] = []
        if let ws = draft.linkedWeekStart, !ws.isEmpty {
            parts.append("Week \(ws)")
        } else {
            parts.append("Backlog")
        }
        if let day = draft.linkedDayKey {
            parts.append(day.shortLabel)
        }
        parts.append(draft.linkedDone ? "Done" : "Open")
        return parts.joined(separator: " · ")
    }

    private func syncSelectionFromDrafts(_ drafts: [ExternalPullDraft]) {
        selectedIds = Set(
            drafts
                .filter { $0.status == .new || $0.status == .undone }
                .map(\.id)
        )
    }

    private func fetchItems() async {
        allowReviveTombstones = false
        if let service = selectedRemote {
            await model.pullRemoteTasks(service)
        } else if let mcp = selectedMcpOption {
            let trimmed = argumentsJson.trimmingCharacters(in: .whitespacesAndNewlines)
            let args = trimmed.isEmpty ? "{}" : trimmed
            await model.pullMcpTool(server: mcp.server, toolName: mcp.tool.name, argumentsJson: args)
        } else {
            await model.scanObsidianDrafts()
        }
    }

    private func commitImport() async {
        let picked = selectedDrafts
        guard let first = picked.first, !model.weekStart.isEmpty else { return }
        let rawSlug = first.sourceKind == "obsidian" ? "obsidian" : first.sourceLabel.lowercased()
        let safeSlug = rawSlug.filter { $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" }
        let actor = "connector:\(safeSlug.isEmpty ? first.sourceKind : safeSlug)"
        let res = await model.importExternalDrafts(
            connectorId: first.connectorId,
            sourceKind: first.sourceKind,
            sourceLabel: first.sourceLabel,
            actor: actor,
            weekStart: model.weekStart,
            targetDay: bucket.targetDay,
            targetBacklog: bucket.targetBacklog,
            drafts: picked,
            allowReviveTombstones: allowReviveTombstones
        )
        if res != nil {
            model.clearConnectorDrafts()
            model.closeModal(.externalInbox)
        }
    }

    private func handleClose() {
        guard !model.connectors.importing else { return }
        if model.connectors.pulling || model.connectors.inspectingConnectorId != nil {
            model.cancelConnectorRun()
        }
        model.closeModal(.externalInbox)
    }
}
