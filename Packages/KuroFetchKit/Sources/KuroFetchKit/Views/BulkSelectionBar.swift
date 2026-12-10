import Shelfwake
import SwiftUI

public struct BulkSelectionBar: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel
    public let includeBacklogAction: Bool
    public let schedulingInBacklog: Bool

    public init(model: AppModel, includeBacklogAction: Bool = true, schedulingInBacklog: Bool = false) {
        self.model = model
        self.includeBacklogAction = includeBacklogAction
        self.schedulingInBacklog = schedulingInBacklog
    }

    private var activeGoals: [KuroGoal] {
        (model.week?.goals ?? []).filter { !$0.archived }
    }

    private var count: Int {
        model.selectedBlockIds.count
    }

    public var body: some View {
        HStack(spacing: ShelfwakeSpacing.xs) {
            Text(count == 0 ? "Select items…" : "\(KuroFormatters.countLabel(count, "item")) selected")
                .font(.system(size: 12.5, weight: .semibold))
                .foregroundStyle(theme.foreground)
                .monospacedDigit()

            Spacer(minLength: ShelfwakeSpacing.xs)

            Menu("Move…") {
                ForEach(DayKey.all) { day in
                    Button(day.label) {
                        Task {
                            if schedulingInBacklog {
                                await model.scheduleSelectedToCurrentWeek(day: day)
                            } else {
                                await model.applyBulkAction(.moveToDay(dayKey: day))
                            }
                        }
                    }
                }
            }
            .controlSize(.small)
            .disabled(count == 0)
            .accessibilityLabel("Move selected items to day")

            Menu("Goal…") {
                ForEach(activeGoals) { goal in
                    Button(goal.name) {
                        Task { await model.applyBulkAction(.setGoal(goalId: goal.id)) }
                    }
                }
                Divider()
                Button("Clear goal") {
                    Task { await model.applyBulkAction(.setGoal(goalId: nil)) }
                }
            }
            .controlSize(.small)
            .disabled(count == 0)
            .accessibilityLabel("Assign goal to selected items")

            Button("Mark Done") {
                Task { await model.applyBulkAction(.setDone(done: true)) }
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .disabled(count == 0)
            .accessibilityLabel("Mark selected items done")

            if includeBacklogAction {
                Button("Backlog") {
                    Task { await model.applyBulkAction(.moveToBacklog) }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(count == 0)
                .accessibilityLabel("Move selected items to Backlog")
            }

            Button("Delete", role: .destructive) {
                Task { await model.applyBulkAction(.delete) }
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .disabled(count == 0)
            .accessibilityLabel("Delete selected items")

            Button("Clear") {
                model.clearSelection()
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityLabel("Clear selection and exit select mode")
        }
        .padding(.horizontal, ShelfwakeSpacing.md)
        .padding(.vertical, ShelfwakeSpacing.xs)
        .background(theme.elevated, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous)
                .stroke(theme.primaryTintBorder, lineWidth: 1)
        )
        .shadow(color: Color.black.opacity(0.18), radius: 14, y: 4)
    }
}
