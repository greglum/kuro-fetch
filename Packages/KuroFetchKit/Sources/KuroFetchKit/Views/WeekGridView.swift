import Shelfwake
import SwiftUI

public struct WeekGridView: View {
    @Environment(\.kuroTheme) private var theme

    public let model: AppModel

    @State private var intentionDraft = ""
    @State private var originalIntention = ""
    @State private var hasEditedIntention = false
    @State private var availableWidth: CGFloat = 1020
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
        ScrollView {
            if let week = model.week {
                VStack(alignment: .leading, spacing: 16) {
                    headerSection(week: week)

                    LazyVGrid(columns: weekdayGridColumns, spacing: theme.gridGap) {
                        ForEach(DayKey.weekdays) { dayKey in
                            dayCard(week: week, dayKey: dayKey)
                        }
                    }

                    shelfSection(week: week)
                }
                .padding(outerPadding)
            }
        }
        .background(theme.background)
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
            dateLabel: info.label,
            isToday: info.isToday,
            dayCapacityMinutes: week.settings.dayHours * 60,
            goals: week.goals,
            onMoveBlock: { id, targetDay, beforeBlockId in
                Task {
                    await model.moveBlock(
                        blockId: id,
                        targetDay: targetDay,
                        beforeBlockId: beforeBlockId
                    )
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

            toolbarSection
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
        let meetingMins = weekdayBlocks
            .filter { $0.kind == .event }
            .reduce(Int64(0)) { $0 + ($1.minutes ?? 0) }
        let taskMins = max(0, week.totalPlannedMinutes - meetingMins)
        let capMins = max(week.weekCapacityMinutes, 1)
        let overloaded = week.totalPlannedMinutes > week.weekCapacityMinutes
        let meetFrac = min(1.0, Double(meetingMins) / Double(capMins))
        let taskFrac = min(max(0, 1.0 - meetFrac), Double(taskMins) / Double(capMins))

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

                GeometryReader { geo in
                    ZStack(alignment: .leading) {
                        Capsule().fill(theme.muted)
                        HStack(spacing: 1.5) {
                            if meetFrac > 0 {
                                Capsule()
                                    .fill(theme.accent)
                                    .frame(width: max(3, geo.size.width * meetFrac))
                            }
                            if taskFrac > 0 {
                                Capsule()
                                    .fill(overloaded ? theme.warning : theme.primary)
                                    .frame(width: max(3, geo.size.width * taskFrac))
                            }
                        }
                    }
                }
                .frame(width: 124, height: 6)
                .accessibilityLabel(
                    "Weekly capacity: meetings \(KuroFormatters.formatMinutes(meetingMins)), tasks \(KuroFormatters.formatMinutes(taskMins)), target \(KuroFormatters.formatMinutes(week.weekCapacityMinutes))"
                )
            }
        }
    }

    private var toolbarSection: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                navigationCluster
                toolbarDivider
                undoRedoCluster
                toolbarDivider
                weekActionsCluster
            }

            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    navigationCluster
                    toolbarDivider
                    undoRedoCluster
                }
                HStack(spacing: 6) {
                    weekActionsCluster
                }
            }

            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 6) {
                    navigationCluster
                    undoRedoCluster
                }
                HStack(spacing: 6) {
                    toolbarButton("Rollover") { Task { await model.triggerRollover() } }
                    toolbarButton(model.calendarSyncInFlight ? "Syncing…" : "Sync Calendar", disabled: model.calendarSyncInFlight) {
                        Task { await model.syncCalendar() }
                    }
                }
                HStack(spacing: 6) {
                    toolbarButton("Import .ics") { Task { await model.importIcs() } }
                    toolbarButton("Export Review") { Task { await model.exportReview() } }
                }
            }
        }
    }

    private var navigationCluster: some View {
        HStack(spacing: 6) {
            toolbarButton("Prev") { Task { await model.shiftWeek(-1) } }
            toolbarButton("Today") { Task { await model.jumpToday() } }
            toolbarButton("Next") { Task { await model.shiftWeek(1) } }
        }
    }

    private var undoRedoCluster: some View {
        HStack(spacing: 6) {
            toolbarButton("Undo", disabled: !model.undoStatus.canUndo, help: model.undoStatus.lastLabel.map { "Undo: \($0)" }) {
                Task { await model.undo() }
            }
            toolbarButton("Redo", disabled: !model.undoStatus.canRedo) {
                Task { await model.redo() }
            }
        }
    }

    private var weekActionsCluster: some View {
        HStack(spacing: 6) {
            toolbarButton("Rollover") { Task { await model.triggerRollover() } }
            toolbarButton(model.calendarSyncInFlight ? "Syncing…" : "Sync Calendar", disabled: model.calendarSyncInFlight) {
                Task { await model.syncCalendar() }
            }
            toolbarButton("Import .ics") { Task { await model.importIcs() } }
            toolbarButton("Export Review") { Task { await model.exportReview() } }
        }
    }

    private var toolbarDivider: some View {
        Rectangle()
            .fill(theme.input)
            .frame(width: 1, height: 18)
            .accessibilityHidden(true)
    }

    private func toolbarButton(
        _ title: String,
        disabled: Bool = false,
        help: String? = nil,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(theme.mutedForeground)
                .padding(.horizontal, 9)
                .padding(.vertical, 5)
                .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                .overlay(
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.sm)
                        .stroke(theme.border, lineWidth: 1)
                )
        }
        .buttonStyle(.plain)
        .opacity(disabled ? 0.45 : 1)
        .disabled(disabled)
        .help(help ?? title)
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
}
