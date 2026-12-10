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

    public var body: some View {
        let activeTheme = theme
        Group {
            if model.launchConfig.harnessMode {
                ZStack {
                    shellView
                    if let modal = model.activeModal {
                        Color.black.opacity(0.32)
                            .ignoresSafeArea()
                        modalView(modal)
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
                            get: { model.activeModal },
                            set: { model.activeModal = $0 }
                        )
                    ) { modal in
                        modalView(modal)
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
