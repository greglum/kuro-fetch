import SwiftUI
import Shelfwake

public struct SettingsConnectorsSection: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel
    public let settings: KuroSettings

    @State private var hasDiscovered = false
    @State private var expandedServers: Set<String> = []
    @State private var detailServers: Set<String> = []

    public init(model: AppModel, settings: KuroSettings) {
        self.model = model
        self.settings = settings
    }

    private var obsidianPath: String {
        (settings.obsidianDir ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
            localSourcesSection
            Divider().overlay(theme.border)
            #if DEBUG
            SettingsRemoteConnectorsSection(model: model)
            Divider().overlay(theme.border)
            #endif
            mcpServersSection
        }
    }

    private var localSourcesSection: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            Text("On This Mac")
                .font(.system(size: 12, weight: .semibold))

            HStack(spacing: ShelfwakeSpacing.xs) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Mac Calendar")
                        .font(.system(size: 12, weight: .semibold))
                    Text(eventKitSummary)
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                }
                Spacer(minLength: 8)
                Text(settings.calendarAutoSync ? "Auto" : "Manual")
                    .font(.system(size: 10.5, weight: .semibold))
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(settings.calendarAutoSync ? theme.primarySoft : theme.muted, in: Capsule())
                    .foregroundStyle(settings.calendarAutoSync ? theme.primary : theme.mutedForeground)
            }
            .padding(ShelfwakeSpacing.xs)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))

            HStack(spacing: ShelfwakeSpacing.xs) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Obsidian Vault")
                        .font(.system(size: 12, weight: .semibold))
                    if obsidianPath.isEmpty {
                        Text("Choose your vault in Settings > General.")
                            .font(.system(size: 11))
                            .foregroundStyle(theme.mutedForeground)
                    } else {
                        Text(ObsidianVaultAccessStatus.displayName(for: obsidianPath))
                            .font(.system(size: 11))
                            .foregroundStyle(theme.mutedForeground)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                }
                Spacer(minLength: 8)
                KuroSecondaryActionButton("Import Tasks…") {
                    model.connectors.activeConnectorId = ""
                    model.connectors.activeToolName = ""
                    model.openModal(.externalInbox)
                }
            }
            .padding(ShelfwakeSpacing.xs)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
        }
    }

    private var mcpServersSection: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            HStack(spacing: ShelfwakeSpacing.xs) {
                Text("Add-ons from other apps")
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                KuroSecondaryActionButton(
                    model.connectors.discovering ? "Looking…" : "Find Connected Tools",
                    disabled: model.connectors.discovering
                ) {
                    Task {
                        hasDiscovered = true
                        await model.discoverMcpServers()
                    }
                }
            }

            Text("Finds add-ons you already set up in other apps. Kuro Fetch only reads from them, never changes anything, and your saved keys stay with the tool.")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)

            if let err = model.connectors.lastError, !err.isEmpty {
                Text(err)
                    .font(.system(size: 11))
                    .padding(ShelfwakeSpacing.xs)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(theme.dangerSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .foregroundStyle(theme.danger)
            }

            if model.connectors.servers.isEmpty {
                Text(
                    hasDiscovered
                        ? "No connected tools found yet. If you use Claude Code, Claude Desktop, Cursor, Gemini or Codex with add-ons (MCP servers), they will show up here."
                        : "Click Find Connected Tools to look for add-ons you use in Claude Code, Claude Desktop, Cursor, Gemini or Codex."
                )
                .font(.system(size: 11.5))
                .foregroundStyle(theme.mutedForeground)
                .padding(.vertical, 4)
            } else {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    ForEach(model.connectors.servers) { server in
                        serverRow(server)
                    }
                }
            }
        }
    }

    private func serverRow(_ server: DiscoveredMcpServer) -> some View {
        let isInspecting = model.connectors.inspectingConnectorId == server.connectorId
        let tools = model.connectors.toolsByConnectorId[server.connectorId]
        let isExpanded = expandedServers.contains(server.connectorId)
        let showsDetails = detailServers.contains(server.connectorId)

        return VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .center, spacing: ShelfwakeSpacing.xs) {
                Text(server.serverName)
                    .font(.system(size: 12.5, weight: .semibold))
                Text("from \(server.appName)")
                    .font(.system(size: 10.5, weight: .medium))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(theme.muted, in: Capsule())
                    .foregroundStyle(theme.mutedForeground)
                if server.hasSecretEnv {
                    Text("Uses a saved key")
                        .font(.system(size: 10.5, weight: .semibold))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(theme.warningSoft, in: Capsule())
                        .foregroundStyle(theme.warning)
                }
                Spacer(minLength: 4)
                KuroSecondaryActionButton(
                    isInspecting ? "Checking…" : "See What It Can Read",
                    disabled: isInspecting || model.connectors.pulling || model.connectors.remote.connecting != nil
                ) {
                    Task {
                        let res = await model.inspectMcpServer(server)
                        if res != nil {
                            expandedServers.insert(server.connectorId)
                        }
                    }
                }
            }

            Button {
                if showsDetails {
                    detailServers.remove(server.connectorId)
                } else {
                    detailServers.insert(server.connectorId)
                }
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: showsDetails ? "chevron.down" : "chevron.right")
                        .font(.system(size: 10, weight: .semibold))
                    Text("Technical details")
                        .font(.system(size: 11, weight: .medium))
                }
                .foregroundStyle(theme.mutedForeground)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(showsDetails ? "Hide" : "Show") technical details for \(server.serverName)")

            if showsDetails {
                Text(server.commandDisplay)
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(theme.mutedForeground)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .textSelection(.enabled)
            }

            if showsDetails && !server.envKeyNames.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        Text("Settings it uses:")
                            .font(.system(size: 10.5))
                            .foregroundStyle(theme.mutedForeground)
                        ForEach(server.envKeyNames, id: \.self) { key in
                            Text(key)
                                .font(.system(size: 10, design: .monospaced))
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(theme.muted, in: Capsule())
                                .foregroundStyle(theme.foreground)
                        }
                    }
                }
            }

            if let tools {
                Button {
                    if isExpanded {
                        expandedServers.remove(server.connectorId)
                    } else {
                        expandedServers.insert(server.connectorId)
                    }
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                            .font(.system(size: 10, weight: .semibold))
                        Text(KuroFormatters.countLabel(tools.count, "action") + " found")
                            .font(.system(size: 11, weight: .medium))
                    }
                    .foregroundStyle(theme.mutedForeground)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("\(isExpanded ? "Collapse" : "Expand") actions for \(server.serverName)")

                if isExpanded {
                    VStack(alignment: .leading, spacing: 4) {
                        if tools.isEmpty {
                            Text("This tool offers nothing to read.")
                                .font(.system(size: 11))
                                .foregroundStyle(theme.mutedForeground)
                        } else {
                            ForEach(tools) { tool in
                                toolRow(server: server, tool: tool)
                            }
                        }
                    }
                    .padding(.top, 2)
                }
            }
        }
        .padding(ShelfwakeSpacing.xs)
        .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
    }

    private func toolRow(server: DiscoveredMcpServer, tool: McpToolSummary) -> some View {
        let badge = safetyBadge(for: tool.safety)
        let isBlocked = tool.safety == .blocked
        return HStack(alignment: .center, spacing: ShelfwakeSpacing.xs) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(tool.name)
                        .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                        .foregroundStyle(isBlocked ? theme.mutedForeground : theme.foreground)
                    Text(badge.label)
                        .font(.system(size: 10, weight: .semibold))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1.5)
                        .background(badge.bg, in: Capsule())
                        .foregroundStyle(badge.fg)
                }
                if !tool.description.isEmpty {
                    Text(tool.description)
                        .font(.system(size: 10.5))
                        .foregroundStyle(theme.mutedForeground)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 4)
            if !isBlocked {
                KuroSecondaryActionButton("Open in Inbox") {
                    model.connectors.activeConnectorId = server.connectorId
                    model.connectors.activeToolName = tool.name
                    model.openModal(.externalInbox)
                }
            }
        }
        .padding(.horizontal, ShelfwakeSpacing.xs)
        .padding(.vertical, 5)
        .background(isBlocked ? theme.muted : theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.xs))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.xs).stroke(theme.border, lineWidth: 1))
    }

    private var eventKitSummary: String {
        if let err = model.calendarLastError, !err.isEmpty {
            return err
        }
        if let synced = model.calendarLastSyncedAt {
            return "Last synced \(synced.formatted(date: .omitted, time: .shortened))"
        }
        return settings.calendarAutoSync
            ? "Foreground auto-sync enabled (configured in General)"
            : "Set up in Settings > General"
    }

    private func safetyBadge(for safety: McpToolSafety) -> (label: String, fg: Color, bg: Color) {
        switch safety {
        case .verifiedReadOnly:
            return ("Read-only", theme.success, theme.successSoft)
        case .readHeuristic:
            return ("Likely read-only", theme.warning, theme.warningSoft)
        case .blocked:
            return ("Can change data", theme.danger, theme.dangerSoft)
        }
    }
}
