import Shelfwake
import SwiftUI

public struct TodayView: View {
    @Environment(\.kuroTheme) private var theme

    public let model: AppModel

    @State private var selectedId: String?
    @State private var draft = ""
    @State private var isAdding = false
    @State private var closePlan: CloseDayPlan?
    @State private var confirmingClose = false
    @State private var availableWidth: CGFloat = 960
    @State private var editingTaskId: String?
    @FocusState private var isAddFocused: Bool

    public init(model: AppModel) {
        self.model = model
    }

    private var todayKey: DayKey { model.todayDayKey }
    private var nextKey: DayKey { todayKey == .weekend ? .notes : todayKey.nextDay }
    private var todayWeek: WeekView? {
        let current = model.currentWeekStartIso
        if let snapshot = model.todaySnapshot, snapshot.startDate == current { return snapshot }
        if let week = model.week, week.startDate == current { return week }
        return nil
    }
    private var settings: KuroSettings? { todayWeek?.settings ?? model.week?.settings }
    private var bucket: DayBucket? { todayWeek?.bucket(for: todayKey) }
    private var blocks: [KuroBlock] { bucket?.blocks ?? [] }
    private var events: [KuroBlock] { blocks.filter { $0.kind == .event } }
    private var todos: [KuroBlock] { blocks.filter { $0.kind == .todo } }
    private var notes: [KuroBlock] { blocks.filter { $0.kind == .text } }
    private var openTodos: [KuroBlock] { todos.filter { !$0.done } }

    private var selectedTask: KuroBlock? {
        if let selectedId, let hit = todos.first(where: { $0.id == selectedId }) { return hit }
        return openTodos.first ?? todos.first
    }

    private var goalMap: [String: KuroGoal] {
        Dictionary(uniqueKeysWithValues: (todayWeek?.goals ?? model.week?.goals ?? []).map { ($0.id, $0) })
    }

    /// Same parse `addTodayTask` saves with, so the preview always matches the saved task.
    private var draftParse: TodayQuickParseResult {
        TodayQuickParse.parse(draft, goals: todayWeek?.goals ?? model.week?.goals ?? [])
    }

    private var formattedTodayDate: String {
        WeekDateHelpers.formatLongDay(model.todayIso)
    }

    public var body: some View {
        ScrollView {
            if todayWeek != nil || model.week != nil {
                mainContent(week: todayWeek)
            }
        }
        .background(theme.background)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { availableWidth = $0 }
        .focusable()
        .onKeyPress(phases: .down) { handleKeyPress($0) }
        .onChange(of: model.todayIso) { _, _ in closePlan = nil }
        .onChange(of: model.currentWeekStartIso) { _, _ in closePlan = nil }
        .onChange(of: todayKey) { _, _ in closePlan = nil }
        .task(id: "\(model.week?.id ?? "")-\(model.week?.dataVersion ?? 0)-\(todayKey.rawValue)") {
            if model.launchConfig.closeDayPreviewSample && closePlan == nil {
                await loadClosePreview()
            }
            if selectedId == nil || !todos.contains(where: { $0.id == selectedId }) {
                selectedId = openTodos.first?.id ?? todos.first?.id
            }
        }
    }

    private func mainContent(week: WeekView?) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            headerSection(week: week)
            if let plan = closePlan, closePlanMatches(plan, week: week) { closeDayCard(plan: plan) }

