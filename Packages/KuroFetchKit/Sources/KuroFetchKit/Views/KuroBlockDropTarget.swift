import Shelfwake
import SwiftUI

/// Where a dropped block lands for the navigation drop targets (Prev, Next, Backlog, This Week).
/// Nil means the drop is a no-op, for example a Backlog item dropped on Backlog.
@MainActor
enum KuroDropRouting {
    /// Prev/Next keep the source day; Backlog items have no day, so they land in Notes.
    static func adjacentWeek(_ payload: KuroBlockDragPayload, targetWeekStart: String) -> PlaceBlockRequest? {
        guard !targetWeekStart.isEmpty else { return nil }
        let day: DayKey = AppModel.isIceboxWeekStart(payload.sourceWeekId) ? .notes : payload.sourceDayKey
        return payload.placeRequest(targetWeekStart: targetWeekStart, targetDay: day)
    }

    static func backlog(_ payload: KuroBlockDragPayload) -> PlaceBlockRequest? {
        guard !AppModel.isIceboxWeekStart(payload.sourceWeekId) else { return nil }
        return payload.placeRequest(targetWeekStart: "icebox", targetDay: .notes)
    }

    /// `currentWeekId` is the current week's row id when known; blocks already there stay put.
    static func thisWeek(_ payload: KuroBlockDragPayload, currentWeekStart: String, currentWeekId: String?) -> PlaceBlockRequest? {
        guard !currentWeekStart.isEmpty else { return nil }
        if let currentWeekId, payload.sourceWeekId == currentWeekId { return nil }
        return payload.placeRequest(targetWeekStart: currentWeekStart, targetDay: .notes)
    }

    static func sidebarAcceptsDrops(_ view: KuroAppView) -> Bool {
        view == .backlog || view == .week
    }

    /// Backlog parks a dropped block; This Week pulls a Backlog or other-week block into Notes.
    static func sidebar(_ view: KuroAppView, payload: KuroBlockDragPayload, model: AppModel) -> (PlaceBlockRequest, String)? {
        switch view {
        case .backlog:
            return backlog(payload).map { ($0, "Moved to Backlog") }
        case .week:
            let current = model.currentWeekStartIso
            let currentId = model.todaySnapshot?.startDate == current ? model.todaySnapshot?.id : nil
            return thisWeek(payload, currentWeekStart: current, currentWeekId: currentId)
                .map { ($0, "Moved to this week's Notes") }
        default:
            return nil
        }
    }
}

private struct OptionalBlockDrop: ViewModifier {
    let enabled: Bool
    let isTargeted: (Bool) -> Void
    let perform: (KuroBlockDragPayload) -> Bool

    func body(content: Content) -> some View {
        if enabled {
            content.kuroBlockDropTarget(isTargeted: isTargeted, perform: perform)
        } else {
            content
        }
    }
}

extension View {
    /// Same as `kuroBlockDropTarget(isTargeted:perform:)` but only attached when `enabled`.
    func kuroBlockDropTarget(
        enabled: Bool,
        isTargeted: @escaping (Bool) -> Void,
        perform: @escaping (KuroBlockDragPayload) -> Bool
    ) -> some View {
        modifier(OptionalBlockDrop(enabled: enabled, isTargeted: isTargeted, perform: perform))
    }

    /// Accepts only Kuro Fetch block payloads; plain text from other apps is rejected.
    func kuroBlockDropTarget(
        isTargeted: @escaping (Bool) -> Void = { _ in },
        perform: @escaping (KuroBlockDragPayload) -> Bool
    ) -> some View {
        dropDestination(for: String.self) { items, _ in
            guard let raw = items.first, let payload = KuroBlockDragPayload.decode(raw) else { return false }
            return perform(payload)
        } isTargeted: { targeted in
            isTargeted(targeted)
        }
    }

    /// Ring shown on a navigation item while a block hovers over it.
    func kuroDropHighlight(_ active: Bool, theme: KuroTheme) -> some View {
        overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                .stroke(active ? theme.ring : .clear, lineWidth: 2)
        )
        .background(active ? theme.primarySoft : .clear, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
    }
}
