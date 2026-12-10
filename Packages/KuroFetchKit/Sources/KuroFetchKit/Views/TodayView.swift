import Shelfwake
import SwiftUI

public struct TodayView: View {
    @Environment(\.kuroTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public let model: AppModel

    @State private var selectedId: String?
    @State private var draft = ""
    @State private var closePlan: CloseDayPlan?
    @State private var confirmingClose = false
    @State private var availableWidth: CGFloat = 960
    @FocusState private var isAddFocused: Bool

    private static let quickDurations: [(label: String, minutes: Int64)] = [
        ("15m", 15), ("30m", 30), ("1h", 60), ("2h", 120),
    ]

    public init(model: AppModel) {
        self.model = model
    }

    private var todayKey: DayKey { model.todayDayKey }
    private var nextKey: DayKey { todayKey == .weekend ? .notes : todayKey.nextDay }
    private var bucket: DayBucket? { model.week?.bucket(for: todayKey) }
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
        Dictionary(uniqueKeysWithValues: (model.week?.goals ?? []).map { ($0.id, $0) })
    }

    private var formattedTodayDate: String {
        guard let d = WeekDateHelpers.parseIsoUTC(model.todayIso) else { return model.todayIso }
        let fmt = DateFormatter()
        fmt.timeZone = TimeZone(secondsFromGMT: 0)
        fmt.locale = Locale(identifier: "en_US")
        fmt.dateFormat = "EEEE, MMMM d"
        return fmt.string(from: d)
    }

    public var body: some View {
        ScrollView {
            if let week = model.week {
                if !model.isViewingCurrentWeek && !model.weekStart.isEmpty {
                    mismatchBanner
                } else {
                    mainContent(week: week)
                }
            }
        }
        .background(theme.background)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { availableWidth = $0 }
        .focusable()
        .onKeyPress(phases: .down) { handleKeyPress($0) }
        .task(id: "\(model.week?.id ?? "")-\(model.week?.dataVersion ?? 0)-\(todayKey.rawValue)") {
            if model.launchConfig.closeDayPreviewSample && closePlan == nil {
                await loadClosePreview()
            }
            if selectedId == nil || !todos.contains(where: { $0.id == selectedId }) {
                selectedId = openTodos.first?.id ?? todos.first?.id
            }
        }
    }

    private var mismatchBanner: some View {
        HStack(spacing: 12) {
            Text("Viewing \(WeekDateHelpers.formatMonthDayRange(startIso: model.weekStart)), not this week.")
                .font(.system(size: 13)).foregroundStyle(theme.mutedForeground)
            Button("Jump to Today") { Task { await model.jumpToday() } }
                .buttonStyle(.borderedProminent).tint(theme.primary)
            Button("Open Week Grid") { Task { await model.selectView(.week) } }
                .buttonStyle(.bordered)
        }
        .padding(24)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func mainContent(week: WeekView) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            headerSection(week: week)
            if let plan = closePlan { closeDayCard(plan: plan) }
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
        .padding(availableWidth < 760 ? 14 : 22)
    }

