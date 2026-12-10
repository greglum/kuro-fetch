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
                Text("AI Providers (Ask Kuro)")
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                KuroSecondaryActionButton(loading ? "Checking…" : "Refresh", disabled: loading) {
                    Task { await loadAi() }
                }
            }

            Text("Connects directly to your unmodified local CLIs (claude, codex, agy, grok) using their own logins, or loopback Ollama. Proposals always preview before saving.")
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

            HStack(alignment: .bottom, spacing: ShelfwakeSpacing.xs) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Model override (optional)")
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                    if activeProvider == "ollama" && !ollamaModels.isEmpty {
                        let fallback = ollamaModels.first ?? ""
                        let currentTag = settings.aiModel.flatMap { ollamaModels.contains($0) ? $0 : nil } ?? fallback
                        Picker("Model override", selection: Binding(
                            get: { currentTag },
                            set: { next in Task { await model.updateSettings(UpdateSettingsPatch(aiModel: next)) } }
                        )) {
                            ForEach(ollamaModels, id: \.self) { m in Text(m).tag(m) }
                        }
                        .labelsHidden()
                    } else {
                        HStack(spacing: ShelfwakeSpacing.xxs) {
                            TextField(
                                text: $modelInput,
                                prompt: Text("CLI default model").foregroundStyle(theme.mutedForeground)
                            ) {
                                EmptyView()
                            }
                            .kuroModalInput(theme)
                            .onSubmit { commitModel() }
                            KuroSecondaryActionButton("Save") { commitModel() }
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                VStack(alignment: .leading, spacing: 3) {
                    Text("Local Ollama URL (loopback only)")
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
            return ("CLI found", theme.accent, theme.accent.opacity(theme.isDark ? 0.22 : 0.13))
        }
        if status.id == "ollama" && status.installed {
            return ("Pull model", theme.warning, theme.warningSoft)
        }
        if status.installed {
            return ("Sign in", theme.mutedForeground, theme.muted)
        }
        return ("Missing", theme.mutedForeground, theme.muted)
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
