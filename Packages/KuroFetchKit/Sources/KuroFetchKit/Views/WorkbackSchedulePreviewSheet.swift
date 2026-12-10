import Foundation
import Shelfwake
import SwiftUI

public struct WorkbackSchedulePreviewSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel
    @Binding public var isPresented: Bool

    public init(model: AppModel, isPresented: Binding<Bool>) {
        self.model = model
        self._isPresented = isPresented
    }

    private var computedTasks: [ScheduledTask] {
        model.workback.computed?.tasks ?? []
    }

    private var stepByKey: [String: SavedWorkbackStep] {
        model.workback.stepByKey
    }

    private var unscheduledCount: Int {
        computedTasks.filter { stepByKey[$0.id]?.linkedBlockId == nil }.count
    }

    private var scheduledAlreadyCount: Int {
        max(0, computedTasks.count - unscheduledCount)
    }

    private var groupedByWeek: [(weekStart: String, tasks: [ScheduledTask])] {
        var order: [String] = []
        var groups: [String: [ScheduledTask]] = [:]
        for task in computedTasks {
            let ws = WeekDateHelpers.mondayOf(iso: task.startDate)
            if groups[ws] == nil {
                order.append(ws)
                groups[ws] = []
            }
            groups[ws, default: []].append(task)
        }
        return order.sorted().map { (weekStart: $0, tasks: groups[$0] ?? []) }
    }

    public var body: some View {
        KuroSheetContainer(
            title: "Schedule Workback Preview",
            closeDisabled: model.workback.busy,
            maxWidth: 620,
            onClose: { isPresented = false }
        ) {
            summaryBanner

            if computedTasks.isEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .puzzled, width: 42)
                    Text("No scheduled steps could be computed yet. Check your anchor date and estimates.")
                        .font(.system(size: 12.5))
                        .foregroundStyle(theme.mutedForeground)
                }
            } else {
                ForEach(groupedByWeek, id: \.weekStart) { group in
                    VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                        Text("Week of \(WeekDateHelpers.formatMonthDayRange(startIso: group.weekStart))")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(theme.mutedForeground)

                        ForEach(group.tasks) { task in
                            stepPreviewRow(task)
                        }
                    }
                }
            }
        } footer: {
            KuroSecondaryActionButton("Cancel", disabled: model.workback.busy) {
                isPresented = false
            }
            KuroPrimaryActionButton(
                model.workback.busy ? "Scheduling…" : "Confirm & Schedule",
                disabled: model.workback.busy || computedTasks.isEmpty || unscheduledCount == 0
            ) {
                Task {
                    await model.scheduleWorkbackToWeek()
                    isPresented = false
                }
            }
        }
    }

    private var summaryBanner: some View {
        let lateCount = model.workback.computed?.lateTasks.count ?? 0
        let name = model.workback.planName.trimmingCharacters(in: .whitespacesAndNewlines)
        return VStack(alignment: .leading, spacing: 4) {
            Text(name.isEmpty ? "Untitled Workback Plan" : name)
                .font(.system(size: 13.5, weight: .semibold))
                .foregroundStyle(theme.foreground)
            HStack(spacing: ShelfwakeSpacing.sm) {
                Text("\(KuroFormatters.countLabel(unscheduledCount, "new step")) to schedule")
                    .foregroundStyle(theme.primary)
                if scheduledAlreadyCount > 0 {
                    Text("· \(scheduledAlreadyCount) already linked")
                        .foregroundStyle(theme.mutedForeground)
                }
                if lateCount > 0 {
                    Text("· \(lateCount) late")
                        .foregroundStyle(theme.danger)
                }
            }
            .font(.system(size: 12, weight: .medium))
        }
        .padding(ShelfwakeSpacing.sm)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.md).stroke(theme.border, lineWidth: 1))
    }

    private func stepPreviewRow(_ task: ScheduledTask) -> some View {
        let linked = stepByKey[task.id]?.linkedBlockId != nil
        return HStack(spacing: ShelfwakeSpacing.sm) {
            VStack(alignment: .leading, spacing: 2) {
                Text(task.name)
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(theme.foreground)
                Text("\(task.startDate) -> \(task.endDate) · \(task.estimateHours)h · \(KuroFormatters.countLabel(task.workingDaysUsed, "workday"))")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(theme.mutedForeground)
            }
            Spacer(minLength: ShelfwakeSpacing.xs)
            if linked {
                statusPill("Already scheduled", fg: theme.success, bg: theme.successSoft)
            } else if task.late {
                statusPill("Late", fg: theme.danger, bg: theme.dangerSoft)
            } else {
                statusPill("Will schedule", fg: theme.primary, bg: theme.primarySoft)
            }
        }
        .padding(.horizontal, ShelfwakeSpacing.sm)
        .padding(.vertical, 6)
        .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
    }

    private func statusPill(_ text: String, fg: Color, bg: Color) -> some View {
        Text(text)
            .font(.system(size: 10.5, weight: .semibold))
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(bg, in: Capsule())
            .foregroundStyle(fg)
    }
}
