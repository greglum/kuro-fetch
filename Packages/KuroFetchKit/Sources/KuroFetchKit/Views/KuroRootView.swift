import SwiftUI
import Shelfwake

public struct KuroRootView: View {
    @Environment(\.colorScheme) private var systemColorScheme
    @Environment(\.colorSchemeContrast) private var systemContrast
    public let model: AppModel

    public init(model: AppModel) {
        self.model = model
    }

    private var theme: KuroTheme {
        model.resolvedTheme(colorScheme: systemColorScheme, contrast: systemContrast)
    }

    private enum PresentedSheet: Identifiable {
        case modal(KuroModalKind)
        case help

        var id: String {
            switch self {
            case .modal(let kind): return kind.rawValue
            case .help: return "help"
            }
        }
    }

    private var presentedSheet: PresentedSheet? {
        if let modal = model.activeModal { return .modal(modal) }
        if model.showHelpSheet { return .help }
        return nil
    }

    public var body: some View {
        let activeTheme = theme
        Group {
            if model.launchConfig.harnessMode {
                ZStack {
                    shellView
                    if let sheet = presentedSheet {
                        Color.black.opacity(0.32)
                            .ignoresSafeArea()
                        sheetView(sheet)
                            .clipShape(RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
                            .overlay(
                                RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous)
                                    .stroke(activeTheme.border, lineWidth: 1)
                            )
                            .shadow(color: .black.opacity(0.24), radius: 24, y: 10)
                            .padding(ShelfwakeSpacing.xl)
                    }
                }
            } else {
                shellView
                    .sheet(
                        item: Binding(
                            get: { presentedSheet },
                            set: { next in
                                switch next {
                                case .modal(let kind):
                                    model.showHelpSheet = false
                                    model.activeModal = kind
                                case .help:
                                    model.activeModal = nil
                                    model.showHelpSheet = true
                                case nil:
                                    model.activeModal = nil
                                    model.showHelpSheet = false
                                }
                            }
                        )
                    ) { sheet in
                        sheetView(sheet)
                            .shelfwakeSurface(model.effectiveSurface.shelfwakeFallback)
                            .preferredColorScheme(model.preferredColorScheme)
                            .environment(\.kuroTheme, activeTheme)
                            .environment(model.pupCoordinator)
                    }
            }
        }
        .shelfwakeSurface(model.effectiveSurface.shelfwakeFallback)
        .preferredColorScheme(model.preferredColorScheme)
        .environment(\.kuroTheme, activeTheme)
        .environment(model.pupCoordinator)
        .onChange(of: model.activeModal) { _, next in
            if next != nil && model.showHelpSheet {
                model.showHelpSheet = false
            }
        }
        .task {
            if !model.isBooted {
                await model.boot()
            }
            if model.week != nil {
                model.reportPaintIfNeeded()
            }
        }
        .onChange(of: model.week != nil) { _, loaded in
            if loaded {
                model.reportPaintIfNeeded()
            }
        }
    }

    private var shellView: some View {
        shellContent
            .overlay {
                KuroCelebrationOverlay(
                    event: model.activeCelebration,
                    harnessMode: model.launchConfig.harnessMode,
                    onFinished: { id in model.clearCelebration(id: id) }
                )
            }
    }

    private var shellContent: some View {
        KuroShellView(model: model) {
            switch model.activeView {
            case .today:
                TodayView(model: model)
            case .week:
                WeekGridView(model: model)
            case .review:
                ReviewView(model: model)
            case .workback:
                WorkbackView(model: model)
            case .backlog:
                BacklogView(model: model)
            case .archive:
                ArchiveView(model: model)
            }
        }
    }

    @ViewBuilder
    private func sheetView(_ sheet: PresentedSheet) -> some View {
        switch sheet {
        case .modal(let modal):
            modalView(modal)
        case .help:
            HelpSheet(model: model)
        }
    }

    @ViewBuilder
    private func modalView(_ modal: KuroModalKind) -> some View {
        switch modal {
        case .capture:
            QuickCaptureSheet(model: model)
        case .ask:
            AskKuroSheet(model: model)
        case .externalInbox:
            ExternalInboxSheet(model: model)
        case .search:
            SearchPaletteSheet(model: model)
        case .activity:
            ActivitySheet(model: model)
        case .goals:
            GoalsSheet(model: model)
        case .routines:
            RoutinesSheet(model: model)
        case .settings:
            SettingsSheet(model: model)
        case .prepMeetings:
            PrepMeetingsSheet(model: model)
        }
    }
}
