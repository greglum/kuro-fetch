import Shelfwake
import SwiftUI

public struct WeekGridView: View {
    @Environment(\.kuroTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public let model: AppModel

    @State private var intentionDraft = ""
    @State private var originalIntention = ""
    @State private var hasEditedIntention = false
    @State private var availableWidth: CGFloat = 1020
    @State private var nav = WeekGridKeyboardNav()
    @FocusState private var intentionFocused: Bool

    public init(model: AppModel) {
        self.model = model
    }

    private var weekdayColumnCount: Int {
        if availableWidth >= 960 { return 5 }
        if availableWidth >= 620 { return 3 }
        if availableWidth >= 460 { return 2 }
        return 1
    }

    private var weekdayGridColumns: [GridItem] {
        Array(
            repeating: GridItem(.flexible(minimum: 0), spacing: theme.gridGap, alignment: .top),
            count: weekdayColumnCount
        )
    }

    private var outerPadding: CGFloat {
        availableWidth < 760 ? 14 : 22
    }

    public var body: some View {
        ScrollViewReader { proxy in
            scrollContent
                .task(id: model.highlightedBlockId) { await scrollTo(model.highlightedBlockId, proxy: proxy, anchor: .center) }
                .onChange(of: nav.focusedBlockId) { _, id in
                    guard let id else { return }
                    withAnimation(reduceMotion ? nil : .easeOut(duration: 0.15)) { proxy.scrollTo(id) }
                }
        }
        .environment(nav)
        .focusable()
        .focusEffectDisabled()
        .onKeyPress(phases: .down) { handleKeyPress($0) }
        .onChange(of: model.uiRevision) { _, _ in
            nav.draggingBlockId = nil
            if let week = model.week { nav.clearIfMissing(in: week) }
        }
        .onDisappear { nav.draggingBlockId = nil }
    }

    private var scrollContent: some View {
        ScrollView {
            if let week = model.week {
                VStack(alignment: .leading, spacing: 16) {
                    headerSection(week: week)
                    rolloverBanner

                    if model.isViewingCurrentWeek && FirstRunEmptyStateView.isFreshEmpty(week: week, model: model) {
                        FirstRunEmptyStateView(model: model)
                    } else {
                        LazyVGrid(columns: weekdayGridColumns, spacing: theme.gridGap) {
                            ForEach(DayKey.weekdays) { dayKey in
                                dayCard(week: week, dayKey: dayKey)
                            }
                        }

                        shelfSection(week: week)
                    }
                }
                .padding(outerPadding)
                .padding(.bottom, (model.selectionMode || !model.selectedBlockIds.isEmpty) ? 56 : 0)
            }
        }
        .background(theme.background)
        .overlay(alignment: .bottom) {
            if model.selectionMode || !model.selectedBlockIds.isEmpty {
                BulkSelectionBar(model: model, includeBacklogAction: true, schedulingInBacklog: false)
                    .padding(.horizontal, outerPadding)
                    .padding(.bottom, 12)
            }
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { availableWidth = $0 }
        .onAppear {
            let text = model.week?.intention ?? ""
            originalIntention = text
            intentionDraft = text
            hasEditedIntention = false
        }
        .onChange(of: model.week?.id) { _, _ in
            let text = model.week?.intention ?? ""
            originalIntention = text
            intentionDraft = text
            hasEditedIntention = false
        }
        .onChange(of: model.week?.intention) { _, updated in
            if !intentionFocused {
                let text = updated ?? ""
                originalIntention = text
                intentionDraft = text
                hasEditedIntention = false
            }
        }
    }

    @ViewBuilder
    private func shelfSection(week: WeekView) -> some View {
        let innerWidth = max(200, availableWidth - outerPadding * 2)
        if availableWidth >= 700 {
            let notesWidth = floor((innerWidth - theme.gridGap) * 7.0 / 12.0)
            HStack(alignment: .top, spacing: theme.gridGap) {
                dayCard(week: week, dayKey: .notes)
                    .frame(width: notesWidth)
                dayCard(week: week, dayKey: .weekend)
                    .frame(maxWidth: .infinity)
            }
        } else {
            VStack(spacing: theme.gridGap) {
                dayCard(week: week, dayKey: .notes)
                dayCard(week: week, dayKey: .weekend)
            }
        }
    }

    private func dayCard(week: WeekView, dayKey: DayKey) -> some View {
        let info = dayDateInfo(weekStart: week.startDate, dayKey: dayKey)
        return DayCardView(
            model: model,
            bucket: week.bucket(for: dayKey),
            weekStart: week.startDate,
            dateLabel: info.label,
            isToday: info.isToday,
            dayCapacityMinutes: KuroFormatters.saturatingMultiply(week.settings.dayHours, 60),
            goals: week.goals,
            onMoveBlock: { id, targetDay, beforeBlockId in
                guard let moved = week.days.lazy.flatMap(\.blocks).first(where: { $0.id == id }) else { return }
                Task {
                    await model.placeBlock(PlaceBlockRequest(
                        blockId: id,
                        expectedWeekId: moved.weekId,
                        expectedDayKey: moved.dayKey,
                        targetWeekStart: week.startDate,
                        targetDay: targetDay,
                        beforeBlockId: beforeBlockId
                    ))
                }
            }
        )
    }

    private func headerSection(week: WeekView) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .bottom, spacing: 16) {
                    titleAndIntention(week: week)
                    Spacer(minLength: 12)
                    capacityStrip(week: week, alignTrailing: true)
                }

                VStack(alignment: .leading, spacing: 10) {
                    titleAndIntention(week: week)
                    capacityStrip(week: week, alignTrailing: false)
                }
            }

