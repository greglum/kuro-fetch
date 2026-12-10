import Shelfwake
import SwiftUI

struct FirstRunEmptyStateView: View {
    @Environment(\.kuroTheme) private var theme
    let model: AppModel

    static func isFreshEmpty(week: WeekView, model: AppModel) -> Bool {
        let weekHasBlocks = week.days.contains { !$0.blocks.isEmpty }
        return !weekHasBlocks && model.iceboxCount == 0 && model.pendingRolloverCount == 0
    }

    var body: some View {
        VStack(spacing: 14) {
            KuroPupView(mood: .happy, width: 64)

            VStack(spacing: 6) {
                Text("Start your week")
                    .font(.system(size: 18, weight: .semibold, design: .rounded))
                    .foregroundStyle(theme.foreground)

                Text("Add a task for today or any day this week. Your plan is saved on this Mac and goes to an AI app only if you connect one.")
                    .font(.system(size: 13))
                    .foregroundStyle(theme.mutedForeground)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 420)
            }

            Button {
                model.openModal(.capture)
            } label: {
                Text("Add your first task")
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(theme.primaryForeground)
                    .padding(.horizontal, 18)
                    .padding(.vertical, 9)
                    .background(theme.primary, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Add your first task")
            .accessibilityHint("Opens Quick Capture")

            Text("Shortcut: press ⇧⌘N anytime to add a task.")
                .font(.system(size: 12))
                .foregroundStyle(theme.mutedForeground)
        }
        .padding(.horizontal, 24)
        .padding(.vertical, 36)
        .frame(maxWidth: .infinity)
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous)
                .stroke(theme.border, lineWidth: 1)
        )
    }
}
