import SwiftUI
import Shelfwake

public struct SettingsAiSection: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel
    public let settings: KuroSettings

    private static let defaultOllamaURL = "http://127.0.0.1:11434"

    @State private var providers: [AiProviderStatus] = []
    @State private var loading = false
    @State private var loadSeq = 0
    @State private var modelInput = ""
    @State private var ollamaInput = SettingsAiSection.defaultOllamaURL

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
        providersBlock
            .onAppear {
                modelInput = settings.aiModel ?? ""
                ollamaInput = settings.aiOllamaUrl ?? Self.defaultOllamaURL
            }
            .task(id: settings.aiOllamaUrl) {
                ollamaInput = settings.aiOllamaUrl ?? Self.defaultOllamaURL
                await loadAi()
            }
            .onChange(of: settings.aiModel) { _, next in
                modelInput = next ?? ""
            }
    }

    private var providersBlock: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            HStack {
                Text("Ask Kuro (Built-in AI Planner)")
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                KuroSecondaryActionButton(loading ? "Checking…" : "Refresh", disabled: loading) {
                    Task { await loadAi() }
                }
            }

            Text("Ask Kuro needs an AI app installed on your Mac (Claude Code, Codex, Antigravity, or Grok Build) or Ollama for offline local AI. A chat-only subscription in a web browser is not enough on its own. Every change shows a preview before saving.")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)

            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xxs) {
                ForEach(providers) { p in
                    let isSelected = activeProvider == p.id
                    let badge = statusBadge(for: p)
                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: ShelfwakeSpacing.xs) {
                            Text(p.label)
                                .font(.system(size: 12.5, weight: .semibold))
                                .foregroundStyle(theme.foreground)

                            Text(badge.label)
                                .font(.system(size: 11, weight: .medium))
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background(badge.bg, in: Capsule())
                                .foregroundStyle(badge.fg)

                            Spacer(minLength: 0)

                            Button {
                                let next = isSelected ? "" : p.id
                                let nextModel = next == "ollama" ? (ollamaModels.first ?? "") : ""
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
                            .accessibilityLabel(isSelected ? "\(p.label), selected as default" : "Use \(p.label)")
                        }
                        Text(providerDetailText(for: p))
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

            HStack(alignment: .bottom, spacing: ShelfwakeSpacing.xs) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Specific model (optional)")
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                    if activeProvider == "ollama" && !ollamaModels.isEmpty {
                        let fallback = ollamaModels.first ?? ""
                        let currentTag = settings.aiModel.flatMap { ollamaModels.contains($0) ? $0 : nil } ?? fallback
                        Picker("Specific model", selection: Binding(
                            get: { currentTag },
                            set: { next in Task { await model.updateSettings(UpdateSettingsPatch(aiModel: next)) } }
                        )) {
                            ForEach(ollamaModels, id: \.self) { m in Text(m).tag(m) }
                        }
                        .labelsHidden()
                        .accessibilityLabel("Specific model")
                    } else {
                        HStack(spacing: ShelfwakeSpacing.xxs) {
                            TextField(
                                text: $modelInput,
                                prompt: Text("Use app default").foregroundStyle(theme.mutedForeground)
                            ) {
                                EmptyView()
                            }
                            .kuroModalInput(theme)
                            .onSubmit { commitModel() }
                            .accessibilityLabel("Specific model")
                            KuroSecondaryActionButton("Save") { commitModel() }
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                VStack(alignment: .leading, spacing: 3) {
                    Text("Local Ollama address (this Mac only)")
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                    HStack(spacing: ShelfwakeSpacing.xxs) {
                        TextField(
                            text: $ollamaInput,
                            prompt: Text(Self.defaultOllamaURL).foregroundStyle(theme.mutedForeground)
                        ) {
                            EmptyView()
                        }
                        .kuroModalInput(theme)
                        .onSubmit { commitOllamaUrl() }
                        .accessibilityLabel("Local Ollama address")
                        KuroSecondaryActionButton("Save") { commitOllamaUrl() }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    private func statusBadge(for status: AiProviderStatus) -> (label: String, fg: Color, bg: Color) {
        if status.ready {
            return ("Ready", theme.success, theme.successSoft)
        }
        if status.installed && (status.id == "agy" || status.id == "grok") {
            return ("Installed", theme.accent, theme.accent.opacity(theme.isDark ? 0.22 : 0.13))
        }
        if status.id == "ollama" && status.installed {
            return ("Download a model", theme.warning, theme.warningSoft)
        }
        if status.installed {
            return ("Sign in", theme.mutedForeground, theme.muted)
        }
        return ("Not installed", theme.mutedForeground, theme.muted)
    }

    private func providerDetailText(for status: AiProviderStatus) -> String {
        let prefix = status.version.map { "\($0) · " } ?? ""
        if status.ready {
            let cleaned = status.detail.replacingOccurrences(of: "CLI login", with: "your account")
            return "\(prefix)\(cleaned)"
        }
        if status.installed && (status.id == "agy" || status.id == "grok") {
            return "\(prefix)Installed on this Mac. Uses your existing \(status.label) sign-in."
        }
        if status.installed {
            switch status.id {
            case "claude":
                return "\(prefix)Installed, but not signed in yet. Open Terminal and run: claude auth login"
            case "codex":
                return "\(prefix)Installed, but not signed in yet. Open Terminal and run: codex login"
            case "ollama":
                return "\(prefix)Ollama is running, but no local model is downloaded yet."
            default:
                return "\(prefix)\(status.detail)"
            }
        }
        switch status.id {
        case "claude":
            return "Not installed on this Mac. Requires the Claude Code app (a claude.ai browser plan alone is not enough)."
        case "codex":
            return "Not installed on this Mac. Requires the Codex app."
        case "agy":
            return "Not installed on this Mac. Requires the Antigravity app."
        case "ollama":
            return "Not running on this Mac. Open Ollama to use offline local AI."
        default:
            return "Not installed on this Mac."
        }
    }

    private func loadAi() async {
        loadSeq += 1
        let seq = loadSeq
        loading = true
        do {
            let detected = try await model.store.detectAiProviders(ollamaUrl: settings.aiOllamaUrl)
            guard !Task.isCancelled, seq == loadSeq else { return }
            providers = detected
            loading = false
        } catch {
            guard !Task.isCancelled, !(error is CancellationError), seq == loadSeq else { return }
            loading = false
            model.showNotice(error.localizedDescription)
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
