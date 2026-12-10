import Shelfwake
import SwiftUI

/// Week grid toolbar: week navigation (also drop targets for moving a block one week), undo and
/// redo, and week actions. Reflows across three layouts as width shrinks.
struct WeekGridToolbar: View {
    @Environment(\.kuroTheme) private var theme
    @Environment(WeekGridKeyboardNav.self) private var nav: WeekGridKeyboardNav?
    let model: AppModel

    @State private var prevTargeted = false
    @State private var nextTargeted = false

    var body: some View {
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
                    rolloverButton
                    syncButton
                }
                HStack(spacing: 6) {
                    importExportButtons
                    optionalWeekButtons
                }
            }
        }
    }

    private var navigationCluster: some View {
        HStack(spacing: 6) {
            toolbarButton("Prev", help: "Previous week. Drop an item here to move it back a week") {
                Task { await model.shiftWeek(-1) }
            }
            .kuroDropHighlight(prevTargeted, theme: theme)
            .kuroBlockDropTarget(isTargeted: { prevTargeted = $0 }) { payload in
                moveToAdjacentWeek(payload, delta: -1)
            }
            toolbarButton("Today") { Task { await model.jumpToday() } }
            toolbarButton("Next", help: "Next week. Drop an item here to move it forward a week") {
                Task { await model.shiftWeek(1) }
            }
            .kuroDropHighlight(nextTargeted, theme: theme)
            .kuroBlockDropTarget(isTargeted: { nextTargeted = $0 }) { payload in
                moveToAdjacentWeek(payload, delta: 1)
            }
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

    private var weekHasEvents: Bool {
        model.week?.days.contains { bucket in
            bucket.dayKey != .notes && bucket.blocks.contains { $0.kind == .event }
        } ?? false
    }

    private var weekActionsCluster: some View {
        HStack(spacing: 6) {
            rolloverButton
            syncButton
            importExportButtons
            optionalWeekButtons
        }
    }

    private var rolloverButton: some View {
        toolbarButton(
            "Bring Unfinished Tasks",
            help: "Move unfinished tasks from last week into this week"
        ) { Task { await model.triggerRollover() } }
    }

    private var syncButton: some View {
        toolbarButton(model.calendarSyncInFlight ? "Syncing…" : "Sync Calendar", disabled: model.calendarSyncInFlight) {
            Task { await model.syncCalendar() }
        }
    }

    @ViewBuilder
    private var importExportButtons: some View {
        toolbarButton("Import Calendar File", help: "Import meetings from an .ics calendar file") {
            Task { await model.importIcs() }
        }
        toolbarButton("Export Review") { Task { await model.exportReview() } }
    }

    @ViewBuilder
    private var optionalWeekButtons: some View {
        if weekHasEvents {
            toolbarButton("Prep Meetings", help: "Add a 15-minute prep task before each meeting") {
                model.openModal(.prepMeetings)
            }
        }
        if model.todayDayKey == .weekend && model.isViewingCurrentWeek {
            toolbarButton("Start Next Week", help: "Move unfinished tasks into next week") {
                Task { await model.startNextWeek() }
            }
        }
    }

    private var toolbarDivider: some View {
        Rectangle()
            .fill(theme.input)
            .frame(width: 1, height: 18)
            .accessibilityHidden(true)
    }

    private func moveToAdjacentWeek(_ payload: KuroBlockDragPayload, delta: Int64) -> Bool {
        nav?.draggingBlockId = nil
        prevTargeted = false
        nextTargeted = false
        let base = model.week?.startDate ?? model.weekStart
        guard !base.isEmpty, let target = try? model.store.shiftWeekStartDate(base, deltaWeeks: delta),
              let request = KuroDropRouting.adjacentWeek(payload, targetWeekStart: target) else { return false }
        let toast = delta < 0 ? "Moved to previous week" : "Moved to next week"
        Task { await model.placeBlock(request, successToast: toast) }
        return true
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
}
