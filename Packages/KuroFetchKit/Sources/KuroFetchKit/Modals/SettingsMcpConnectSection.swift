import SwiftUI
import Shelfwake

public struct SettingsMcpConnectSection: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel
    public let settings: KuroSettings
    public let standalone: Bool

    @State private var providers: [AiProviderStatus] = []
    @State private var mcpInfo: McpConnectInfo?
    @State private var copiedId: String?
    @State private var copyTask: Task<Void, Never>?
    @State private var probeResult: McpProbeResult?
    @State private var probing = false
    @State private var lastMcpWrite: ActivityEntry?
    @State private var showDesktopJson = false
    @State private var showRecipes = false

    public init(model: AppModel, settings: KuroSettings, standalone: Bool = true) {
        self.model = model
        self.settings = settings
        self.standalone = standalone
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            if standalone && !providers.isEmpty {
                providerSummaryStrip
            }

            HStack(spacing: ShelfwakeSpacing.xs) {
                Text("Connect your AI app")
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                KuroSecondaryActionButton(probing ? "Testing…" : "Test Connection", disabled: probing) {
                    Task { await runProbe() }
                }
            }

            let setupDisabled = mcpInfo.map { $0.clients.isEmpty && $0.desktopConfigJson.isEmpty } ?? false
            if !setupDisabled {
                Text("Let a desktop AI app on your Mac (such as Claude Desktop, Claude Code, or Codex) view and update your week directly, with full Undo. Browser-only chat subscriptions cannot connect to apps on your Mac.")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
                Text("Copy a command below and run it once in Terminal, or open Claude Desktop setup to paste into its config file.")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
            }

            if let probeResult {
                HStack(spacing: ShelfwakeSpacing.xs) {
                    Text(probeResult.ok ? "Connected (\(probeResult.toolCount) actions)" : "Test failed")
                        .font(.system(size: 11, weight: .semibold))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(probeResult.ok ? theme.successSoft : theme.dangerSoft, in: Capsule())
                        .foregroundStyle(probeResult.ok ? theme.success : theme.danger)
                    Text(probeResult.detail)
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                }
            }

            lastMcpWriteBanner

            if let info = mcpInfo {
                if info.translocated {
                    Text("Move Kuro Fetch into your Applications folder before connecting an AI app.")
                        .font(.system(size: 11))
                        .padding(ShelfwakeSpacing.xs)
                        .background(theme.warningSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                        .foregroundStyle(theme.warning)
                }

                if info.clients.isEmpty && info.desktopConfigJson.isEmpty {
                    Text("Connecting an AI app is turned off while using a temporary or in-memory database.")
                        .font(.system(size: 11))
                        .padding(ShelfwakeSpacing.xs)
                        .background(theme.warningSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                        .foregroundStyle(theme.warning)
                }

                ForEach(info.clients) { client in
                    commandCard(
                        id: client.id,
                        title: client.label,
                        note: client.note,
                        code: client.command,
                        label: "\(client.label) setup command"
                    )
                }

                if !info.desktopConfigJson.isEmpty {
                    HStack(spacing: ShelfwakeSpacing.sm) {
                        DisclosureGroup("Claude Desktop setup (config file)", isExpanded: $showDesktopJson) {
                            VStack(alignment: .leading, spacing: 4) {
                                Text("In Claude Desktop, open Settings > Developer > Edit Config, paste this block, then restart Claude Desktop.")
                                    .font(.system(size: 11))
                                    .foregroundStyle(theme.mutedForeground)
                                commandCard(
                                    id: "desktop-json",
                                    title: "claude_desktop_config.json",
                                    note: nil,
                                    code: info.desktopConfigJson,
                                    label: "Claude Desktop setup"
                                )
                            }
                            .padding(.top, 4)
                        }
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(theme.foreground)
                    }
                }

                DisclosureGroup("Example prompts to try", isExpanded: $showRecipes) {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: ShelfwakeSpacing.xs) {
                            ForEach(info.promptRecipes) { recipe in
                                let id = "recipe-\(recipe.id)"
                                KuroSecondaryActionButton(copiedId == id ? "Copied" : "Copy: \(recipe.title)") {
                                    copy(id: id, value: recipe.prompt, label: recipe.title)
                                }
                            }
                        }
                    }
                    .padding(.top, 4)
                }
                .font(.system(size: 11.5, weight: .medium))
                .foregroundStyle(theme.foreground)
            }
        }
        .task {
            await loadData()
            await loadLastMcpWrite()
        }
        .onChange(of: model.uiRevision) { _, _ in
            Task { await loadLastMcpWrite() }
        }
        .onDisappear {
            copyTask?.cancel()
        }
    }

    private var providerSummaryStrip: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: ShelfwakeSpacing.xxs) {
                ForEach(providers) { p in
                    let isReady = p.ready
                    let isFound = p.installed && (p.id == "agy" || p.id == "grok")
                    let fg = isReady ? theme.success : (isFound ? theme.accent : theme.mutedForeground)
                    let bg = isReady ? theme.successSoft : (isFound ? theme.accent.opacity(theme.isDark ? 0.20 : 0.12) : theme.muted)
                    let tag = isReady ? "Ready" : (isFound ? "Installed" : "Not installed")
                    HStack(spacing: 4) {
                        Text(p.label)
                            .font(.system(size: 10.5, weight: .semibold))
                            .foregroundStyle(theme.foreground)
                        Text(tag)
                            .font(.system(size: 10, weight: .medium))
                            .foregroundStyle(fg)
                    }
                    .padding(.horizontal, 7)
                    .padding(.vertical, 3)
                    .background(bg, in: Capsule())
                }
            }
        }
    }

    private var lastMcpWriteBanner: some View {
        HStack(spacing: ShelfwakeSpacing.xs) {
            Text("Last change from an AI app:")
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(theme.mutedForeground)
            if let entry = lastMcpWrite {
                Text(KuroFormatters.formatActorLabel(entry.actor))
                    .font(.system(size: 10.5, weight: .semibold))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 1.5)
                    .background(theme.aiSoft, in: Capsule())
                    .foregroundStyle(theme.ai)
                Text("\(entry.label) · \(KuroFormatters.formatActivityTime(entry.createdAt))")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.foreground)
                    .lineLimit(1)
                    .truncationMode(.tail)
            } else {
                Text("No AI app changes yet")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, ShelfwakeSpacing.xs)
        .padding(.vertical, 5)
        .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
    }

    private func commandCard(
        id: String,
        title: String,
        note: String?,
        code: String,
        label: String
    ) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: ShelfwakeSpacing.xs) {
                Text(title)
                    .font(.system(size: 11.5, weight: .semibold))
                Spacer(minLength: 4)
                KuroSecondaryActionButton(copiedId == id ? "Copied" : "Copy") {
                    copy(id: id, value: code, label: label)
                }
                .accessibilityLabel(copiedId == id ? "Copied \(label)" : "Copy \(label)")
            }
            Text(code)
                .font(.system(size: 10.5, design: .monospaced))
                .foregroundStyle(theme.mutedForeground)
                .lineLimit(1)
                .truncationMode(.middle)
                .textSelection(.enabled)
        }
        .help(note ?? title)
        .padding(.horizontal, ShelfwakeSpacing.xs)
        .padding(.vertical, 5)
        .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
    }

    private func loadData() async {
        do {
            async let mcpReq = model.store.getMcpConnectInfo()
            if standalone {
                async let provReq = model.store.detectAiProviders(ollamaUrl: settings.aiOllamaUrl)
                let (prov, mcp) = try await (provReq, mcpReq)
                providers = prov
                mcpInfo = mcp
            } else {
                mcpInfo = try await mcpReq
            }
        } catch {
            model.showNotice(error.localizedDescription)
        }
    }

    private func runProbe() async {
        guard !probing else { return }
        probing = true
        defer { probing = false }
        do {
            let res = try await model.store.probeMcpServer()
            probeResult = res
            model.showNotice(res.ok ? res.detail : "Connection test failed: \(res.detail)")
        } catch {
            let fallback = McpProbeResult(ok: false, binaryPath: mcpInfo?.mcpBinPath ?? "", toolCount: 0, detail: error.localizedDescription)
            probeResult = fallback
            model.showNotice(error.localizedDescription)
        }
    }

    private func loadLastMcpWrite() async {
        if let hit = try? await model.store.listActivityFiltered(limit: 1, actorFilter: "mcp", sinceSeq: nil) {
            lastMcpWrite = hit.first
        }
    }

    private func copy(id: String, value: String, label: String) {
        KuroClipboard.copy(value)
        copiedId = id
        model.showNotice("Copied \(label)")
        copyTask?.cancel()
        copyTask = Task {
            try? await Task.sleep(for: .seconds(1.8))
            guard !Task.isCancelled else { return }
            if copiedId == id { copiedId = nil }
        }
    }
}