            WeekGridToolbar(model: model)
        }
    }

    private func titleAndIntention(week: WeekView) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Week of \(WeekDateHelpers.formatMonthDayRange(startIso: week.startDate))")
                .font(.system(size: availableWidth < 760 ? 24 : 30, weight: .bold, design: .rounded))
                .foregroundStyle(theme.foreground)

            TextField("Set the main objective for this week…", text: $intentionDraft, axis: .vertical)
                .textFieldStyle(.plain)
                .font(.system(size: 14, weight: .medium))
                .foregroundStyle(theme.foreground)
                .lineLimit(1...4)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .frame(maxWidth: 620, alignment: .leading)
                .background(
                    intentionFocused ? theme.elevated : theme.elevated.opacity(0.6),
                    in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                        .stroke(intentionFocused ? theme.ring : theme.border, lineWidth: intentionFocused ? 1.5 : 1)
                )
                .focused($intentionFocused)
                .onChange(of: intentionDraft) { _, updated in
                    if intentionFocused && updated != originalIntention {
                        hasEditedIntention = true
                    }
                }
                .onSubmit {
                    commitIntention(week: week)
                    intentionFocused = false
                }
                .onChange(of: intentionFocused) { _, focused in
                    if focused {
                        originalIntention = week.intention
                        if !hasEditedIntention {
                            intentionDraft = week.intention
                        }
                    } else {
                        commitIntention(week: week)
                    }
                }
                .accessibilityLabel("Week objective")
        }
    }

    private func capacityStrip(week: WeekView, alignTrailing: Bool) -> some View {
        let weekdayBlocks = DayKey.weekdays.flatMap { week.bucket(for: $0).blocks }
        let meetingMins = KuroFormatters.totalEventMinutes(in: weekdayBlocks)
        let taskMins = max(0, KuroFormatters.saturatingSubtract(week.totalPlannedMinutes, meetingMins))
        let overloaded = week.totalPlannedMinutes > week.weekCapacityMinutes

        return VStack(alignment: alignTrailing ? .trailing : .leading, spacing: 6) {
            HStack(spacing: 10) {
                HStack(spacing: 4) {
                    Text("\(week.totalOpen) open · \(week.totalDone) done")
                        .foregroundStyle(theme.mutedForeground)
                    if week.totalPlannedMinutes > 0 {
                        Text("· \(KuroFormatters.formatMinutes(week.totalPlannedMinutes)) / \(KuroFormatters.formatMinutes(week.weekCapacityMinutes))")
                            .fontWeight(overloaded ? .semibold : .regular)
                            .foregroundStyle(overloaded ? theme.warning : theme.mutedForeground)
                    }
                }
                .font(.system(size: 12.5, design: .monospaced))
                .monospacedDigit()

                if let err = model.calendarLastError {
                    Text("Calendar error")
                        .font(.system(size: 10.5, weight: .semibold))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(theme.dangerSoft, in: Capsule())
                        .foregroundStyle(theme.danger)
                        .help(err)
                } else if week.settings.calendarAutoSync, let syncedAt = model.calendarLastSyncedAt {
                    Text("Cal \(syncedAt.formatted(date: .omitted, time: .shortened))")
                        .font(.system(size: 10.5, weight: .medium))
                        .foregroundStyle(theme.mutedForeground)
                }

                KuroCapacityBar(
                    meetingMins: meetingMins,
                    taskMins: taskMins,
                    capMins: week.weekCapacityMinutes,
                    overloaded: overloaded,
                    accessibilityLabel: "Weekly capacity: meetings \(KuroFormatters.formatMinutes(meetingMins)), tasks \(KuroFormatters.formatMinutes(taskMins)), target \(KuroFormatters.formatMinutes(week.weekCapacityMinutes))"
                )
                .frame(width: 124, height: 6)
            }
        }
    }

    @ViewBuilder
    private var rolloverBanner: some View {
        if model.isViewingCurrentWeek && model.pendingRolloverCount > 0 && !model.isRolloverSnoozedToday {
            HStack(spacing: ShelfwakeSpacing.sm) {
                Image(systemName: "arrow.uturn.right.circle.fill")
                    .foregroundStyle(theme.primary)
                    .accessibilityHidden(true)
                Text("\(KuroFormatters.countLabel(model.pendingRolloverCount, "unfinished task")) from last week")
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(theme.foreground)
                Spacer(minLength: ShelfwakeSpacing.xs)
                Button("Bring to This Week & Review") {
                    Task { await model.triggerRolloverAndReview() }
                }
                .buttonStyle(.borderedProminent)
                .tint(theme.primary)
                .controlSize(.small)
                .accessibilityLabel("Bring unfinished tasks from last week into this week and open review")

                Button("Later") {
                    model.snoozeRolloverToday()
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .accessibilityLabel("Remind me tomorrow about unfinished tasks from last week")
            }
            .padding(.horizontal, ShelfwakeSpacing.sm)
            .padding(.vertical, ShelfwakeSpacing.xs)
            .background(theme.primarySoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous)
                    .stroke(theme.primaryTintBorder, lineWidth: 1)
            )
        }
    }

    private func dayDateInfo(weekStart: String, dayKey: DayKey) -> (label: String?, isToday: Bool) {
        switch dayKey {
        case .notes:
            return (nil, false)
        case .weekend:
            let satIso = WeekDateHelpers.addDays(weekStart, 5)
            let sunIso = WeekDateHelpers.addDays(weekStart, 6)
            let label = "\(WeekDateHelpers.formatShortDate(satIso))–\(WeekDateHelpers.formatShortDate(sunIso))"
            let isToday = satIso == model.todayIso || sunIso == model.todayIso
            return (label, isToday)
        default:
            guard let iso = WeekDateHelpers.dateIso(weekStart: weekStart, dayKey: dayKey) else {
                return (nil, false)
            }
            return (WeekDateHelpers.formatShortDate(iso), iso == model.todayIso)
        }
    }

    private func commitIntention(week: WeekView) {
        guard hasEditedIntention else {
            originalIntention = week.intention
            intentionDraft = week.intention
            return
        }
        hasEditedIntention = false
        let trimmed = intentionDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed != originalIntention.trimmingCharacters(in: .whitespacesAndNewlines),
              trimmed != week.intention else {
            originalIntention = week.intention
            intentionDraft = week.intention
            return
        }
        Task { await model.saveIntention(trimmed) }
    }

    private func scrollTo(_ id: String?, proxy: ScrollViewProxy, anchor: UnitPoint) async {
        guard let id else { return }
        await Task.yield()
        withAnimation(reduceMotion ? nil : .easeOut(duration: 0.2)) { proxy.scrollTo(id, anchor: anchor) }
    }

    /// Grid keys yield to modals, inline editors, quick-add fields, the week objective, and any
    /// focused AppKit text view, so typing is never taken over.
    private func handleKeyPress(_ press: KeyPress) -> KeyPress.Result {
        guard let week = model.week, model.activeModal == nil, !model.selectionMode,
              !intentionFocused, !nav.isTextEntryActive, nav.movePopoverBlockId == nil,
              !WeekGridKeyboardNav.appKitTextHasFocus else { return .ignored }
        let mods = press.modifiers.subtracting([.numericPad, .capsLock])
        let fallback: DayKey = model.isViewingCurrentWeek ? model.todayDayKey : .mon
        if mods == .option, press.key == .upArrow || press.key == .downArrow {
            return reorderFocused(up: press.key == .upArrow, week: week) ? .handled : .ignored
        }
        guard mods.isEmpty else { return .ignored }
        switch press.key {
        case .leftArrow: nav.moveColumn(-1, week: week, fallback: fallback); return .handled
        case .rightArrow: nav.moveColumn(1, week: week, fallback: fallback); return .handled
        case .upArrow: nav.moveRow(-1, week: week, fallback: fallback); return .handled
        case .downArrow: nav.moveRow(1, week: week, fallback: fallback); return .handled
        default: break
        }
        guard let block = nav.focusedBlock(in: week) else { return .ignored }
        switch press.characters.lowercased() {
        case "e":
            nav.pendingEditBlockId = block.id
            return .handled
        case "x" where block.kind == .todo:
            Task { await model.toggleTodo(blockId: block.id) }
            return .handled
        case "m":
            nav.movePopoverBlockId = block.id
            return .handled
        default:
            return .ignored
        }
    }

    /// Option+Up/Down on the keyboard-focused block, within its section (events or the rest).
    private func reorderFocused(up: Bool, week: WeekView) -> Bool {
        guard let block = nav.focusedBlock(in: week) else { return false }
        let list = WeekGridKeyboardNav.columnBlocks(week, day: block.dayKey)
            .filter { WeekGridKeyboardNav.sameSection($0.kind, block.kind) }
        guard let idx = list.firstIndex(where: { $0.id == block.id }) else { return false }
        let before: String?
        if up {
            guard idx > 0 else { return false }
            before = list[idx - 1].id
        } else {
            guard idx + 1 < list.count else { return false }
            before = idx + 2 < list.count ? list[idx + 2].id : nil
        }
        Task {
            await model.placeBlock(PlaceBlockRequest(
                blockId: block.id,
                expectedWeekId: block.weekId,
                expectedDayKey: block.dayKey,
                targetWeekStart: week.startDate,
                targetDay: block.dayKey,
                beforeBlockId: before
            ))
        }
        return true
    }
}
