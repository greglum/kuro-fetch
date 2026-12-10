import SwiftUI
import Shelfwake

public struct AskKuroSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    @State private var providers: [AiProviderStatus] = []
    @State private var provider = "codex"
    @State private var modelName = ""
    @State private var preset = "rebalance"
    @State private var promptText = ""
    @State private var detecting = true
    @State private var running = false
    @State private var applying = false
    @State private var errorMessage: String?
    @State private var proposal: PlanProposalView?
    @State private var proposalWeekStart: String?
    @State private var selectedIds: Set<String> = []
    @State private var userChangedProvider = false
    @State private var userTypedModel = false
    @State private var lastProgrammaticModel = ""
    @State private var activeTask: Task<Void, Never>?
    @State private var activeRunId: UUID?
    @State private var includeObsidian = false
    @State private var includeMcpDrafts = false
    @State private var scanningObsidian = false

    private static let presets: [(id: String, label: String)] = [
        ("rebalance", "Rebalance Week"),
        ("triage", "Review Unfinished Tasks"),
        ("backlog", "Pull Backlog"),
    ]

    public init(model: AppModel) {
        self.model = model
    }

    private var activeProvider: AiProviderStatus? {
        providers.first { $0.id == provider }
    }

    private func isUsableProvider(_ p: AiProviderStatus) -> Bool {
        p.ready || (p.installed && (p.id == "agy" || p.id == "grok"))
    }

    private func statusSuffix(_ p: AiProviderStatus) -> String {
        if p.ready { return "Ready" }
        if isUsableProvider(p) { return "Installed" }
        return "Setup needed"
    }

    private var anyReady: Bool {
        providers.contains { isUsableProvider($0) }
    }

    private var providerBlocked: Bool {
        detecting || (activeProvider.map { !isUsableProvider($0) } ?? false)
    }

    private var ollamaModels: [String] {
        provider == "ollama" ? (activeProvider?.models ?? []) : []
    }

    public var body: some View {
        KuroSheetContainer(
            title: "Ask Kuro",
            closeDisabled: applying,
            maxWidth: 640,
            contentSized: proposal == nil,
            onClose: handleClose
        ) {
            providerControls
            if !providers.isEmpty && !anyReady {
                noReadyBanner
            }
            presetRow
            AskKuroContextStrip(
                model: model,
                includeObsidian: $includeObsidian,
                includeMcpDrafts: $includeMcpDrafts,
                scanningObsidian: $scanningObsidian,
                disabled: running || applying
            )
            promptEditor
            if running {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .happy, width: 44)
                    Text("Asking \(KuroFormatters.formatActorLabel("ai:\(provider)")) for a weekly plan…")
                        .font(.system(size: 13))
                        .foregroundStyle(theme.mutedForeground)
                }
            }
            if let errorMessage {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .sorry, width: 48)
                    Text(errorMessage)
                        .font(.system(size: 13))
                        .foregroundStyle(theme.danger)
                }
                .padding(ShelfwakeSpacing.sm)
                .background(theme.dangerSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
            }
            if let proposal {
                AskKuroProposalView(proposal: proposal, selectedIds: $selectedIds, onOpenURL: model.openSafeURL)
            } else if !running && errorMessage == nil {
                Text("Select a preset or add instructions, then generate a previewable weekly plan before any task changes.")
                    .font(.system(size: 11.5))
                    .foregroundStyle(theme.mutedForeground)
            }
        } footer: {
            KuroSecondaryActionButton("Close", disabled: applying) {
                handleClose()
            }
            if let proposal, !proposal.mutations.isEmpty {
                KuroPrimaryActionButton(
                    applying ? "Applying…" : "Apply Selected (\(selectedIds.count))",
                    tint: theme.ai,
                    disabled: selectedIds.isEmpty || applying
                ) {
                    Task { await applySelected() }
                }
            }
        }
        .task {
            await initAndDetect()
        }
        .onChange(of: model.weekStart) { _, next in
            if running {
                model.store.cancelAiPlan()
                activeRunId = nil
                activeTask?.cancel()
                activeTask = nil
                running = false
            }
            if let proposalWeekStart, proposalWeekStart != next {
                proposal = nil
                self.proposalWeekStart = nil
                selectedIds = []
                errorMessage = nil
            }
        }
        .onDisappear {
            if running {
                model.store.cancelAiPlan()
            }
            activeRunId = nil
            activeTask?.cancel()
        }
    }

    private var providerControls: some View {
        HStack(spacing: ShelfwakeSpacing.sm) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Provider")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
                Picker("Provider", selection: $provider) {
                    if providers.isEmpty {
                        Text("Checking…").tag(provider)
                    } else {
                        ForEach(providers) { status in
                            Text("\(status.label) (\(statusSuffix(status)))")
                                .tag(status.id)
                        }
                    }
                }
                .labelsHidden()
                .disabled(running)
                .onChange(of: provider) { _, next in
                    guard !detecting else { return }
                    userChangedProvider = true
                    userTypedModel = false
                    setProgrammaticModel(defaultModel(for: next, list: providers))
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            VStack(alignment: .leading, spacing: 4) {
                Text("Model")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
                if !ollamaModels.isEmpty {
                    Picker("Model", selection: $modelName) {
                        ForEach(ollamaModels, id: \.self) { m in
                            Text(m).tag(m)
                        }
                    }
                    .labelsHidden()
                    .disabled(running)
                } else {
                    TextField(
                        text: $modelName,
                        prompt: Text("Provider default").foregroundStyle(theme.mutedForeground)
                    ) {
                        EmptyView()
                    }
                    .kuroModalInput(theme)
                    .disabled(running)
                    .onChange(of: modelName) { _, next in
                        if next != lastProgrammaticModel {
                            userTypedModel = true
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var noReadyBanner: some View {
        HStack {
            Text("No ready AI provider detected.")
                .font(.system(size: 12, weight: .medium))
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(theme.dangerSoft, in: Capsule())
                .foregroundStyle(theme.danger)
            Spacer()
            Button("Open Settings") {
                handleClose()
                model.openModal(.settings)
            }
            .buttonStyle(.bordered)
        }
    }

    private var presetRow: some View {
        HStack(spacing: ShelfwakeSpacing.xs) {
            ForEach(Self.presets, id: \.id) { item in
                let isSelected = preset == item.id
                Button {
                    startRun(chosenPreset: item.id)
                } label: {
                    Text(item.label)
                        .font(.system(size: 12, weight: isSelected ? .semibold : .medium))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(isSelected ? theme.aiSoft : theme.muted, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
                        .foregroundStyle(isSelected ? theme.ai : theme.foreground)
                        .overlay(
                            RoundedRectangle(cornerRadius: ShelfwakeRadius.md)
                                .stroke(isSelected ? theme.ai : theme.border, lineWidth: 1)
                        )
                }
                .buttonStyle(.plain)
                .disabled(running || applying || providerBlocked || scanningObsidian || model.connectors.pulling)
            }
        }
    }

    private var promptEditor: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Planning instructions (sends current week context, meetings, backlog & notes)")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)
            ZStack(alignment: .topLeading) {
                if promptText.isEmpty {
                    Text("Optional extra instructions. Presets already include structured planning rules for your week.")
                        .font(.system(size: 13))
                        .foregroundStyle(theme.mutedForeground)
                        .padding(.horizontal, 11)
                        .padding(.vertical, 9)
                        .allowsHitTesting(false)
                }
                TextEditor(text: $promptText)
                    .font(.system(size: 13))
                    .foregroundStyle(theme.foreground)
                    .frame(minHeight: 72, maxHeight: 110)
                    .padding(6)
                    .scrollContentBackground(.hidden)
            }
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.md)
                    .stroke(theme.border, lineWidth: 1)
            )
            .disabled(running)
            HStack {
                Spacer()
                if running {
                    KuroSecondaryActionButton("Cancel") {
                        cancelRun()
                    }
                } else {
                    KuroPrimaryActionButton(
                        "Generate Plan",
                        tint: theme.ai,
                        disabled: applying || providerBlocked || scanningObsidian || model.connectors.pulling
                    ) {
                        let clean = promptText.trimmingCharacters(in: .whitespacesAndNewlines)
                        let nextPreset = clean.isEmpty ? (preset == "custom" ? "rebalance" : preset) : "custom"
                        startRun(chosenPreset: nextPreset)
                    }
                }
            }
        }
    }

    private func setProgrammaticModel(_ value: String) {
        lastProgrammaticModel = value
        modelName = value
    }

    private func defaultModel(for targetProvider: String, list: [AiProviderStatus]) -> String {
        let settingsProvider = model.week?.settings.aiProvider
        let settingsModel = model.week?.settings.aiModel
        if targetProvider == "ollama" {
            let models = list.first { $0.id == "ollama" }?.models ?? []
            if settingsProvider == "ollama", let settingsModel, models.contains(settingsModel) {
                return settingsModel
            }
            return models.first ?? ""
        }
        return settingsProvider == targetProvider ? (settingsModel ?? "") : ""
    }

    private func initAndDetect() async {
        detecting = true
        errorMessage = nil
        proposal = nil
        selectedIds = []
        let initProv = model.week?.settings.aiProvider ?? "codex"
        provider = initProv
        setProgrammaticModel(defaultModel(for: initProv, list: []))
        do {
            let list = try await model.store.detectAiProviders(ollamaUrl: model.week?.settings.aiOllamaUrl)
            providers = list
            if !userChangedProvider {
                let settingsProv = model.week?.settings.aiProvider
                let chosen: String
                if list.contains(where: { $0.id == provider && isUsableProvider($0) }) {
                    chosen = provider
                } else if let settingsProv, list.contains(where: { $0.id == settingsProv && isUsableProvider($0) }) {
                    chosen = settingsProv
                } else {
                    chosen = list.first(where: { isUsableProvider($0) })?.id ?? settingsProv ?? list.first?.id ?? "codex"
                }
                provider = chosen
                if !userTypedModel {
                    setProgrammaticModel(defaultModel(for: chosen, list: list))
                }
            } else if provider == "ollama" && !userTypedModel {
                setProgrammaticModel(defaultModel(for: "ollama", list: list))
            }
        } catch {
            // Keep fallback selection.
        }
        detecting = false
    }

    private func cancelRun() {
        activeRunId = nil
        activeTask?.cancel()
        model.store.cancelAiPlan()
        running = false
    }

    private func handleClose() {
        guard !applying else { return }
        if running { cancelRun() }
        model.closeModal(.ask)
    }

    private func startRun(chosenPreset: String) {
        guard !model.weekStart.isEmpty, !running, !applying, !providerBlocked, !scanningObsidian, !model.connectors.pulling else { return }
        preset = chosenPreset
        let runId = UUID()
        activeRunId = runId
        running = true
        errorMessage = nil
        proposal = nil
        proposalWeekStart = nil
        let targetWeek = model.weekStart
        let chosenProvider = provider
        let rawModel = modelName.trimmingCharacters(in: .whitespacesAndNewlines)
        let prompt = promptText.trimmingCharacters(in: .whitespacesAndNewlines)
        let externalContext = AskKuroContextStrip.buildSnippets(
            connectors: model.connectors,
            includeObsidian: includeObsidian,
            includeMcpDrafts: includeMcpDrafts
        )
        activeTask?.cancel()
        activeTask = Task {
            defer {
                if activeRunId == runId {
                    running = false
                }
            }
            do {
                let result: PlanProposalView
                if externalContext.isEmpty {
                    result = try await model.store.runAiPlan(
                        weekStart: targetWeek,
                        provider: chosenProvider,
                        model: rawModel,
                        preset: chosenPreset,
                        userPrompt: prompt
                    )
                } else {
                    result = try await model.store.runAiPlanWithContext(
                        weekStart: targetWeek,
                        provider: chosenProvider,
                        model: rawModel,
                        preset: chosenPreset,
                        userPrompt: prompt,
                        externalContext: externalContext
                    )
                }
                guard !Task.isCancelled, activeRunId == runId, model.weekStart == targetWeek else { return }
                proposal = result
                proposalWeekStart = targetWeek
                selectedIds = Set(result.mutations.map(\.id))
            } catch {
                guard !Task.isCancelled, activeRunId == runId else { return }
                if case KuroStoreError.cancelled = error { return }
                errorMessage = error.localizedDescription
            }
        }
    }

    private func applySelected() async {
        guard let proposal, let targetWeek = proposalWeekStart, targetWeek == model.weekStart, !targetWeek.isEmpty, !applying else {
            if proposal != nil, proposalWeekStart != model.weekStart {
                errorMessage = "Displayed week changed. Generate a new plan for the current week."
                self.proposal = nil
                self.proposalWeekStart = nil
                self.selectedIds = []
            }
            return
        }
        let picked = proposal.mutations.filter { selectedIds.contains($0.id) }
        guard !picked.isEmpty else { return }
        applying = true
        defer { applying = false }
        let label: String
        switch preset {
        case "rebalance": label = "AI: Rebalance week"
        case "triage": label = "AI: Triage carry-ins"
        case "backlog": label = "AI: Pull backlog"
        default: label = "AI: Custom plan"
        }
        do {
            let res = try await model.store.applyAiPlan(
                weekStart: targetWeek,
                provider: proposal.provider,
                label: label,
                mutations: picked
            )
            self.proposal = nil
            self.proposalWeekStart = nil
            self.selectedIds = []
            try await model.refresh(targetStart: targetWeek)
            let skipped = res.skipped > 0 ? " (\(res.skipped) skipped due to newer edits)" : ""
            model.closeModal(.ask)
            model.showNotice("Applied \(res.applied) update(s) via \(KuroFormatters.formatActorLabel("ai:\(proposal.provider)"))\(skipped)")
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
