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
            Task { await model.syncWorkbackOnRevisionChange() }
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
            Text("Workback")
                .font(.title2.weight(.semibold))
                .foregroundStyle(theme.foreground)
            Text("Plan backward from a deadline · fits each step into \(model.week?.settings.dayHours ?? 8)h days around your meetings")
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
        if !(model.week?.settings.obsidianDir ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            Button("Import Outline…") { Task { await model.pickAndImportObsidianOutline() } }
                .buttonStyle(.bordered).controlSize(.small)
                .disabled(model.workback.busy)
                .accessibilityLabel("Import Obsidian outline")
        }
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
            Text(model.workback.mode == "workback" ? "Due date" : "Start date")
                .font(.caption).foregroundStyle(theme.mutedForeground)
            TextField("YYYY-MM-DD", text: $anchorInput)
                .font(.caption.monospaced())
                .workbackInput(theme)
                .frame(width: 108)
                .accessibilityLabel(model.workback.mode == "workback" ? "Due date" : "Start date")
                .onChange(of: anchorInput) { _, next in
                    let trimmed = next.trimmingCharacters(in: .whitespacesAndNewlines)
                    if trimmed.count == 10, WeekDateHelpers.parseIsoUTC(trimmed) != nil, trimmed != model.workback.anchorDate {
                        model.workback.anchorDate = trimmed
                        model.markWorkbackDirty()
                        Task { await model.recomputeWorkback() }
                    }
                }
            if WeekDateHelpers.parseIsoUTC(model.workback.anchorDate) != nil {
                DatePicker(model.workback.mode == "workback" ? "Due date" : "Start date", selection: Binding(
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
            Text("Days off").font(.caption).foregroundStyle(theme.mutedForeground)
            TextField("e.g. 2026-12-25", text: Binding(
                get: { model.workback.holidaysRaw },
                set: {
                    model.workback.holidaysRaw = $0
                    model.markWorkbackDirty()
                    Task { await model.recomputeWorkback() }
                }
            ))
            .font(.caption.monospaced())
            .workbackInput(theme)
            .accessibilityLabel("Days off or holidays")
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
        let depPicker = Picker("Starts after", selection: $model.workback.newDep) {
            Text("Starts anytime").tag("")
            ForEach(model.workback.tasks) { Text("After: \($0.name)").tag($0.id) }
        }
        .pickerStyle(.menu).labelsHidden()
        .accessibilityLabel("Starts after step")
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
            VStack(spacing: ShelfwakeSpacing.sm) {
                KuroPupView(mood: .puzzled, width: 52)
                Text("Plan backward from a deadline. Pick a due date and Kuro Fetch fits each step around your meetings.")
                    .font(.system(size: 13.5, weight: .medium))
                    .foregroundStyle(theme.foreground)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 440)
                Text("Name your plan, choose a due date above, then add your first step.")
                    .font(.caption)
                    .foregroundStyle(theme.mutedForeground)
                    .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity)
            .padding(ShelfwakeSpacing.xl)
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
                        onRename: { name in Task { await model.renameWorkbackTask(id: task.id, name: name) } },
                        onUpdateHours: { h in Task { await model.updateWorkbackTaskHours(id: task.id, hours: h) } },
                        onToggleDep: { d in Task { await model.toggleWorkbackTaskDep(id: task.id, depId: d) } },
                        onRemove: { Task { await model.removeWorkbackTask(id: task.id) } },
                        onOpenWeek: { ws in Task { await model.openWeek(ws) } },
                        onOpenBacklog: { Task { await model.selectView(.backlog) } }
                    )
                }
            }
        }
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
