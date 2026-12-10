import Foundation
import Shelfwake
import SwiftUI

public struct WorkbackView: View {
    @Bindable private var model: AppModel
    @Environment(\.kuroTheme) private var theme
    @State private var anchorInput: String = ""
    @State private var showSchedulePreview = false

    public init(model: AppModel) {
        self.model = model
    }

    private var computedById: [String: ScheduledTask] {
        Dictionary(uniqueKeysWithValues: (model.workback.computed?.tasks ?? []).map { ($0.id, $0) })
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
                headerSection
                lateWarningBanner
                controlsCard
                timelineSection
            }
            .padding(ShelfwakeSpacing.md)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(theme.background)
        .task {
            await model.loadWorkbackPlans()
            anchorInput = model.workback.anchorDate
        }
        .onChange(of: model.uiRevision) { _, _ in
            Task { await model.syncWorkbackOnRevisionChange(); anchorInput = model.workback.anchorDate }
        }
        .onChange(of: model.workback.anchorDate) { _, next in
            if anchorInput != next { anchorInput = next }
        }
        .sheet(isPresented: $showSchedulePreview) {
            WorkbackSchedulePreviewSheet(model: model, isPresented: $showSchedulePreview)
                .environment(\.kuroTheme, theme)
        }
    }

    private var headerSection: some View {
        let title = VStack(alignment: .leading, spacing: 2) {
            Text("Workback Planner")
                .font(.title2.weight(.semibold))
                .foregroundStyle(theme.foreground)
            Text("Fits tasks into \(model.week?.settings.dayHours ?? 8)h days, around meetings")
                .font(.caption)
                .foregroundStyle(theme.mutedForeground)
        }
        return ViewThatFits(in: .horizontal) {
            HStack(alignment: .center, spacing: ShelfwakeSpacing.sm) { title; Spacer(minLength: ShelfwakeSpacing.sm); modeAndSummary }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) { title; modeAndSummary }
        }
    }

    private var modeAndSummary: some View {
        HStack(spacing: ShelfwakeSpacing.sm) {
            Picker("Mode", selection: Binding(
                get: { model.workback.mode },
                set: { next in
                    guard model.workback.mode != next else { return }
                    model.workback.mode = next
                    model.markWorkbackDirty()
                    Task { await model.recomputeWorkback() }
                }
            )) {
                Text("Workback").tag("workback")
                Text("Forward").tag("forward")
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(maxWidth: 180)

            if let computed = model.workback.computed {
                HStack(spacing: 4) {
                    Text(model.workback.mode == "workback" ? "Start by:" : "Finish by:").foregroundStyle(theme.mutedForeground)
                    Text(computed.finishDate).fontWeight(.semibold).foregroundStyle(theme.foreground).monospacedDigit()
                    if !computed.lateTasks.isEmpty {
                        Text("· \(computed.lateTasks.count) late").fontWeight(.semibold).foregroundStyle(theme.danger).monospacedDigit()
                    }
                }
                .font(.caption)
            }
        }
    }

    @ViewBuilder
    private var lateWarningBanner: some View {
        if let lateIds = model.workback.computed?.lateTasks, !lateIds.isEmpty {
            let names = lateIds.compactMap { id in model.workback.tasks.first(where: { $0.id == id })?.name }
            HStack(spacing: ShelfwakeSpacing.xs) {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(theme.danger)
                Text("Schedule runs past today for \(KuroFormatters.countLabel(lateIds.count, "step")): \(names.joined(separator: ", "))")
                    .font(.caption)
                    .foregroundStyle(theme.foreground)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, ShelfwakeSpacing.sm)
            .padding(.vertical, ShelfwakeSpacing.xs)
            .background(theme.dangerSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous).stroke(theme.danger.opacity(0.35), lineWidth: 1))
        }
    }

    private var controlsCard: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
            planBar
            datesRow
            addStepBar
        }
        .padding(theme.cardPadding)
        .workbackCard(theme, radius: ShelfwakeRadius.lg)
    }

    private var planBar: some View {
        let picker = Picker("Saved Plans", selection: Binding(
            get: { model.workback.activeId ?? "__new__" },
            set: { nextId in
                if nextId == "__new__" {
                    Task { await model.newWorkbackPlan() }
                } else if let plan = model.workback.plans.first(where: { $0.id == nextId }) {
                    Task { await model.selectWorkbackPlan(plan) }
                }
            }
        )) {
            if model.workback.activeId == nil { Text("Unsaved draft").tag("__new__") }
            ForEach(model.workback.plans) { Text($0.name).tag($0.id) }
        }
        .pickerStyle(.menu)
        .labelsHidden()
        .frame(maxWidth: 190)

        let nameField = TextField("Plan name…", text: Binding(
            get: { model.workback.planName },
            set: { model.workback.planName = $0; model.markWorkbackDirty() }
        ))
        .workbackInput(theme)
        .frame(minWidth: 120, maxWidth: .infinity)

        return ViewThatFits(in: .horizontal) {
            HStack(spacing: ShelfwakeSpacing.xs) { picker; nameField; planActionButtons }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                HStack(spacing: ShelfwakeSpacing.xs) { picker; nameField }
                HStack(spacing: ShelfwakeSpacing.xs) {
                    planActionButtons
                }
            }
        }
    }

    @ViewBuilder
    private var planActionButtons: some View {
        Button("New Plan") { Task { await model.newWorkbackPlan() } }
            .buttonStyle(.bordered).controlSize(.small)
        Button("Save Plan") { Task { _ = await model.persistCurrentWorkbackPlan() } }
            .buttonStyle(.bordered).controlSize(.small).disabled(model.workback.busy)
        Button("Schedule to Week") {
            Task {
                await model.recomputeWorkback()
                showSchedulePreview = true
            }
        }
            .buttonStyle(.borderedProminent).tint(theme.primary).controlSize(.small)
            .disabled(model.workback.busy || model.workback.tasks.isEmpty)
        Button("Delete Plan", role: .destructive) { Task { await model.deleteWorkbackPlan() } }
            .buttonStyle(.bordered).controlSize(.small)
            .disabled(model.workback.busy || model.workback.activeId == nil)
    }

    private var datesRow: some View {
        let anchorControl = HStack(spacing: 6) {
            Text(model.workback.mode == "workback" ? "Target deadline" : "Start date")
                .font(.caption).foregroundStyle(theme.mutedForeground)
            TextField("YYYY-MM-DD", text: $anchorInput)
                .font(.caption.monospaced())
                .workbackInput(theme)
                .frame(width: 108)
                .onChange(of: anchorInput) { _, next in
                    let trimmed = next.trimmingCharacters(in: .whitespacesAndNewlines)
                    if trimmed.count == 10, WeekDateHelpers.parseIsoUTC(trimmed) != nil, trimmed != model.workback.anchorDate {
                        model.workback.anchorDate = trimmed
                        model.markWorkbackDirty()
                        Task { await model.recomputeWorkback() }
                    }
                }
            if WeekDateHelpers.parseIsoUTC(model.workback.anchorDate) != nil {
                DatePicker("Anchor", selection: Binding(
                    get: { WeekDateHelpers.parseIsoUTC(model.workback.anchorDate) ?? Date() },
                    set: { date in
                        let iso = WeekDateHelpers.formatIsoUTC(date)
                        guard iso != model.workback.anchorDate else { return }
                        anchorInput = iso
                        model.workback.anchorDate = iso
                        model.markWorkbackDirty()
                        Task { await model.recomputeWorkback() }
                    }
                ), displayedComponents: .date)
                .labelsHidden().datePickerStyle(.compact)
                .environment(\.timeZone, TimeZone(secondsFromGMT: 0) ?? .gmt)
            }
        }

        let holidaysControl = HStack(spacing: 6) {
            Text("Holidays").font(.caption).foregroundStyle(theme.mutedForeground)
            TextField("YYYY-MM-DD, YYYY-MM-DD", text: Binding(
                get: { model.workback.holidaysRaw },
                set: {
                    model.workback.holidaysRaw = $0
                    model.markWorkbackDirty()
                    Task { await model.recomputeWorkback() }
                }
            ))
            .font(.caption.monospaced())
            .workbackInput(theme)
        }

        return ViewThatFits(in: .horizontal) {
            HStack(spacing: ShelfwakeSpacing.sm) { anchorControl; holidaysControl }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) { anchorControl; holidaysControl }
        }
    }

    private var addStepBar: some View {
        let nameField = TextField("Add step name…", text: $model.workback.newName)
            .workbackInput(theme)
            .onSubmit { Task { await model.addWorkbackTask() } }
        let hoursField = HStack(spacing: 4) {
            TextField("4", text: $model.workback.newHours)
                .multilineTextAlignment(.trailing).monospacedDigit()
                .workbackInput(theme).frame(width: 44)
            Text("h").font(.caption).foregroundStyle(theme.mutedForeground)
        }
        let depPicker = Picker("Depends on", selection: $model.workback.newDep) {
            Text("No dependency").tag("")
            ForEach(model.workback.tasks) { Text("After: \($0.name)").tag($0.id) }
        }
        .pickerStyle(.menu).labelsHidden()
        let addBtn = Button("Add") { Task { await model.addWorkbackTask() } }
            .buttonStyle(.bordered).controlSize(.small)
            .disabled(model.workback.newName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

        return ViewThatFits(in: .horizontal) {
            HStack(spacing: ShelfwakeSpacing.xs) { nameField; hoursField; depPicker; addBtn }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                nameField
                HStack(spacing: ShelfwakeSpacing.xs) { hoursField; depPicker; Spacer(minLength: 0); addBtn }
            }
        }
    }

    @ViewBuilder
    private var timelineSection: some View {
        if let bounds = model.workback.timelineBounds {
            HStack {
                Text("Timeline: \(bounds.minIso)")
                Spacer()
                Text(KuroFormatters.countLabel(bounds.spanDays, "calendar day"))
            }
            .font(.caption).foregroundStyle(theme.mutedForeground).monospacedDigit()
        }

        if model.workback.tasks.isEmpty {
            VStack(spacing: ShelfwakeSpacing.xs) {
                KuroPupView(mood: .puzzled, width: 48)
                Text("Add a step to compute a schedule.").font(.caption).foregroundStyle(theme.mutedForeground)
            }
            .frame(maxWidth: .infinity).padding(ShelfwakeSpacing.lg)
            .workbackCard(theme, radius: ShelfwakeRadius.lg)
        } else {
            let scheduledMap = computedById
            let stepMap = model.workback.stepByKey
            let bounds = model.workback.timelineBounds
            LazyVStack(spacing: ShelfwakeSpacing.xs) {
                ForEach(model.workback.tasks) { task in
                    WorkbackTaskRow(
                        task: task,
                        allTasks: model.workback.tasks,
                        scheduled: scheduledMap[task.id],
                        savedStep: stepMap[task.id],
                        timelineBounds: bounds,
                        onUpdateHours: { h in Task { await model.updateWorkbackTaskHours(id: task.id, hours: h) } },
                        onUpdateDep: { d in Task { await model.updateWorkbackTaskDep(id: task.id, depId: d) } },
                        onRemove: { Task { await model.removeWorkbackTask(id: task.id) } },
                        onOpenWeek: { ws in Task { await model.openWeek(ws) } },
                        onOpenBacklog: { Task { await model.selectView(.backlog) } }
                    )
                }
            }
        }
    }
}

