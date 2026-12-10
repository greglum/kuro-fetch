import SwiftUI
import Shelfwake

public struct AskKuroContextStrip: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel
    @Binding public var includeObsidian: Bool
    @Binding public var includeMcpDrafts: Bool
    @Binding public var scanningObsidian: Bool
    public let disabled: Bool

    public init(
        model: AppModel,
        includeObsidian: Binding<Bool>,
        includeMcpDrafts: Binding<Bool>,
        scanningObsidian: Binding<Bool>,
        disabled: Bool
    ) {
        self.model = model
        self._includeObsidian = includeObsidian
        self._includeMcpDrafts = includeMcpDrafts
        self._scanningObsidian = scanningObsidian
        self.disabled = disabled
    }

    private var obsidianCount: Int {
        Self.obsidianDrafts(from: model.connectors).count
    }

    private var mcpCount: Int {
        Self.mcpDrafts(from: model.connectors).count
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    Text("Context:")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(theme.mutedForeground)

                    Text("Week ✓")
                        .font(.system(size: 11, weight: .semibold))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3.5)
                        .background(theme.primarySoft, in: Capsule())
                        .foregroundStyle(theme.primary)
                        .overlay(Capsule().stroke(theme.primaryTintBorder, lineWidth: 1))

                    chipButton(
                        title: scanningObsidian
                            ? "Obsidian…"
                            : (obsidianCount > 0 ? "Obsidian Open Tasks (\(obsidianCount))" : "Obsidian Open Tasks"),
                        active: includeObsidian,
                        accessibility: "Include Obsidian open tasks in Ask Kuro context"
                    ) {
                        toggleObsidian()
                    }

                    chipButton(
                        title: mcpCount > 0 ? "MCP Drafts (\(mcpCount))" : "MCP Drafts",
                        active: includeMcpDrafts,
                        accessibility: "Include pulled MCP drafts in Ask Kuro context"
                    ) {
                        includeMcpDrafts.toggle()
                    }
                }
            }

            if includeMcpDrafts && mcpCount == 0 {
                Text("Nothing imported yet. Open Import Tasks… in Tools to preview tasks from Obsidian or a connected tool.")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
            }
        }
    }

    private func chipButton(
        title: String,
        active: Bool,
        accessibility: String,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 4) {
                Image(systemName: active ? "checkmark.circle.fill" : "circle")
                    .font(.system(size: 10.5))
                Text(title)
                    .font(.system(size: 11, weight: active ? .semibold : .medium))
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 3.5)
            .background(active ? theme.aiSoft : theme.muted, in: Capsule())
            .foregroundStyle(active ? theme.ai : theme.foreground)
            .overlay(
                Capsule()
                    .stroke(active ? theme.aiBorder : theme.border, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .disabled(disabled || scanningObsidian)
        .accessibilityLabel(accessibility)
        .accessibilityAddTraits(active ? .isSelected : [])
    }

    private func toggleObsidian() {
        if includeObsidian {
            includeObsidian = false
            return
        }
        includeObsidian = true
        guard model.connectors.lastObsidianScan == nil,
              Self.obsidianDrafts(from: model.connectors).isEmpty else {
            return
        }
        scanningObsidian = true
        Task {
            let res = await model.scanObsidianDrafts()
            scanningObsidian = false
            if res == nil {
                includeObsidian = false
            }
        }
    }

    public static func obsidianDrafts(from connectors: ConnectorState) -> [ExternalPullDraft] {
        let raw = connectors.lastObsidianScan?.drafts
            ?? connectors.drafts.filter { $0.sourceKind == "obsidian" }
        return raw.filter { $0.status != .userDeleted }
    }

    public static func mcpDrafts(from connectors: ConnectorState) -> [ExternalPullDraft] {
        let raw = connectors.lastMcpPull?.drafts
            ?? connectors.drafts.filter { $0.sourceKind == "mcp" }
        return raw.filter { $0.status != .userDeleted }
    }

    public static func buildSnippets(
        connectors: ConnectorState,
        includeObsidian: Bool,
        includeMcpDrafts: Bool
    ) -> [ExternalContextSnippet] {
        let obs = includeObsidian ? obsidianDrafts(from: connectors) : []
        let mcp = includeMcpDrafts ? mcpDrafts(from: connectors) : []
        let selected: [ExternalPullDraft]
        if !obs.isEmpty && !mcp.isEmpty {
            let obsCap = min(obs.count, max(6, 12 - mcp.count))
            let mcpCap = min(mcp.count, 12 - obsCap)
            selected = Array(obs.prefix(obsCap)) + Array(mcp.prefix(mcpCap))
        } else {
            selected = Array((obs + mcp).prefix(12))
        }
        return selected.map { draft in
            let title = String(KuroMarkdownParser.plainText(from: draft.textMd).prefix(120))
            var parts = [draft.textMd]
            if let mins = draft.minutes, mins > 0 {
                parts.append("Estimate: \(KuroFormatters.formatMinutes(mins))")
            }
            if let due = draft.dueDate, !due.isEmpty {
                parts.append("Due: \(due)")
            }
            if draft.status == .active, let day = draft.linkedDayKey {
                parts.append("Linked: \(day.shortLabel)")
            }
            let body = String(parts.joined(separator: " | ").prefix(900))
            return ExternalContextSnippet(sourceLabel: draft.sourceLabel, title: title, body: body)
        }
    }
}
