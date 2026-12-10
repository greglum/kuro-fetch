import Shelfwake
import SwiftUI

/// Parsed duration and goal for a quick-add draft, shown before saving. Shared by Today's
/// quick-add field and Quick Capture so both preview the same way.
struct CapturePreviewStrip: View {
    @Environment(\.kuroTheme) private var theme

    let minutes: Int64?
    let goalName: String?
    let goalHue: Int64?

    /// Nothing to show unless a duration or goal was parsed.
    static func hasContent(minutes: Int64?, goalName: String?) -> Bool {
        (minutes ?? 0) > 0 || !(goalName ?? "").isEmpty
    }

    var body: some View {
        if Self.hasContent(minutes: minutes, goalName: goalName) {
            HStack(spacing: 6) {
                if let minutes, minutes > 0 {
                    Text(KuroFormatters.formatMinutes(minutes))
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(theme.primary)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(theme.primarySoft, in: Capsule())
                }
                if let goalName, !goalName.isEmpty {
                    let color = goalHue.map { theme.goalColor(hue: $0) } ?? theme.mutedForeground
                    HStack(spacing: 4) {
                        Circle().fill(color).frame(width: 6, height: 6)
                        Text(goalName)
                            .font(.system(size: 11, weight: .semibold))
                            .lineLimit(1)
                            .foregroundStyle(theme.foreground)
                    }
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(color.opacity(theme.isDark ? 0.22 : 0.14), in: Capsule())
                }
                Spacer(minLength: 0)
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(accessibilityText)
        }
    }

    private var accessibilityText: String {
        var parts: [String] = []
        if let minutes, minutes > 0 { parts.append("duration \(KuroFormatters.formatMinutes(minutes))") }
        if let goalName, !goalName.isEmpty { parts.append("goal \(goalName)") }
        return "Will save with " + parts.joined(separator: ", ")
    }
}
