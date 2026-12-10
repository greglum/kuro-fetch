import SwiftUI
import Shelfwake

public struct AskKuroProposalView: View {
    @Environment(\.kuroTheme) private var theme
    public let proposal: PlanProposalView
    @Binding public var selectedIds: Set<String>
    public let onOpenURL: ((URL) -> Void)?

    public init(
        proposal: PlanProposalView,
        selectedIds: Binding<Set<String>>,
        onOpenURL: ((URL) -> Void)? = nil
    ) {
        self.proposal = proposal
        self._selectedIds = selectedIds
        self.onOpenURL = onOpenURL
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
            HStack {
                HStack(spacing: ShelfwakeSpacing.xs) {
                    Text(KuroFormatters.formatActorLabel("ai:\(proposal.provider)"))
                        .font(.system(size: 11, weight: .semibold))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(theme.aiSoft, in: Capsule())
                        .foregroundStyle(theme.ai)
                    Text("Proposed Changes")
                        .font(.system(size: 13, weight: .semibold))
                }
                Spacer()
                if proposal.mutations.count > 1 {
                    HStack(spacing: ShelfwakeSpacing.xs) {
                        Button("Select All") {
                            selectedIds = Set(proposal.mutations.map(\.id))
                        }
                        .buttonStyle(.bordered)
                        Button("Clear") {
                            selectedIds = []
                        }
                        .buttonStyle(.bordered)
                    }
                }
            }

            KuroInlineMarkdownText(proposal.summary, fontSize: 12, onOpenURL: onOpenURL)
                .foregroundStyle(theme.mutedForeground)

            if proposal.staleWarning {
                Text("Week data changed while planning; stale items will be skipped automatically on apply.")
                    .font(.system(size: 12))
                    .padding(ShelfwakeSpacing.xs)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(theme.warningSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .foregroundStyle(theme.warning)
            }

            if proposal.droppedCount > 0 {
                Text("Filtered \(proposal.droppedCount) ungrounded or calendar-event suggestion(s).")
                    .font(.system(size: 12))
                    .foregroundStyle(theme.mutedForeground)
            }

            if proposal.mutations.isEmpty {
                Text("No valid block updates proposed for this request.")
                    .font(.system(size: 13))
                    .foregroundStyle(theme.mutedForeground)
                    .padding(.vertical, ShelfwakeSpacing.sm)
            } else {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    ForEach(proposal.mutations) { item in
                        mutationRow(item)
                    }
                }
            }
        }
    }

    private func mutationRow(_ item: ProposalMutationView) -> some View {
        let checked = selectedIds.contains(item.id)
        let desc = describeMutation(item)
        return Button {
            if checked {
                selectedIds.remove(item.id)
            } else {
                selectedIds.insert(item.id)
            }
        } label: {
            HStack(alignment: .top, spacing: ShelfwakeSpacing.xs) {
                Image(systemName: checked ? "checkmark.square.fill" : "square")
                    .font(.system(size: 15))
                    .foregroundStyle(checked ? theme.ai : theme.mutedForeground)
                    .padding(.top, 2)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: ShelfwakeSpacing.xs) {
                        Text(desc.badge)
                            .font(.system(size: 11, weight: .semibold))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(theme.muted, in: Capsule())
                        if !desc.detail.isEmpty {
                            Text(desc.detail)
                                .font(.system(size: 11))
                                .foregroundStyle(theme.mutedForeground)
                        }
                    }
                    if let blockText = item.blockText, !blockText.isEmpty {
                        KuroInlineMarkdownText(blockText, fontSize: 13, onOpenURL: onOpenURL)
                    }
                    if !item.reason.isEmpty {
                        Text(item.reason)
                            .font(.system(size: 11))
                            .foregroundStyle(theme.mutedForeground)
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(ShelfwakeSpacing.xs)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.md)
                    .stroke(checked ? theme.aiBorder : theme.border, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(checked ? .isSelected : [])
    }

    private func describeMutation(_ item: ProposalMutationView) -> (badge: String, detail: String) {
        let toDay = item.targetDay?.label ?? ""
        let fromDay: String
        if item.currentDay == "backlog" {
            fromDay = "Backlog"
        } else if let raw = item.currentDay, let key = DayKey(rawValue: raw) {
            fromDay = key.label
        } else {
            fromDay = item.currentDay ?? ""
        }
        switch item.op {
        case "move":
            return ("Move", fromDay.isEmpty ? toDay : "\(fromDay) → \(toDay)")
        case "pull_from_backlog":
            return ("From Backlog", "Backlog → \(toDay.isEmpty ? "Notes" : toDay)")
        case "move_to_backlog":
            return ("To Backlog", fromDay.isEmpty ? "Backlog" : "\(fromDay) → Backlog")
        case "add":
            let dur = item.minutes.map { " · \($0)m" } ?? ""
            return ("Add", "\(toDay.isEmpty ? "Notes" : toDay)\(dur)")
        case "set_minutes":
            return ("Duration", item.minutes.map { "\($0)m" } ?? "Clear duration")
        case "set_goal":
            return ("Goal", item.goalName ?? "Clear goal")
        case "delete":
            return ("Remove", fromDay)
        default:
            return (item.op, toDay)
        }
    }
}
