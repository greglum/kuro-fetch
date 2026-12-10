import Shelfwake
import SwiftUI

struct WorkbackTaskRow: View {
    @Environment(\.kuroTheme) private var theme
    let task: WorkbackTaskInput
    let allTasks: [WorkbackTaskInput]
    let scheduled: ScheduledTask?
    let savedStep: SavedWorkbackStep?
    let timelineBounds: (minIso: String, spanDays: Int)?
    let onRename: (String) -> Void
    let onUpdateHours: (Int64) -> Void
    let onToggleDep: (String) -> Void
    let onRemove: () -> Void
    let onOpenWeek: (String) -> Void
    let onOpenBacklog: () -> Void

    @State private var nameDraft: String
    @FocusState private var nameFocused: Bool

    init(
        task: WorkbackTaskInput,
        allTasks: [WorkbackTaskInput],
        scheduled: ScheduledTask?,
        savedStep: SavedWorkbackStep?,
        timelineBounds: (minIso: String, spanDays: Int)?,
        onRename: @escaping (String) -> Void,
        onUpdateHours: @escaping (Int64) -> Void,
        onToggleDep: @escaping (String) -> Void,
        onRemove: @escaping () -> Void,
        onOpenWeek: @escaping (String) -> Void,
        onOpenBacklog: @escaping () -> Void
    ) {
        self.task = task
        self.allTasks = allTasks
        self.scheduled = scheduled
        self.savedStep = savedStep
        self.timelineBounds = timelineBounds
        self.onRename = onRename
        self.onUpdateHours = onUpdateHours
        self.onToggleDep = onToggleDep
        self.onRemove = onRemove
        self.onOpenWeek = onOpenWeek
        self.onOpenBacklog = onOpenBacklog
        _nameDraft = State(initialValue: task.name)
    }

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
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous).stroke(theme.border, lineWidth: 1))
        .onChange(of: task.name) { _, updated in
            if !nameFocused, nameDraft != updated {
                nameDraft = updated
            }
        }
    }

    private var summaryBlock: some View {
        let depNames = task.dependsOn.compactMap { id in allTasks.first(where: { $0.id == id })?.name }
        return VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                TextField("Step name", text: $nameDraft)
                    .textFieldStyle(.plain)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(theme.foreground)
                    .focused($nameFocused)
                    .onSubmit {
                        commitRename()
                        nameFocused = false
                    }
                    .onChange(of: nameFocused) { _, focused in
                        if !focused { commitRename() }
                    }
                    .accessibilityLabel("Step name \(task.name)")
                if scheduled?.late == true {
                    pill("Late warning", fg: theme.danger, bg: theme.dangerSoft, border: nil)
                }
                linkedStatusChip
            }
            HStack(spacing: 6) {
                Text(scheduled.map { "\($0.startDate) → \($0.endDate) (\($0.workingDaysUsed)d)" } ?? "\(task.estimateHours)h")
                    .font(.caption).foregroundStyle(theme.mutedForeground).monospacedDigit()
                if !depNames.isEmpty {
                    Text("· after \(depNames.joined(separator: ", "))")
                        .font(.caption)
                        .foregroundStyle(theme.mutedForeground)
                        .lineLimit(1)
                }
            }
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
        HStack(spacing: ShelfwakeSpacing.xs) {
            Stepper(value: Binding(get: { Int(task.estimateHours) }, set: { onUpdateHours(Int64(max(1, $0))) }), in: 1...999) {
                Text("\(task.estimateHours)h").font(.caption.monospacedDigit()).foregroundStyle(theme.foreground)
                    .frame(minWidth: 28, alignment: .trailing)
            }
            .controlSize(.small)

            Menu {
                if allTasks.count <= 1 {
                    Text("No other steps")
                } else {
                    ForEach(allTasks.filter { $0.id != task.id }) { candidate in
                        let selected = task.dependsOn.contains(candidate.id)
                        let blocked = !selected && AppModel.wouldCreateWorkbackCycle(
                            taskId: task.id,
                            candidateDepId: candidate.id,
                            tasks: allTasks
                        )
                        Button {
                            onToggleDep(candidate.id)
                        } label: {
                            Label(candidate.name, systemImage: selected ? "checkmark" : "circle")
                        }
                        .disabled(blocked)
                    }
                }
            } label: {
                Text(task.dependsOn.isEmpty ? "No deps" : "Deps (\(task.dependsOn.count))")
                    .font(.caption)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
            }
            .accessibilityLabel("Dependencies for \(task.name)")

            Button(role: .destructive, action: onRemove) {
                Image(systemName: "xmark").font(.caption.weight(.semibold)).foregroundStyle(theme.danger)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Remove \(task.name)")
        }
    }

    private func commitRename() {
        let trimmed = nameDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            nameDraft = task.name
            return
        }
        if trimmed != task.name {
            onRename(trimmed)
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
