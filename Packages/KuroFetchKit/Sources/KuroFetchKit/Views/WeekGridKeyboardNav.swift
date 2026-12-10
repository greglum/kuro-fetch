import Shelfwake
import SwiftUI
#if canImport(AppKit) && !targetEnvironment(macCatalyst)
import AppKit
#endif

/// Keyboard focus for the week grid: one focused column and block, plus the editors that must
/// keep their keystrokes. Rows and cards read it from the environment.
@MainActor
@Observable
final class WeekGridKeyboardNav {
    static let columnOrder: [DayKey] = [.mon, .tue, .wed, .thu, .fri, .weekend, .notes]

    var focusedDay: DayKey?
    var focusedBlockId: String?
    /// Row that should begin inline editing (set by `e`, consumed by the row).
    var pendingEditBlockId: String?
    /// Row that should show the dated Move popover (set by `m`).
    var movePopoverBlockId: String?
    /// Row whose inline editor is open.
    var editingBlockId: String?
    /// Day cards whose quick-add field holds focus.
    var activeQuickAddDays: Set<DayKey> = []
    /// Block being dragged from the grid, so rows can show the insertion line only where it fits.
    var draggingBlockId: String?

    var isTextEntryActive: Bool {
        editingBlockId != nil || !activeQuickAddDays.isEmpty
    }

    /// Blocks in a column, in the order the card draws them: events first, then the rest.
    static func columnBlocks(_ week: WeekView, day: DayKey) -> [KuroBlock] {
        let blocks = week.bucket(for: day).blocks
        return blocks.filter { $0.kind == .event } + blocks.filter { $0.kind != .event }
    }

    /// The reorder section a block belongs to inside its card.
    static func sameSection(_ a: BlockKind, _ b: BlockKind) -> Bool {
        (a == .event) == (b == .event)
    }

    /// True when an AppKit text view (field editor or TextEditor) holds keyboard focus.
    static var appKitTextHasFocus: Bool {
        #if canImport(AppKit) && !targetEnvironment(macCatalyst)
        return NSApp?.keyWindow?.firstResponder is NSText
        #else
        return false
        #endif
    }

    func clearIfMissing(in week: WeekView) {
        guard let id = focusedBlockId else { return }
        if !week.days.contains(where: { $0.blocks.contains { $0.id == id } }) {
            focusedBlockId = nil
        }
    }

    /// Left/Right: next column, keeping the row index where possible.
    func moveColumn(_ delta: Int, week: WeekView, fallback: DayKey) {
        let order = Self.columnOrder
        guard let current = focusedDay, let idx = order.firstIndex(of: current) else {
            focus(day: fallback, index: 0, week: week)
            return
        }
        let rowIndex = focusedBlockId.flatMap { id in Self.columnBlocks(week, day: current).firstIndex { $0.id == id } } ?? 0
        let next = order[min(max(idx + delta, 0), order.count - 1)]
        focus(day: next, index: rowIndex, week: week)
    }

    /// Up/Down: previous or next block in the focused column, clamped at the ends.
    func moveRow(_ delta: Int, week: WeekView, fallback: DayKey) {
        guard let day = focusedDay else {
            focus(day: fallback, index: 0, week: week)
            return
        }
        let blocks = Self.columnBlocks(week, day: day)
        guard !blocks.isEmpty else { focusedBlockId = nil; return }
        let current = focusedBlockId.flatMap { id in blocks.firstIndex { $0.id == id } }
        let next = current.map { $0 + delta } ?? (delta > 0 ? 0 : blocks.count - 1)
        focusedBlockId = blocks[min(max(next, 0), blocks.count - 1)].id
    }

    private func focus(day: DayKey, index: Int, week: WeekView) {
        focusedDay = day
        let blocks = Self.columnBlocks(week, day: day)
        focusedBlockId = blocks.isEmpty ? nil : blocks[min(index, blocks.count - 1)].id
    }

    func focusedBlock(in week: WeekView) -> KuroBlock? {
        guard let id = focusedBlockId else { return nil }
        return week.days.lazy.flatMap(\.blocks).first { $0.id == id }
    }
}

/// Dated destinations for the keyboard `m` command. A popover, because a SwiftUI `Menu` cannot be
/// opened from code.
struct KeyboardMovePopover: View {
    @Environment(\.kuroTheme) private var theme
    let model: AppModel
    let block: KuroBlock
    let onDone: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("Move \(KuroMarkdownParser.plainText(from: block.textMd))")
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(theme.foreground)
                .lineLimit(1)
                .padding(.bottom, 4)
            ForEach(DayKey.all) { day in
                let label = MoveBlockCapacity.destinationLabel(for: day, week: model.week, todayIso: model.todayIso)
                row(label, current: day == block.dayKey) {
                    Task {
                        let targetWeek = model.week?.startDate ?? model.weekStart
                        guard !targetWeek.isEmpty else { return }
                        await model.placeBlock(PlaceBlockRequest(
                            blockId: block.id,
                            expectedWeekId: block.weekId,
                            expectedDayKey: block.dayKey,
                            targetWeekStart: targetWeek,
                            targetDay: day
                        ))
                    }
                }
            }
            Divider().padding(.vertical, 2)
            row("Next Week (Mon)") {
                Task {
                    let base = model.week?.startDate ?? model.weekStart
                    guard !base.isEmpty else { return }
                    do {
                        let nextWeek = try model.store.shiftWeekStartDate(base, deltaWeeks: 1)
                        await model.placeBlock(
                            PlaceBlockRequest(
                                blockId: block.id,
                                expectedWeekId: block.weekId,
                                expectedDayKey: block.dayKey,
                                targetWeekStart: nextWeek,
                                targetDay: .mon
                            ),
                            successToast: "Moved to Next Week (\(WeekDateHelpers.formatShortDate(nextWeek)))"
                        )
                    } catch {
                        model.showNotice(error.localizedDescription)
                    }
                }
            }
            row("Send to Backlog") {
                Task {
                    await model.placeBlock(
                        PlaceBlockRequest(
                            blockId: block.id,
                            expectedWeekId: block.weekId,
                            expectedDayKey: block.dayKey,
                            targetWeekStart: "backlog",
                            targetDay: .notes
                        ),
                        successToast: "Moved to Backlog"
                    )
                }
            }
        }
        .padding(ShelfwakeSpacing.sm)
        .frame(minWidth: 240, alignment: .leading)
    }

    private func row(_ title: String, current: Bool = false, action: @escaping () -> Void) -> some View {
        Button {
            onDone()
            action()
        } label: {
            HStack {
                Text(title).font(.system(size: 12.5))
                Spacer(minLength: 8)
                if current {
                    Image(systemName: "checkmark").font(.system(size: 11, weight: .semibold)).accessibilityHidden(true)
                }
            }
            .foregroundStyle(current ? theme.mutedForeground : theme.foreground)
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(current)
        .accessibilityLabel(current ? "\(title), current day" : "Move to \(title)")
    }
}