            if let activeWeek = week ?? model.week, FirstRunEmptyStateView.isFreshEmpty(week: activeWeek, model: model) {
                FirstRunEmptyStateView(model: model)
            } else {
                FocusTimerBar(model: model)

                if availableWidth >= 820 {
                    HStack(alignment: .top, spacing: theme.gridGap) {
                        tasksCard.frame(maxWidth: .infinity)
                        scheduleAndNotesCard.frame(width: max(260, (availableWidth - 48) * 0.41))
                    }
                } else {
                    VStack(alignment: .leading, spacing: theme.gridGap) {
                        tasksCard
                        scheduleAndNotesCard
                    }
                }
            }
        }
        .padding(availableWidth < 760 ? 14 : 22)
    }

    private func headerSection(week: WeekView?) -> some View {
        let capMins = KuroFormatters.saturatingMultiply(settings?.dayHours ?? 8, 60)
        let planned = bucket?.plannedMinutes ?? 0
        let meetingMins = KuroFormatters.totalEventMinutes(in: events)
        let taskMins = max(0, KuroFormatters.saturatingSubtract(planned, meetingMins))
        let overloaded = todayKey.isWeekday && planned > capMins
        let tools = headerTools(planned: planned, capMins: capMins, meetingMins: meetingMins, taskMins: taskMins, overloaded: overloaded)

        return Group {
            if availableWidth >= 780 {
                HStack(alignment: .bottom, spacing: 16) {
                    titleAndIntention(week: week); Spacer(minLength: 12); tools
                }
            } else {
                VStack(alignment: .leading, spacing: 12) { titleAndIntention(week: week); tools }
            }
        }
    }

    private func titleAndIntention(week: WeekView?) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text("Today")
                    .font(.system(size: availableWidth < 760 ? 24 : 30, weight: .bold, design: .rounded))
                    .foregroundStyle(theme.foreground)
                Text("· \(formattedTodayDate)")
                    .font(.system(size: 13, weight: .medium)).foregroundStyle(theme.mutedForeground)
            }
            if let week, !week.intention.isEmpty {
                Text(week.intention)
                    .font(.system(size: 13.5, weight: .medium)).foregroundStyle(theme.foreground)
                    .padding(.horizontal, 10).padding(.vertical, 6)
                    .frame(maxWidth: 620, alignment: .leading)
                    .background(theme.elevated, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
            }
        }
    }

    private func headerTools(planned: Int64, capMins: Int64, meetingMins: Int64, taskMins: Int64, overloaded: Bool) -> some View {
        let openWeekBtn = ghostActionButton("Open This Week") { Task { await model.selectView(.week) } }
        let closeDayBtn = ghostActionButton("Move unfinished tasks to \(nextKey.label)", disabled: openTodos.isEmpty) {
            Task { await loadClosePreview() }
        }
        return VStack(alignment: availableWidth >= 760 ? .trailing : .leading, spacing: 8) {
            HStack(spacing: 10) {
                HStack(spacing: 4) {
                    Text("\(openTodos.count) open · \(todos.count - openTodos.count) done")
                        .foregroundStyle(theme.mutedForeground)
                    if planned > 0 {
                        Text("· \(KuroFormatters.formatMinutes(planned)) / \(KuroFormatters.formatMinutes(capMins))")
                            .fontWeight(overloaded ? .semibold : .regular)
                            .foregroundStyle(overloaded ? theme.warning : theme.mutedForeground)
                    }
                }
                .font(.system(size: 12.5, design: .monospaced)).monospacedDigit()
                KuroCapacityBar(
                    meetingMins: meetingMins,
                    taskMins: taskMins,
                    capMins: capMins,
                    overloaded: overloaded,
                    accessibilityLabel: "Today capacity: meetings \(KuroFormatters.formatMinutes(meetingMins)), tasks \(KuroFormatters.formatMinutes(taskMins)), target \(KuroFormatters.formatMinutes(capMins))"
                )
                .frame(width: 112, height: 6)
            }
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { openWeekBtn; closeDayBtn }
                VStack(alignment: .leading, spacing: 6) { openWeekBtn; closeDayBtn }
            }
        }
    }

    private func closeDayCard(plan: CloseDayPlan) -> some View {
        let message = plan.openBlockIds.isEmpty
            ? "No unfinished tasks left today."
            : "Move \(KuroFormatters.countLabel(plan.openBlockIds.count, "unfinished task")) to \(plan.toDay.label): \(plan.openTitles.map { KuroMarkdownParser.plainText(from: $0) }.joined(separator: ", "))"
        let actions = HStack(spacing: 6) {
            if !plan.openBlockIds.isEmpty {
                Button(confirmingClose ? "Moving…" : "Confirm Move") { Task { await applyClosePlan(plan) } }
                    .buttonStyle(.plain).font(.system(size: 12, weight: .semibold)).foregroundStyle(theme.primary)
                    .padding(.horizontal, 10).padding(.vertical, 5)
                    .background(theme.primarySoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.primaryTintBorder, lineWidth: 1))
                    .disabled(confirmingClose)
            }
            ghostActionButton("Cancel") { closePlan = nil }
        }
        return Group {
            if availableWidth >= 620 {
                HStack(spacing: 10) { Text(message).font(.system(size: 12.5)).foregroundStyle(theme.foreground); Spacer(minLength: 8); actions }
            } else {
                VStack(alignment: .leading, spacing: 8) { Text(message).font(.system(size: 12.5)).foregroundStyle(theme.foreground); actions }
            }
        }
        .padding(12).frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.md).stroke(theme.primaryTintBorder, lineWidth: 1))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Move unfinished tasks confirmation")
    }

    private var tasksCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Text("Today’s Tasks").font(.system(size: 14, weight: .semibold)).foregroundStyle(theme.foreground)
                Spacer()
                if availableWidth >= 560 {
                    Text("↑/↓ select · x done · ↵ edit · f focus · t next day · a add")
                        .font(.system(size: 11, design: .monospaced)).foregroundStyle(theme.mutedForeground)
                }
            }
            if todos.isEmpty {
                HStack(spacing: 12) {
                    KuroPupView(mood: .happy, width: 48)
                    Text("No tasks scheduled for today yet.").font(.system(size: 13)).foregroundStyle(theme.mutedForeground)
                }.padding(.vertical, 8)
            } else {
                VStack(spacing: 4) {
                    ForEach(todos) { task in
                        TodayTaskRow(
                            model: model,
                            task: task,
                            goal: task.goalId.flatMap { goalMap[$0] },
                            isSelected: selectedTask?.id == task.id,
                            nextKey: nextKey,
                            editingTaskId: $editingTaskId,
                            onSelect: { selectedId = task.id },
                            onToggleFocus: { toggleFocus(on: task) },
                            onBump: { bumpTask(task) }
                        )
                    }
                }
                if openTodos.isEmpty {
                    HStack(spacing: 12) {
                        KuroPupView(mood: .resting, width: 48)
                        Text("All tasks done for today.").font(.system(size: 13)).foregroundStyle(theme.mutedForeground)
                    }.padding(.top, 6)
                }
            }
            TextField("+ Add task to Today (e.g. 45m)…", text: $draft)
                .textFieldStyle(.plain).font(.system(size: 13)).foregroundStyle(theme.foreground)
                .padding(.vertical, 6).focused($isAddFocused).onSubmit { submitAdd() }
                .overlay(alignment: .bottom) { Rectangle().fill(theme.border).frame(height: 1) }
                .accessibilityLabel("Add task to Today")
            let parse = draftParse
            CapturePreviewStrip(minutes: parse.minutes, goalName: parse.goalName, goalHue: parse.goalHue)
        }
        .padding(theme.cardPadding)
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous).stroke(theme.border, lineWidth: 1))
    }

    private var scheduleAndNotesCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Schedule & Notes").font(.system(size: 14, weight: .semibold)).foregroundStyle(theme.foreground)
                Spacer()
                Text(KuroFormatters.countLabel(events.count, "meeting")).font(.system(size: 11.5)).foregroundStyle(theme.mutedForeground)
            }
            if events.isEmpty {
                Text("No meetings on today’s schedule.").font(.system(size: 12.5)).foregroundStyle(theme.mutedForeground)
            } else {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(events) { ev in
                        HStack(alignment: .top, spacing: 8) {
                            Text("•").font(.system(size: 14, weight: .bold)).foregroundStyle(theme.accent)
                            VStack(alignment: .leading, spacing: 2) {
                                KuroInlineMarkdownText(
                                    KuroFormatters.displayBlockText(
                                        ev.textMd,
                                        kind: ev.kind,
                                        hideMeetingTimes: settings?.hideMeetingTimes ?? false
                                    ),
                                    onOpenURL: model.openSafeURL
                                )
                                if let mins = ev.minutes, mins > 0 {
                                    Text(KuroFormatters.formatMinutes(mins)).font(.system(size: 11, design: .monospaced)).foregroundStyle(theme.mutedForeground)
                                }
                            }
                        }
                        .padding(7).frame(maxWidth: .infinity, alignment: .leading)
                        .background(theme.accent.opacity(theme.isDark ? 0.16 : 0.11), in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                        .overlay(alignment: .leading) { Rectangle().fill(theme.accent).frame(width: 2.5) }
                    }
                }
            }
            if !notes.isEmpty {
                Text("Notes").font(.system(size: 11.5, weight: .medium)).foregroundStyle(theme.mutedForeground).padding(.top, 4)
                ForEach(notes) { note in
                    HStack(alignment: .top, spacing: 8) {
                        Text("·").font(.system(size: 14, weight: .bold)).foregroundStyle(theme.mutedForeground)
                        KuroInlineMarkdownText(note.textMd, onOpenURL: model.openSafeURL)
                    }
                }
            }
        }
        .padding(theme.cardPadding)
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous).stroke(theme.border, lineWidth: 1))
    }

    private func ghostActionButton(_ title: String, disabled: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title).font(.system(size: 12, weight: .medium)).foregroundStyle(theme.mutedForeground)
                .padding(.horizontal, 9).padding(.vertical, 5)
                .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
        }.buttonStyle(.plain).opacity(disabled ? 0.45 : 1).disabled(disabled)
    }

    private func toggleFocus(on task: KuroBlock) {
        selectedId = task.id
        if model.focus.blockId == task.id {
            if model.focus.running { model.pauseFocus() } else { model.resumeFocus() }
        } else {
            model.startFocus(block: task)
        }
    }

    private func bumpTask(_ task: KuroBlock) {
        guard let week = todayWeek else { return }
        let request = PlaceBlockRequest(
            blockId: task.id,
            expectedWeekId: task.weekId,
            expectedDayKey: task.dayKey,
            targetWeekStart: week.startDate,
            targetDay: nextKey
        )
        Task {
            await model.placeBlock(request, successToast: "Moved to \(nextKey.label)")
        }
    }

    private func submitAdd() {
        guard !isAdding else { return }
        let submittedDraft = draft
        guard !draftParse.isEmpty else { return }
        isAdding = true
        Task { @MainActor in
            defer { isAdding = false }
            let saved = await model.addTodayTask(raw: submittedDraft)
            if saved && draft == submittedDraft {
                draft = ""
            }
        }
    }

    private func closePlanMatches(_ plan: CloseDayPlan, week: WeekView?) -> Bool {
        guard let week else { return false }
        return plan.weekStart == week.startDate && plan.fromDay == todayKey && plan.toDay == nextKey
    }

    private func loadClosePreview() async {
        guard let week = todayWeek else { return }
        let targetWeek = week.startDate
        let from = todayKey
        let to = nextKey
        do {
            let plan = try await model.store.closeDay(weekStart: targetWeek, fromDay: from, toDay: to, blockIds: nil)
            guard closePlanMatches(plan, week: todayWeek),
                  plan.weekStart == targetWeek,
                  plan.fromDay == from,
                  plan.toDay == to else {
                return
            }
            closePlan = plan
        } catch {
            model.showNotice(error.localizedDescription)
        }
    }

    private func applyClosePlan(_ plan: CloseDayPlan) async {
        guard !confirmingClose else { return }
        guard closePlanMatches(plan, week: todayWeek) else {
            closePlan = nil
            return
        }
        confirmingClose = true; defer { confirmingClose = false }
        do {
            let res = try await model.store.closeDay(
                weekStart: plan.weekStart,
                fromDay: plan.fromDay,
                toDay: plan.toDay,
                blockIds: plan.openBlockIds
            )
            closePlan = nil
            if model.weekStart == plan.weekStart {
                try await model.refresh(targetStart: plan.weekStart)
            } else {
                await model.refreshTodaySnapshot()
            }
            model.showNotice("Moved \(KuroFormatters.countLabel(res.openBlockIds.count, "open task")) to \(plan.toDay.label)")
        } catch { model.showNotice(error.localizedDescription) }
    }

    private func handleKeyPress(_ press: KeyPress) -> KeyPress.Result {
        guard !isAddFocused, editingTaskId == nil, model.activeModal == nil, press.modifiers.isEmpty,
              !WeekGridKeyboardNav.appKitTextHasFocus else { return .ignored }
        if press.key == .return, let task = selectedTask { editingTaskId = task.id; return .handled }
        let ch = press.characters.lowercased()
        if ch == "j" || press.key == .downArrow { stepSelection(1); return .handled }
        if ch == "k" || press.key == .upArrow { stepSelection(-1); return .handled }
        if ch == "x", let task = selectedTask { Task { await model.toggleTodo(blockId: task.id) }; return .handled }
        if ch == "f", let task = selectedTask { toggleFocus(on: task); return .handled }
        if ch == "t", let task = selectedTask { bumpTask(task); return .handled }
        if ch == "a" { isAddFocused = true; return .handled }
        return .ignored
    }

    private func stepSelection(_ delta: Int) {
        guard !todos.isEmpty else { return }
        let base = selectedTask.flatMap { sel in todos.firstIndex(where: { $0.id == sel.id }) } ?? (delta > 0 ? -1 : 0)
        selectedId = todos[(base + delta + todos.count) % todos.count].id
    }
}