    private func headerSection(week: WeekView) -> some View {
        let capMins = week.settings.dayHours * 60
        let planned = bucket?.plannedMinutes ?? 0
        let meetingMins = events.reduce(Int64(0)) { $0 + ($1.minutes ?? 0) }
        let taskMins = max(0, planned - meetingMins)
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

    private func titleAndIntention(week: WeekView) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text("Today")
                    .font(.system(size: availableWidth < 760 ? 24 : 30, weight: .bold, design: .rounded))
                    .foregroundStyle(theme.foreground)
                Text("· \(formattedTodayDate)")
                    .font(.system(size: 13, weight: .medium)).foregroundStyle(theme.mutedForeground)
            }
            if !week.intention.isEmpty {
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
        let openWeekBtn = ghostActionButton("Open Week Grid") { Task { await model.selectView(.week) } }
        let closeDayBtn = ghostActionButton("Move open tasks to \(nextKey.label)", disabled: openTodos.isEmpty) {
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
                capacityBar(meetingMins: meetingMins, taskMins: taskMins, capMins: capMins, overloaded: overloaded)
                    .frame(width: 112, height: 6)
            }
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { openWeekBtn; closeDayBtn }
                VStack(alignment: .leading, spacing: 6) { openWeekBtn; closeDayBtn }
            }
        }
    }

    private func capacityBar(meetingMins: Int64, taskMins: Int64, capMins: Int64, overloaded: Bool) -> some View {
        let cap = max(Double(capMins), 1)
        let meetFrac = min(1.0, Double(meetingMins) / cap)
        let taskFrac = min(max(0, 1.0 - meetFrac), Double(taskMins) / cap)
        return GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule().fill(theme.muted)
                HStack(spacing: 1.5) {
                    if meetFrac > 0 { Capsule().fill(theme.accent).frame(width: max(3, geo.size.width * meetFrac)) }
                    if taskFrac > 0 {
                        Capsule().fill(overloaded ? theme.warning : theme.primary).frame(width: max(3, geo.size.width * taskFrac))
                    }
                }
            }
        }
    }

    private func closeDayCard(plan: CloseDayPlan) -> some View {
        let message = plan.openBlockIds.isEmpty
            ? "No open tasks left today."
            : "Carry \(KuroFormatters.countLabel(plan.openBlockIds.count, "open task")) to \(nextKey.label): \(plan.openTitles.map { KuroMarkdownParser.plainText(from: $0) }.joined(separator: ", "))"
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
        .accessibilityLabel("Close day confirmation")
    }

    private var tasksCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Text("Today’s Tasks").font(.system(size: 14, weight: .semibold)).foregroundStyle(theme.foreground)
                Spacer()
                if availableWidth >= 560 {
                    Text("j/k select · x done · f focus · t bump · a add")
                        .font(.system(size: 11, design: .monospaced)).foregroundStyle(theme.mutedForeground)
                }
            }
            if todos.isEmpty {
                HStack(spacing: 12) {
                    KuroPupView(mood: .happy, width: 48)
                    Text("No tasks scheduled for today yet.").font(.system(size: 13)).foregroundStyle(theme.mutedForeground)
                }.padding(.vertical, 8)
            } else {
                VStack(spacing: 4) { ForEach(todos) { todayTaskRow($0) } }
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
        }
        .padding(theme.cardPadding)
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous).stroke(theme.border, lineWidth: 1))
    }

    private func todayTaskRow(_ task: KuroBlock) -> some View {
        let isSelected = selectedTask?.id == task.id
        let isFocusing = model.focus.blockId == task.id && model.focus.running
        let goal = task.goalId.flatMap { goalMap[$0] }
        return HStack(alignment: .top, spacing: 8) {
            Button { Task { await model.toggleTodo(blockId: task.id) } } label: {
                ZStack {
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.xs)
                        .fill(task.done ? theme.primary : Color.clear).frame(width: 16, height: 16)
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.xs)
                        .stroke(task.done ? theme.primary : theme.input, lineWidth: 1.5).frame(width: 16, height: 16)
                    if task.done {
                        Image(systemName: "checkmark").font(.system(size: 9.5, weight: .bold)).foregroundStyle(theme.primaryForeground)
                    }
                }.padding(.top, 2)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Done: \(KuroMarkdownParser.plainText(from: task.textMd))")
            .animation(ShelfwakeMotion.completionSpring(reduceMotion: reduceMotion), value: task.done)

            VStack(alignment: .leading, spacing: 4) {
                KuroInlineMarkdownText(task.textMd, strikethrough: task.done, onOpenURL: model.openSafeURL)
                    .frame(maxWidth: .infinity, alignment: .leading)
                let primaryPills = HStack(spacing: 6) {
                    Button { toggleFocus(on: task) } label: {
                        Text(isFocusing ? "Focusing" : "Focus")
                            .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
                            .fixedSize(horizontal: true, vertical: false)
                            .foregroundStyle(isSelected || isFocusing ? theme.primary : theme.mutedForeground)
                            .padding(.horizontal, 7).padding(.vertical, 2)
                            .background(isSelected || isFocusing ? theme.primarySoft : theme.elevated, in: Capsule())
                            .overlay(Capsule().stroke(isSelected || isFocusing ? theme.primary : theme.border, lineWidth: 1))
                    }.buttonStyle(.plain)
                    if let mins = task.minutes, mins > 0 {
                        Text(KuroFormatters.formatMinutes(mins))
                            .font(.system(size: 11, design: .monospaced))
                            .monospacedDigit()
                            .fixedSize(horizontal: true, vertical: false)
                            .foregroundStyle(theme.mutedForeground)
                    }
                    if let goal {
                        let color = theme.goalColor(hue: goal.hue)
                        HStack(spacing: 4) {
                            Circle().fill(color).frame(width: 6, height: 6)
                            Text(goal.name)
                                .font(.system(size: 11, weight: .semibold))
                                .lineLimit(1)
                                .fixedSize(horizontal: true, vertical: false)
                                .foregroundStyle(theme.foreground)
                        }
                        .padding(.horizontal, 6).padding(.vertical, 1.5)
                        .background(color.opacity(theme.isDark ? 0.22 : 0.14), in: Capsule())
                    }
                }
                let quickDurationsRow = HStack(spacing: 5) {
                    ForEach(Self.quickDurations, id: \.minutes) { item in
                        Button(item.label) { Task { await model.setBlockMinutes(blockId: task.id, minutes: item.minutes) } }
                            .buttonStyle(.plain)
                            .font(.system(size: 10.5, design: .monospaced))
                            .fixedSize(horizontal: true, vertical: false)
                            .foregroundStyle(task.minutes == item.minutes ? theme.primary : theme.mutedForeground)
                            .padding(.horizontal, 6).padding(.vertical, 2)
                            .background(theme.elevated, in: Capsule())
                            .overlay(Capsule().stroke(task.minutes == item.minutes ? theme.primary : theme.border, lineWidth: 1))
                    }
                }
                if !task.done && isSelected {
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 6) {
                            primaryPills
                            quickDurationsRow
                        }
                        VStack(alignment: .leading, spacing: 5) {
                            primaryPills
                            quickDurationsRow
                        }
                    }
                } else {
                    primaryPills
                }
            }
            if !task.done {
                HStack(spacing: 4) {
                    ghostActionButton("Bump to \(nextKey.shortLabel)") { bumpTask(task) }
                    Menu {
                        MoveBlockMenuContent(model: model, block: task, includeBacklog: true)
                    } label: {
                        Text("Move ▾")
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(theme.mutedForeground)
                    }
                    #if os(macOS)
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    #endif
                    .padding(.horizontal, 9)
                    .padding(.vertical, 5)
                    .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
                    .fixedSize()
                    .accessibilityLabel("Move \(KuroMarkdownParser.plainText(from: task.textMd))")
                }
            }
        }
        .padding(.horizontal, 8).padding(.vertical, 6)
        .background(isSelected ? theme.primarySoft : Color.clear, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(isSelected ? theme.primaryTintBorder : .clear, lineWidth: 1))
        .contentShape(Rectangle()).onTapGesture { selectedId = task.id }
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
                                KuroInlineMarkdownText(ev.textMd, onOpenURL: model.openSafeURL)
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
        Task {
            let moved = await model.moveBlock(blockId: task.id, targetDay: nextKey)
            if moved {
                model.showNotice("Moved to \(nextKey.label)")
            }
        }
    }

    private func submitAdd() {
        let submittedDraft = draft
        let clean = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return }
        Task {
            let saved = await model.addBlock(dayKey: todayKey, kind: .todo, textMd: clean)
            if saved && draft == submittedDraft {
                draft = ""
            }
        }
    }

    private func loadClosePreview() async {
        guard let week = model.week else { return }
        do { closePlan = try await model.store.closeDay(weekStart: week.startDate, fromDay: todayKey, toDay: nextKey, blockIds: nil) }
        catch { model.showNotice(error.localizedDescription) }
    }

    private func applyClosePlan(_ plan: CloseDayPlan) async {
        guard let week = model.week, !confirmingClose else { return }
        confirmingClose = true; defer { confirmingClose = false }
        do {
            let res = try await model.store.closeDay(weekStart: week.startDate, fromDay: todayKey, toDay: nextKey, blockIds: plan.openBlockIds)
            closePlan = nil; try await model.refresh(targetStart: week.startDate)
            model.showNotice("Moved \(KuroFormatters.countLabel(res.openBlockIds.count, "open task")) to \(nextKey.label)")
        } catch { model.showNotice(error.localizedDescription) }
    }

    private func handleKeyPress(_ press: KeyPress) -> KeyPress.Result {
        guard !isAddFocused, model.activeModal == nil, press.modifiers.isEmpty else { return .ignored }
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
