import SwiftUI
import Shelfwake

public struct SettingsAiSection: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel
    public let settings: KuroSettings

    private static let defaultOllamaURL = "http://127.0.0.1:11434"

    @State private var providers: [AiProviderStatus] = []
    @State private var mcpInfo: McpConnectInfo?
    @State private var loading = false
    @State private var copiedId: String?
    @State private var modelInput = ""
    @State private var ollamaInput = SettingsAiSection.defaultOllamaURL
    @State private var copyTask: Task<Void, Never>?

    public init(model: AppModel, settings: KuroSettings) {
        self.model = model
        self.settings = settings
    }

    private var activeProvider: String {
        settings.aiProvider ?? ""
    }

    private var ollamaModels: [String] {
        providers.first { $0.id == "ollama" }?.models ?? []
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.md) {
            providersBlock
            if let mcpInfo {
                mcpBlock(mcpInfo)
            }
        }
        .task {
            modelInput = settings.aiModel ?? ""
            ollamaInput = settings.aiOllamaUrl ?? Self.defaultOllamaURL
            await loadAi()
        }
        .onChange(of: settings.aiModel) { _, next in
            modelInput = next ?? ""
        }
        .onChange(of: settings.aiOllamaUrl) { _, next in
            ollamaInput = next ?? Self.defaultOllamaURL
        }
        .onDisappear {
            copyTask?.cancel()
        }
    }

    private var providersBlock: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            HStack {
                Text("AI Providers (Ask Kuro)")
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                KuroSecondaryActionButton(loading ? "Checking…" : "Refresh", disabled: loading) {
                    Task { await loadAi() }
                }
            }

            Text("Connects directly to your unmodified local CLIs (claude, codex, agy, grok) using their own logins, or local Ollama. Proposals always preview before saving.")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)

            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xxs) {
                ForEach(providers) { p in
                    let isSelected = activeProvider == p.id
                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: ShelfwakeSpacing.xs) {
                            Text(p.label)
                                .font(.system(size: 12.5, weight: .semibold))
                                .foregroundStyle(theme.foreground)

                            Text(p.ready ? "Ready" : (p.installed ? "Sign in" : "Missing"))
                                .font(.system(size: 11, weight: .medium))
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background(p.ready ? theme.successSoft : theme.muted, in: Capsule())
                                .foregroundStyle(p.ready ? theme.success : theme.mutedForeground)

                            Spacer(minLength: 0)

                            Button {
                                let next = isSelected ? "" : p.id
                                let nextModel = next == "ollama" ? (ollamaModels.first ?? "") : ""
                                modelInput = nextModel
                                Task { await model.updateSettings(UpdateSettingsPatch(aiProvider: next, aiModel: nextModel)) }
                            } label: {
                                Text(isSelected ? "Default" : "Use")
                                    .font(.system(size: 11, weight: isSelected ? .semibold : .medium))
                                    .padding(.horizontal, 9)
                                    .padding(.vertical, 3)
                                    .background(isSelected ? theme.primarySoft : theme.elevated, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
                                    .foregroundStyle(isSelected ? theme.primary : theme.mutedForeground)
                                    .overlay(
                                        RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                                            .stroke(isSelected ? theme.primaryTintBorder : theme.border, lineWidth: 1)
                                    )
                            }
                            .buttonStyle(.plain)
                        }
                        Text("\(p.version.map { "\($0) · " } ?? "")\(p.detail)")
                            .font(.system(size: 11))
                            .foregroundStyle(theme.mutedForeground)
                    }
                    .padding(ShelfwakeSpacing.xs)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                            .stroke(isSelected ? theme.primaryTintBorder : theme.border, lineWidth: 1)
                    )
                }
            }

            HStack(spacing: ShelfwakeSpacing.xs) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Model override (optional)")
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                    if activeProvider == "ollama" && !ollamaModels.isEmpty {
                        Picker("Model override", selection: Binding(
                            get: { settings.aiModel ?? ollamaModels.first ?? "" },
                            set: { next in Task { await model.updateSettings(UpdateSettingsPatch(aiModel: next)) } }
                        )) {
                            ForEach(ollamaModels, id: \.self) { m in Text(m).tag(m) }
                        }
                        .labelsHidden()
                    } else {
                        TextField(
                            text: $modelInput,
                            prompt: Text("CLI default model").foregroundStyle(theme.mutedForeground)
                        ) {
                            EmptyView()
                        }
                        .kuroModalInput(theme)
                        .onSubmit { commitModel() }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                VStack(alignment: .leading, spacing: 3) {
                    Text("Local Ollama URL (loopback only)")
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                    TextField(
                        text: $ollamaInput,
                        prompt: Text(Self.defaultOllamaURL).foregroundStyle(theme.mutedForeground)
                    ) {
                        EmptyView()
                    }
                    .kuroModalInput(theme)
                    .onSubmit { commitOllamaUrl() }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    private func mcpBlock(_ info: McpConnectInfo) -> some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            Text("Connect External CLIs via MCP")
                .font(.system(size: 12, weight: .semibold))
            Text("Register kuro-fetch-mcp with your CLI so external terminal sessions read and update your live week with violet AI attribution and full Undo history.")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)

            if info.translocated {
                Text("App is running from a temporary translocated folder. Move Kuro Fetch to Applications before registering this path.")
                    .font(.system(size: 11))
                    .padding(ShelfwakeSpacing.xs)
                    .background(theme.warningSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .foregroundStyle(theme.warning)
            }

            Text("Binary: \(info.mcpBinPath)\(info.mcpBinExists ? "" : " (build kuro-fetch-mcp first)")")
                .font(.system(size: 11, design: .monospaced))
                .foregroundStyle(theme.mutedForeground)
                .textSelection(.enabled)

            ForEach(info.clients) { client in
                commandCard(id: client.id, title: client.label, code: client.command, label: "\(client.label) MCP command")
            }
            commandCard(id: "desktop-json", title: "Claude Desktop JSON", code: info.desktopConfigJson, label: "Claude Desktop JSON")

            Text("Planning Prompt Recipes")
                .font(.system(size: 12, weight: .semibold))
                .padding(.top, 4)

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
        }
    }

    private func commandCard(id: String, title: String, code: String, label: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(title)
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                KuroSecondaryActionButton(copiedId == id ? "Copied" : "Copy") {
                    copy(id: id, value: code, label: label)
                }
            }
            Text(code)
                .font(.system(size: 11, design: .monospaced))
                .foregroundStyle(theme.mutedForeground)
                .textSelection(.enabled)
        }
        .padding(ShelfwakeSpacing.xs)
        .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
    }

    private func loadAi() async {
        loading = true
        defer { loading = false }
        do {
            async let provReq = model.store.detectAiProviders(ollamaUrl: settings.aiOllamaUrl)
            async let mcpReq = model.store.getMcpConnectInfo()
            let (prov, mcp) = try await (provReq, mcpReq)
            providers = prov
            mcpInfo = mcp
        } catch {
            model.showNotice(error.localizedDescription)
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

    private func commitModel() {
        let clean = modelInput.trimmingCharacters(in: .whitespacesAndNewlines)
        if clean != (settings.aiModel ?? "") {
            Task { await model.updateSettings(UpdateSettingsPatch(aiModel: clean)) }
        }
    }

    private func commitOllamaUrl() {
        let clean = ollamaInput.trimmingCharacters(in: .whitespacesAndNewlines)
        let target = clean == Self.defaultOllamaURL ? "" : clean
        if target != (settings.aiOllamaUrl ?? "") {
            Task { await model.updateSettings(UpdateSettingsPatch(aiOllamaUrl: target)) }
        }
    }
}
