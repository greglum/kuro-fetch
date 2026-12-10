import Shelfwake
import SwiftUI

public struct DayCardView: View {
    @Environment(\.kuroTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(WeekGridKeyboardNav.self) private var nav: WeekGridKeyboardNav?

    public let model: AppModel
    public let bucket: DayBucket
    /// Week this card belongs to; drops are placed here even if another week loads mid-drag.
    public let weekStart: String
    public let dateLabel: String?
    public let isToday: Bool
    public let dayCapacityMinutes: Int64
    public let goals: [KuroGoal]
    public let onMoveBlock: (String, DayKey, String?) -> Void

    @State private var draft = ""
    @State private var addKind: BlockKind
    @State private var isAdding = false
    @State private var isDropTargeted = false
    @State private var hoveredDropRowId: String?
    @FocusState private var quickAddFocused: Bool

    public init(
        model: AppModel,
        bucket: DayBucket,
        weekStart: String? = nil,
        dateLabel: String? = nil,
        isToday: Bool = false,
        dayCapacityMinutes: Int64 = 480,
        goals: [KuroGoal] = [],
        onMoveBlock: ((String, DayKey, String?) -> Void)? = nil
    ) {
        self.model = model
        self.bucket = bucket
        self.weekStart = weekStart ?? model.week?.startDate ?? model.weekStart
        self.dateLabel = dateLabel
        self.isToday = isToday
        self.dayCapacityMinutes = dayCapacityMinutes
        self.goals = goals
        self.onMoveBlock = onMoveBlock ?? { id, day, beforeId in
            let targetWeek = weekStart ?? model.week?.startDate ?? model.weekStart
            if let moved = bucket.blocks.first(where: { $0.id == id }), !targetWeek.isEmpty {
                Task {
                    await model.placeBlock(PlaceBlockRequest(
                        blockId: id,
                        expectedWeekId: moved.weekId,
                        expectedDayKey: moved.dayKey,
                        targetWeekStart: targetWeek,
                        targetDay: day,
                        beforeBlockId: beforeId
                    ))
                }
            } else {
                Task { await model.moveBlock(blockId: id, targetDay: day, beforeBlockId: beforeId) }
            }
        }
        _addKind = State(initialValue: bucket.dayKey == .notes ? .text : .todo)
    }

    private var events: [KuroBlock] {
        bucket.blocks.filter { $0.kind == .event }
    }

    private var workItems: [KuroBlock] {
        bucket.blocks.filter { $0.kind != .event }
    }

    private var goalMap: [String: KuroGoal] {
        Dictionary(uniqueKeysWithValues: goals.map { ($0.id, $0) })
    }

    private var isWeekday: Bool {
        bucket.dayKey.isWeekday
    }

    private var overloaded: Bool {
        isWeekday && bucket.plannedMinutes > dayCapacityMinutes
    }

    private var meetingMinutes: Int64 {
        KuroFormatters.totalEventMinutes(in: events)
    }

    private var taskMinutes: Int64 {
        max(0, KuroFormatters.saturatingSubtract(bucket.plannedMinutes, meetingMinutes))
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            headerSection

            if isWeekday {
                capacityTrack
            }

            VStack(alignment: .leading, spacing: 4) {
                if !events.isEmpty {
                    Text("Schedule")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(theme.mutedForeground)
                    ForEach(Array(events.enumerated()), id: \.element.id) { index, block in
                        rowItem(block: block, list: events, index: index)
                    }
                    if !workItems.isEmpty {
                        Text("Tasks")
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(theme.mutedForeground)
                            .padding(.top, 4)
                    }
                }

                ForEach(Array(workItems.enumerated()), id: \.element.id) { index, block in
                    rowItem(block: block, list: workItems, index: index)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            Spacer(minLength: 0)

            quickAddRow
        }
        .padding(isWeekday && !theme.isCompact ? EdgeInsets(top: 12, leading: 10, bottom: 10, trailing: 10) : theme.cardPadding)
        .frame(maxWidth: .infinity, minHeight: isWeekday ? 240 : 184, alignment: .topLeading)
        .background(
            ZStack {
                RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous)
                    .fill(bucket.dayKey == .weekend && !isToday ? theme.elevated : theme.cardSurface)
                if isToday {
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous)
                        .fill(theme.primarySoft)
                }
            }
        )
        .overlay(alignment: .top) {
            if isToday {
                Rectangle()
                    .fill(theme.primary)
                    .frame(height: 3)
                    .clipShape(
                        UnevenRoundedRectangle(
                            topLeadingRadius: ShelfwakeRadius.lg,
                            topTrailingRadius: ShelfwakeRadius.lg
                        )
                    )
            }
        }
        .overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous)
                .stroke(cardBorderColor, lineWidth: isDropTargeted || isKeyboardFocusedEmpty ? 2 : 1)
        )
        .shadow(
            color: theme.usesCardShadow ? Color.black.opacity(isToday ? 0.08 : 0.04) : .clear,
            radius: theme.usesCardShadow ? (isToday ? 10 : 6) : 0,
            y: theme.usesCardShadow ? 2 : 0
        )
        .animation(ShelfwakeMotion.calm(reduceMotion: reduceMotion), value: isDropTargeted)
        .kuroBlockDropTarget(isTargeted: { isDropTargeted = $0 }) { payload in
            place(payload, beforeBlockId: nil)
        }
        .onChange(of: quickAddFocused) { _, focused in
            if focused {
                nav?.activeQuickAddDays.insert(bucket.dayKey)
            } else {
                nav?.activeQuickAddDays.remove(bucket.dayKey)
            }
        }
        .onChange(of: model.uiRevision) { _, _ in
            hoveredDropRowId = nil
            isDropTargeted = false
        }
        .onDisappear {
            hoveredDropRowId = nil
            isDropTargeted = false
            nav?.activeQuickAddDays.remove(bucket.dayKey)
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(bucket.dayKey.cardLabel)
    }

    @ViewBuilder
    private var headerSection: some View {
        if isWeekday {
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .center, spacing: 6) {
                    Text(bucket.dayKey.cardLabel)
                        .font(.system(size: 13.5, weight: .semibold))
                        .foregroundStyle(isToday ? theme.primary : theme.foreground)
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)

                    Spacer(minLength: 4)

                    if let dateLabel, !dateLabel.isEmpty {
                        Text(dateLabel)
                            .font(.system(size: 11, weight: .semibold))
                            .monospacedDigit()
                            .lineLimit(1)
                            .fixedSize(horizontal: true, vertical: false)
                            .foregroundStyle(isToday ? theme.primaryForeground : theme.mutedForeground)
                            .padding(.horizontal, isToday ? 8 : 0)
                            .padding(.vertical, isToday ? 2 : 0)
                            .background(isToday ? theme.primary : Color.clear, in: Capsule())
                    }
                }

                HStack(spacing: 4) {
                    if bucket.openTodos > 0 {
                        Text("\(bucket.openTodos) open")
                            .font(.system(size: 11, design: .monospaced))
                            .monospacedDigit()
                            .lineLimit(1)
                            .minimumScaleFactor(0.85)
                            .foregroundStyle(theme.mutedForeground)
                    }
                    Spacer(minLength: 4)
                    durationBadge
                }
            }
        } else {
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(bucket.dayKey.cardLabel)
                        .font(.system(size: 13.5, weight: .semibold))
                        .foregroundStyle(isToday ? theme.primary : theme.foreground)
                        .lineLimit(1)

                    Spacer(minLength: 4)

                    HStack(spacing: 6) {
                        if bucket.dayKey == .notes {
                            Button(model.selectionMode ? "Done Select" : "Select") {
                                model.toggleSelectionMode()
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.mini)
                            .accessibilityLabel(model.selectionMode ? "Exit selection mode" : "Select items in grid")
                        }
                        if bucket.openTodos > 0 {
                            Text("\(bucket.openTodos) open")
                                .font(.system(size: 11, design: .monospaced))
                                .monospacedDigit()
                                .lineLimit(1)
                                .fixedSize(horizontal: true, vertical: false)
                                .foregroundStyle(theme.mutedForeground)
                        }
                        durationBadge
                    }
                }

                if let dateLabel, !dateLabel.isEmpty {
                    Text(dateLabel)
                        .font(.system(size: 11.5, weight: .semibold))
                        .monospacedDigit()
                        .foregroundStyle(theme.mutedForeground)
                }
            }
        }
    }

    @ViewBuilder
    private var durationBadge: some View {
        if isWeekday {
            let label = "\(KuroFormatters.formatMinutes(bucket.plannedMinutes))/\(KuroFormatters.formatMinutes(dayCapacityMinutes))"
            if overloaded {
                Text(label)
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                    .monospacedDigit()
                    .lineLimit(1)
                    .minimumScaleFactor(0.85)
                    .foregroundStyle(theme.warning)
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1)
                    .background(theme.warningSoft, in: Capsule())
            } else {
                Text(label)
                    .font(.system(size: 11, design: .monospaced))
                    .monospacedDigit()
                    .lineLimit(1)
                    .minimumScaleFactor(0.85)
                    .foregroundStyle(theme.mutedForeground)
            }
        } else if bucket.plannedMinutes > 0 {
            Text(KuroFormatters.formatMinutes(bucket.plannedMinutes))
                .font(.system(size: 11, design: .monospaced))
                .monospacedDigit()
                .lineLimit(1)
                .foregroundStyle(theme.mutedForeground)
        }
    }

    private var capacityTrack: some View {
        KuroCapacityBar(
            meetingMins: meetingMinutes,
            taskMins: taskMinutes,
            capMins: dayCapacityMinutes,
            overloaded: overloaded,
            accessibilityLabel: "Daily capacity: meetings \(KuroFormatters.formatMinutes(meetingMinutes)), tasks \(KuroFormatters.formatMinutes(taskMinutes)), target \(KuroFormatters.formatMinutes(dayCapacityMinutes))"
        )
        .frame(height: 5)
    }

    private func rowItem(block: KuroBlock, list: [KuroBlock], index: Int) -> some View {
        BlockRowView(
            model: model,
            block: block,
            goal: block.goalId.flatMap { goalMap[$0] },
            goals: goals,
            canMoveUp: index > 0,
            canMoveDown: index + 1 < list.count,
            onMoveUp: {
                guard index > 0 else { return }
                onMoveBlock(block.id, bucket.dayKey, list[index - 1].id)
            },
            onMoveDown: {
                guard index + 1 < list.count else { return }
                let nextAfter = index + 2 < list.count ? list[index + 2].id : nil
                onMoveBlock(block.id, bucket.dayKey, nextAfter)
            }
        )
        .id(block.id)
        .overlay(alignment: .top) {
            if hoveredDropRowId == block.id {
                Rectangle()
                    .fill(theme.ring)
                    .frame(height: 2)
                    .clipShape(Capsule())
            }
        }
        .kuroBlockDropTarget(isTargeted: { targeted in
            if targeted, canAnchor(before: block) {
                hoveredDropRowId = block.id
            } else if hoveredDropRowId == block.id {
                hoveredDropRowId = nil
            }
        }) { payload in
            guard payload.blockId != block.id else { return false }
            let anchor = draggedKind(payload.blockId).map { Self.sameSection($0, block.kind) } ?? false
            // A block dropped on a row of the other section joins the day at its end instead.
            return place(payload, beforeBlockId: anchor ? block.id : nil)
        }
    }

    private static func sameSection(_ a: BlockKind, _ b: BlockKind) -> Bool {
        WeekGridKeyboardNav.sameSection(a, b)
    }

    private var isKeyboardFocusedEmpty: Bool {
        nav?.focusedDay == bucket.dayKey && nav?.focusedBlockId == nil
    }

    /// Kind of the block being dragged, looked up in the loaded week or Backlog.
    private func draggedKind(_ blockId: String?) -> BlockKind? {
        guard let blockId else { return nil }
        if let hit = model.week?.days.lazy.flatMap(\.blocks).first(where: { $0.id == blockId }) {
            return hit.kind
        }
        return model.iceboxItems.first { $0.id == blockId }?.kind
    }

    /// Show the insertion line only when the dragged block would land in this row's section.
    private func canAnchor(before block: KuroBlock) -> Bool {
        guard let dragging = nav?.draggingBlockId, dragging != block.id,
              let kind = draggedKind(dragging) else { return false }
        return Self.sameSection(kind, block.kind)
    }

    private func place(_ payload: KuroBlockDragPayload, beforeBlockId: String?) -> Bool {
        hoveredDropRowId = nil
        nav?.draggingBlockId = nil
        guard !weekStart.isEmpty else { return false }
        let request = payload.placeRequest(targetWeekStart: weekStart, targetDay: bucket.dayKey, beforeBlockId: beforeBlockId)
        Task { await model.placeBlock(request) }
        return true
    }

    private var quickAddRow: some View {
        HStack(spacing: 6) {
            Button {
                addKind = addKind == .todo ? .text : .todo
            } label: {
                Text(addKind == .todo ? "Todo" : "Note")
                    .font(.system(size: 10.5, weight: .semibold))
                    .foregroundStyle(theme.mutedForeground)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(theme.muted.opacity(0.6), in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Toggle item type, currently \(addKind == .todo ? "todo" : "note")")

            TextField(
                addKind == .text ? "+ Add note…" : "+ Add task (e.g. 45m)",
                text: $draft
            )
            .textFieldStyle(.plain)
            .font(.system(size: theme.isCompact ? 12.5 : 13))
            .foregroundStyle(theme.foreground)
            .focused($quickAddFocused)
            .onSubmit { submitDraft() }
            .accessibilityLabel("Add item to \(bucket.dayKey.cardLabel)")
        }
        .padding(.top, 4)
        .padding(.bottom, 2)
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(theme.border.opacity(0.6))
                .frame(height: 1)
        }
    }

    private var cardBorderColor: Color {
        if isKeyboardFocusedEmpty {
            return theme.ring
        }
        if isDropTargeted || isToday {
            return theme.primary
        }
        return theme.border
    }

    private func submitDraft() {
        guard !isAdding else { return }
        let submittedDraft = draft
        let raw = submittedDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty else { return }

        var kind = addKind
        var text = raw
        if raw.hasPrefix("- ") || raw.hasPrefix("[] ") {
            kind = .todo
            text = raw.hasPrefix("- ") ? String(raw.dropFirst(2)) : String(raw.dropFirst(3))
        } else if raw.hasPrefix("@ ") {
            kind = .event
            text = String(raw.dropFirst(2))
        } else if raw.hasPrefix("· ") {
            kind = .text
            text = String(raw.dropFirst(2))
        }

        let clean = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return }
        isAdding = true
        Task { @MainActor in
            defer { isAdding = false }
            let saved = await model.addBlock(dayKey: bucket.dayKey, kind: kind, textMd: clean)
            if saved && draft == submittedDraft {
                draft = ""
            }
        }
    }
}
