import Shelfwake
import SwiftUI

public struct PrepMeetingsSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    @State private var plan: PrepMeetingsPlan?
    @State private var selectedIds: Set<String> = []
    @State private var loading = true
    @State private var busy = false

    public init(model: AppModel) {
        self.model = model
    }

    private var activeWeekStart: String {
        model.week?.startDate ?? (model.weekStart.isEmpty ? model.currentWeekStartIso : model.weekStart)
    }

    private var eligibleItems: [PrepMeetingItem] {
        (plan?.items ?? []).filter { !$0.alreadyHasPrep }
    }

    private var selectedOrderedIds: [String] {
        eligibleItems.map(\.eventBlockId).filter { selectedIds.contains($0) }
    }

    public var body: some View {
        KuroSheetContainer(
            title: "Prep Meetings",
            maxWidth: 560,
            contentSized: true,
            onClose: { model.closeModal(.prepMeetings) }
        ) {
            if loading {
                Text("Scanning week meetings…")
                    .font(.system(size: 13))
                    .foregroundStyle(theme.mutedForeground)
                    .padding(.vertical, ShelfwakeSpacing.sm)
            } else if let plan, plan.items.isEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .resting, width: 42)
                    Text("No calendar meetings in this week to prep.")
                        .font(.system(size: 13))
                        .foregroundStyle(theme.mutedForeground)
                }
                .padding(.vertical, ShelfwakeSpacing.xs)
            } else if let plan {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    Text("Select meetings that should get a 15-minute prep todo placed on the preceding day (undoable in one step).")
                        .font(.system(size: 12))
                        .foregroundStyle(theme.mutedForeground)

                    ForEach(plan.items) { item in
                        itemRow(item)
                    }
                }
            }
        } footer: {
            KuroPrimaryActionButton(
                selectedOrderedIds.isEmpty ? "Create Prep Tasks" : "Create \(KuroFormatters.countLabel(selectedOrderedIds.count, "Prep Task"))",
                disabled: busy || loading || selectedOrderedIds.isEmpty
            ) {
                Task { await applySelected() }
            }
            KuroSecondaryActionButton("Close", disabled: busy) {
                model.closeModal(.prepMeetings)
            }
        }
        .task { await loadPreview() }
    }

    private func itemRow(_ item: PrepMeetingItem) -> some View {
        let checked = item.alreadyHasPrep || selectedIds.contains(item.eventBlockId)
        return Button {
            guard !item.alreadyHasPrep else { return }
            if selectedIds.contains(item.eventBlockId) {
                selectedIds.remove(item.eventBlockId)
            } else {
                selectedIds.insert(item.eventBlockId)
            }
        } label: {
            HStack(spacing: ShelfwakeSpacing.sm) {
                Image(systemName: item.alreadyHasPrep ? "checkmark.circle.fill" : (checked ? "checkmark.square.fill" : "square"))
                    .foregroundStyle(item.alreadyHasPrep ? theme.success : (checked ? theme.primary : theme.mutedForeground))
                    .accessibilityHidden(true)

                VStack(alignment: .leading, spacing: 2) {
                    Text(item.suggestedText)
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(item.alreadyHasPrep ? theme.mutedForeground : theme.foreground)
                        .lineLimit(1)
                    Text("Meeting on \(item.dayKey.label) · Prep on \(item.suggestedPrepDay.label) · \(item.suggestedMinutes)m")
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                if item.alreadyHasPrep {
                    Text("Prepped")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(theme.success)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(theme.successSoft, in: Capsule())
                }
            }
            .padding(ShelfwakeSpacing.sm)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                    .stroke(checked && !item.alreadyHasPrep ? theme.primaryTintBorder : theme.border, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .disabled(item.alreadyHasPrep || busy)
        .accessibilityLabel("\(item.suggestedText) on \(item.suggestedPrepDay.label)")
        .accessibilityValue(item.alreadyHasPrep ? "Already prepped" : (checked ? "Selected" : "Not selected"))
    }

    private func loadPreview() async {
        loading = true
        defer { loading = false }
        do {
            let preview = try await model.store.prepMeetings(weekStart: activeWeekStart, eventBlockIds: nil, apply: false)
            plan = preview
            selectedIds = Set(preview.items.filter { !$0.alreadyHasPrep }.map(\.eventBlockId))
        } catch {
            model.showNotice(error.localizedDescription)
        }
    }

    private func applySelected() async {
        let ids = selectedOrderedIds
        guard !ids.isEmpty, !busy else { return }
        busy = true
        defer { busy = false }
        let ok = await model.runMutationWithToast {
            let res = try await model.store.prepMeetings(weekStart: activeWeekStart, eventBlockIds: ids, apply: true)
            return "Created \(KuroFormatters.countLabel(res.createdBlockIds.count, "prep task"))"
        }
        if ok {
            model.closeModal(.prepMeetings)
        }
    }
}