private struct WorkbackTaskRow: View {
    @Environment(\.kuroTheme) private var theme
    let task: WorkbackTaskInput
    let allTasks: [WorkbackTaskInput]
    let scheduled: ScheduledTask?
    let savedStep: SavedWorkbackStep?
    let timelineBounds: (minIso: String, spanDays: Int)?
    let onUpdateHours: (Int64) -> Void
    let onUpdateDep: (String) -> Void
    let onRemove: () -> Void
    let onOpenWeek: (String) -> Void
    let onOpenBacklog: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .center, spacing: ShelfwakeSpacing.sm) {
                    summaryBlock; Spacer(minLength: ShelfwakeSpacing.xs); controlsBlock
                }
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) { summaryBlock; controlsBlock }
            }
            if let scheduled, let bounds = timelineBounds {
                timelineBar(scheduled: scheduled, bounds: bounds)
            }
        }
        .padding(theme.cardPadding)
        .workbackCard(theme, radius: ShelfwakeRadius.md)
    }

    private var summaryBlock: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Text(task.name).font(.subheadline.weight(.semibold)).foregroundStyle(theme.foreground)
                if scheduled?.late == true {
                    pill("Late warning", fg: theme.danger, bg: theme.dangerSoft, border: nil)
                }
                linkedStatusChip
            }
            Text(scheduled.map { "\($0.startDate) → \($0.endDate) (\($0.workingDaysUsed)d)" } ?? "\(task.estimateHours)h")
                .font(.caption).foregroundStyle(theme.mutedForeground).monospacedDigit()
        }
    }

    @ViewBuilder
    private var linkedStatusChip: some View {
        if savedStep?.linkedDone == true {
            pill("Done", fg: theme.foreground, bg: theme.successSoft, border: theme.success.opacity(0.4))
        } else if let blockId = savedStep?.linkedBlockId, !blockId.isEmpty, let ws = savedStep?.linkedWeekStart {
            if ws == "backlog" || ws == "icebox" || ws == "1970-01-05" {
                Button(action: onOpenBacklog) {
                    pill("Parked in Backlog", fg: theme.primary, bg: theme.primarySoft, border: theme.primaryTintBorder)
                }.buttonStyle(.plain)
            } else {
                let day = savedStep?.linkedDayKey?.shortLabel ?? ""
                let displayDate = savedStep?.linkedDayKey.flatMap { WeekDateHelpers.dateIso(weekStart: ws, dayKey: $0) } ?? ws
                Button { onOpenWeek(ws) } label: {
                    pill(day.isEmpty ? "Scheduled · \(displayDate)" : "Scheduled · \(displayDate) (\(day))", fg: theme.primary, bg: theme.primarySoft, border: theme.primaryTintBorder)
                }.buttonStyle(.plain)
            }
        } else {
            pill("Unscheduled", fg: theme.mutedForeground, bg: theme.elevated, border: theme.border)
        }
    }

    private func pill(_ text: String, fg: Color, bg: Color, border: Color?) -> some View {
        Text(text)
            .font(.caption2.weight(.semibold)).foregroundStyle(fg)
            .padding(.horizontal, 7).padding(.vertical, 2)
            .background(bg, in: Capsule())
            .overlay(Capsule().stroke(border ?? .clear, lineWidth: border == nil ? 0 : 1))
    }

    private var controlsBlock: some View {
        let validDeps = allTasks.filter { !wouldCreateCycle(taskId: task.id, candidateDepId: $0.id, tasks: allTasks) }
        return HStack(spacing: ShelfwakeSpacing.xs) {
            Stepper(value: Binding(get: { Int(task.estimateHours) }, set: { onUpdateHours(Int64(max(1, $0))) }), in: 1...240) {
                Text("\(task.estimateHours)h").font(.caption.monospacedDigit()).foregroundStyle(theme.foreground)
                    .frame(minWidth: 28, alignment: .trailing)
            }
            .controlSize(.small)

            Picker("Dependency", selection: Binding(get: { task.dependsOn.first ?? "" }, set: { onUpdateDep($0) })) {
                Text("No dep").tag("")
                ForEach(validDeps) { Text("After: \($0.name)").tag($0.id) }
            }
            .pickerStyle(.menu).labelsHidden()

            Button(role: .destructive, action: onRemove) {
                Image(systemName: "xmark").font(.caption.weight(.semibold)).foregroundStyle(theme.danger)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Remove \(task.name)")
        }
    }

    private func timelineBar(scheduled: ScheduledTask, bounds: (minIso: String, spanDays: Int)) -> some View {
        let span = max(1, bounds.spanDays)
        let offsetDays = max(0, WeekDateHelpers.diffDays(bounds.minIso, scheduled.startDate))
        let durDays = max(1, WeekDateHelpers.diffDays(scheduled.startDate, scheduled.endDate) + 1)
        let widthFrac = min(1.0, max(0.04, Double(durDays) / Double(span)))
        let leftFrac = min(1.0 - widthFrac, max(0.0, Double(offsetDays) / Double(span)))
        return GeometryReader { geo in
            let trackW = max(1, geo.size.width)
            let barW = max(8, trackW * widthFrac)
            let barX = min(trackW - barW, trackW * leftFrac)
            ZStack(alignment: .leading) {
                Capsule().fill(theme.panel)
                Capsule().fill(scheduled.late ? theme.danger : theme.primary).frame(width: barW).offset(x: barX)
            }
        }
        .frame(height: 8)
        .accessibilityHidden(true)
    }
}

private extension View {
    func workbackCard(_ theme: KuroTheme, radius: CGFloat) -> some View {
        self
            .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: radius, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: radius, style: .continuous).stroke(theme.border, lineWidth: 1))
    }

    func workbackInput(_ theme: KuroTheme) -> some View {
        self
            .textFieldStyle(.plain)
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous).stroke(theme.border, lineWidth: 1))
    }
}

private func wouldCreateCycle(taskId: String, candidateDepId: String, tasks: [WorkbackTaskInput]) -> Bool {
    guard !candidateDepId.isEmpty else { return false }
    if candidateDepId == taskId { return true }
    let depsById = Dictionary(uniqueKeysWithValues: tasks.map { ($0.id, $0.dependsOn) })
    var visited: Set<String> = []
    var queue: [String] = [candidateDepId]
    while let cur = queue.first {
        queue.removeFirst()
        if cur == taskId { return true }
        guard visited.insert(cur).inserted else { continue }
        for next in depsById[cur] ?? [] where !visited.contains(next) {
            queue.append(next)
        }
    }
    return false
}
