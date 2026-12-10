import Shelfwake
import SwiftUI

private let shellViewItems: [(view: KuroAppView, label: String, subtitle: String?, shortcut: String?)] = [
    (.today, "Today", nil, "⌘1"),
    (.week, "This Week", nil, "⌘2"),
    (.review, "Review", nil, nil),
    (.workback, "Workback", "Plan from a deadline", nil),
    (.backlog, "Backlog", nil, nil),
    (.archive, "Archive", nil, nil),
]

public struct KuroShellView<Content: View>: View {
    @Environment(\.kuroTheme) private var theme
    @Environment(\.colorScheme) private var systemColorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public let model: AppModel
    private let content: Content

    @State private var drawerOpen = false
    @State private var dropTargetView: KuroAppView?

    public init(model: AppModel, @ViewBuilder content: () -> Content) {
        self.model = model
        self.content = content()
    }

    private var isDarkActive: Bool {
        let setting = model.effectiveThemeSetting
        return setting == "dark" || (setting == "system" && systemColorScheme == .dark)
    }

    private var activeViewLabel: String {
        shellViewItems.first(where: { $0.view == model.activeView })?.label ?? "Kuro Fetch"
    }

    public var body: some View {
        GeometryReader { geo in
            let isWide = geo.size.width > 760
            ZStack(alignment: .leading) {
                if isWide {
                    HStack(spacing: 0) {
                        sidebarContent(availableSize: geo.size, isDrawer: false)
                            .frame(width: theme.sidebarWidth)
                        Rectangle().fill(theme.border).frame(width: 1)
                        mainPane
                    }
                } else {
                    VStack(spacing: 0) {
                        compactHeader
                        Rectangle().fill(theme.border).frame(height: 1)
                        mainPane
                    }
                    if drawerOpen {
                        Color.black.opacity(0.32)
                            .ignoresSafeArea()
                            .onTapGesture { drawerOpen = false }
                        sidebarContent(availableSize: geo.size, isDrawer: true)
                            .frame(width: min(264, max(216, geo.size.width * 0.78)))
                            .background(theme.panel)
                            .overlay(alignment: .trailing) { Rectangle().fill(theme.border).frame(width: 1) }
                            .shadow(color: Color.black.opacity(0.18), radius: 14, x: 4, y: 0)
                            .transition(.move(edge: .leading))
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(theme.background)
            .animation(ShelfwakeMotion.calm(reduceMotion: reduceMotion), value: drawerOpen)
            .onChange(of: isWide) { _, wide in
                if wide && drawerOpen { drawerOpen = false }
            }
        }
        .environment(model.pupCoordinator)
    }

    private var compactHeader: some View {
        HStack(spacing: 10) {
            Button { drawerOpen.toggle() } label: {
                Image(systemName: "line.3.horizontal")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(theme.foreground)
                    .frame(width: 32, height: 32)
                    .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Open navigation menu")

            KuroFetchLogoView(size: 24)
            VStack(alignment: .leading, spacing: 0) {
                Text("Kuro Fetch")
                    .font(.system(size: 14, weight: .bold, design: .rounded))
                    .foregroundStyle(theme.foreground)
                Text(activeViewLabel)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(theme.mutedForeground)
            }

            Spacer(minLength: 8)

            Button { model.openModal(.capture) } label: {
                Image(systemName: "plus")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(theme.primaryForeground)
                    .frame(width: 30, height: 30)
                    .background(theme.primary, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Quick Capture")

            Button { model.openModal(.ask) } label: {
                Image(systemName: "sparkles")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(theme.ai)
                    .frame(width: 30, height: 30)
                    .background(theme.aiSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.aiBorder, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Ask Kuro")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(theme.panel)
    }

    private func sidebarContent(availableSize: CGSize, isDrawer: Bool) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 9) {
                KuroFetchLogoView(size: 24)
                Text("Kuro Fetch")
                    .font(.system(size: 15, weight: .bold, design: .rounded))
                    .foregroundStyle(theme.foreground)
                Spacer(minLength: 0)
                if isDrawer {
                    Button { drawerOpen = false } label: {
                        Image(systemName: "xmark")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(theme.mutedForeground)
                            .frame(width: 26, height: 26)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Close navigation menu")
                }
            }
            .padding(.horizontal, 8)

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    VStack(alignment: .leading, spacing: 4) {
                        sectionHeader("Views")
                        ForEach(shellViewItems, id: \.view) { viewRow(item: $0) }
                    }
                    VStack(alignment: .leading, spacing: 4) {
                        sectionHeader("Tools")
                        toolRow(title: "Quick Capture", shortcut: "⇧⌘N") { openTool(.capture) }
                        askKuroRow
                        toolRow(title: "Pull External…") { openTool(.externalInbox) }
                        toolRow(title: "Search", shortcut: "⌘K") { openTool(.search) }
                        activityRow
                        toolRow(title: "Goals", count: Int64(model.week?.goals.count ?? 0)) { openTool(.goals) }
                        toolRow(title: "Routines", count: model.routinesCount) { openTool(.routines) }
                        toolRow(title: "Help", shortcut: "⌘?") {
                            drawerOpen = false
                            model.openHelp()
                        }
                    }
                }
            }

            Spacer(minLength: 0)

            VStack(spacing: 0) {
                if availableSize.width > 760 {
                    KuroSidebarPeekView(availableSize: availableSize)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
                Rectangle().fill(theme.border).frame(height: 1).padding(.bottom, 10)
                sidebarFooter
            }
        }
        .padding(.horizontal, 10)
        .padding(.top, 14)
        .padding(.bottom, 12)
        .frame(maxHeight: .infinity)
        .background(theme.panel)
    }

    private var sidebarFooter: some View {
        HStack(spacing: 6) {
            Button { openTool(.settings) } label: {
                HStack {
                    Text("Settings")
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(theme.mutedForeground)
                    Spacer(minLength: 4)
                    Text("⌘,")
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(theme.mutedForeground)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(theme.muted, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.xs))
                        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.xs).stroke(theme.border, lineWidth: 1))
                }
                .padding(.horizontal, 9)
                .padding(.vertical, 6)
                .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)

            Button {
                Task { await model.toggleTheme(systemColorScheme: systemColorScheme) }
            } label: {
                Text(isDarkActive ? "Light" : "Dark")
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(theme.mutedForeground)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isDarkActive ? "Switch to light theme" : "Switch to dark theme")
        }
    }

    private func sectionHeader(_ title: String) -> some View {
        Text(title)
            .font(.system(size: 11.5, weight: .semibold))
            .foregroundStyle(theme.mutedForeground)
            .padding(.horizontal, 8)
            .padding(.bottom, 2)
    }

    private func viewRow(item: (view: KuroAppView, label: String, subtitle: String?, shortcut: String?)) -> some View {
        let isActive = model.activeView == item.view
        return Button {
            drawerOpen = false
            Task { await model.selectView(item.view) }
        } label: {
            HStack(spacing: 8) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(item.label)
                        .font(.system(size: 13, weight: isActive ? .semibold : .regular))
                        .foregroundStyle(isActive ? theme.foreground : theme.mutedForeground)
                    if let subtitle = item.subtitle {
                        Text(subtitle)
                            .font(.system(size: 10.5))
                            .foregroundStyle(theme.mutedForeground)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                if item.view == .backlog {
                    Text("\(model.iceboxCount)")
                        .font(.system(size: 11, weight: isActive ? .semibold : .regular, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(isActive ? theme.primary : theme.mutedForeground)
                        .padding(.horizontal, isActive ? 6 : 0)
                        .padding(.vertical, isActive ? 1 : 0)
                        .background(isActive ? theme.primarySoft : Color.clear, in: Capsule())
                } else if let shortcut = item.shortcut {
                    Text(shortcut)
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                }
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(isActive ? theme.cardSurface : Color.clear, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(isActive ? theme.border : .clear, lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(item.subtitle.map { "\(item.label), \($0)" } ?? item.label)
        .kuroDropHighlight(dropTargetView == item.view, theme: theme)
        .kuroBlockDropTarget(enabled: KuroDropRouting.sidebarAcceptsDrops(item.view)) { targeted in
            if targeted {
                dropTargetView = item.view
            } else if dropTargetView == item.view {
                dropTargetView = nil
            }
        } perform: { payload in
            dropTargetView = nil
            guard let (request, toast) = KuroDropRouting.sidebar(item.view, payload: payload, model: model) else { return false }
            Task { await model.placeBlock(request, successToast: toast) }
            return true
        }
    }

    private func toolRow(title: String, shortcut: String? = nil, count: Int64? = nil, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Text(title).font(.system(size: 13)).foregroundStyle(theme.mutedForeground)
                Spacer(minLength: 4)
                if let count {
                    Text("\(count)")
                        .font(.system(size: 11, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(theme.mutedForeground)
                } else if let shortcut {
                    Text(shortcut).font(.system(size: 11)).foregroundStyle(theme.mutedForeground)
                }
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private var activityRow: some View {
        Button { openTool(.activity) } label: {
            HStack(spacing: 8) {
                Text("Activity").font(.system(size: 13)).foregroundStyle(theme.mutedForeground)
                Spacer(minLength: 4)
                if model.unseenAiActivityCount > 0 {
                    Text("\(model.unseenAiActivityCount)")
                        .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
                        .monospacedDigit()
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1)
                        .foregroundStyle(theme.ai)
                        .background(theme.aiSoft, in: Capsule())
                        .overlay(Capsule().stroke(theme.aiBorder, lineWidth: 1))
                        .accessibilityLabel("\(model.unseenAiActivityCount) unseen AI updates")
                } else {
                    Text("⇧⌘H").font(.system(size: 11)).foregroundStyle(theme.mutedForeground)
                }
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private var askKuroRow: some View {
        Button { openTool(.ask) } label: {
            HStack(spacing: 8) {
                Text("Ask Kuro").font(.system(size: 13, weight: .semibold)).foregroundStyle(theme.ai)
                Spacer(minLength: 4)
                Text("⇧⌘A").font(.system(size: 11)).foregroundStyle(theme.ai)
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(theme.aiSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.aiBorder, lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private var mainPane: some View {
        ZStack(alignment: .top) {
            Group {
                if let err = model.loadError, model.week == nil {
                    errorState(message: err)
                } else if model.week == nil {
                    loadingState
                } else {
                    content
                        .onAppear { model.reportPaintIfNeeded() }
                        .onChange(of: model.week?.id) { _, _ in model.reportPaintIfNeeded() }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            if let notice = model.notice {
                noticeBanner(notice)
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(theme.background)
        .onKeyPress(.escape) {
            guard model.selectionMode || !model.selectedBlockIds.isEmpty else {
                return .ignored
            }
            model.clearSelection()
            return .handled
        }
    }

    private func noticeBanner(_ message: String) -> some View {
        HStack(spacing: 10) {
            Text(message)
                .font(.system(size: 12.5))
                .foregroundStyle(theme.foreground)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button { model.notice = nil } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(theme.mutedForeground)
                    .frame(width: 20, height: 20)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Dismiss notice")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.md).stroke(theme.input, lineWidth: 1))
        .shadow(color: Color.black.opacity(0.12), radius: 8, y: 2)
    }

    private var loadingState: some View {
        VStack(spacing: 12) {
            KuroPupView(mood: .happy, width: 44)
            Text("Loading week…").font(.system(size: 13.5)).foregroundStyle(theme.mutedForeground)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(24)
    }

    private func errorState(message: String) -> some View {
        VStack(spacing: 14) {
            KuroPupView(mood: .sorry, width: 56)
            Text(message)
                .font(.system(size: 13.5))
                .foregroundStyle(theme.foreground)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 420)
            Button("Retry") { Task { await model.boot() } }
                .buttonStyle(.borderedProminent)
                .tint(theme.primary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(24)
    }

    private func openTool(_ modal: KuroModalKind) {
        drawerOpen = false
        model.openModal(modal)
    }
}
