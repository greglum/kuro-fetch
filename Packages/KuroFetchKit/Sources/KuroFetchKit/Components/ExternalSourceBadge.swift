import SwiftUI
import Shelfwake

public struct ExternalSourceBadge: View {
    @Environment(\.kuroTheme) private var theme
    public let link: ExternalLinkInfo
    public let onOpenURL: (URL) -> Void

    public init(link: ExternalLinkInfo, onOpenURL: @escaping (URL) -> Void) {
        self.link = link
        self.onOpenURL = onOpenURL
    }

    private var labelText: String {
        let trimmed = link.sourceLabel.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty { return trimmed }
        let kind = link.sourceKind.trimmingCharacters(in: .whitespacesAndNewlines)
        return kind.isEmpty ? "Source" : kind.prefix(1).uppercased() + kind.dropFirst()
    }

    private var safeURL: URL? {
        link.externalUrl.flatMap { KuroMarkdownParser.sanitizeExternalURL($0) }
    }

    public var body: some View {
        if let url = safeURL {
            Button {
                onOpenURL(url)
            } label: {
                pillBody(interactive: true)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Open \(labelText) source")
            .help(url.absoluteString)
        } else {
            pillBody(interactive: false)
                .accessibilityLabel("\(labelText) source")
        }
    }

    private func pillBody(interactive: Bool) -> some View {
        HStack(spacing: 3) {
            if interactive {
                Image(systemName: "arrow.up.right")
                    .font(.system(size: 8.5, weight: .bold))
            }
            Text(labelText)
                .font(.system(size: 10.5, weight: .semibold))
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
        }
        .foregroundStyle(interactive ? theme.primary : theme.mutedForeground)
        .padding(.horizontal, 6)
        .padding(.vertical, 1.5)
        .background(interactive ? theme.primarySoft : theme.muted, in: Capsule())
        .overlay(
            Capsule()
                .stroke(interactive ? theme.primaryTintBorder : theme.border, lineWidth: 0.75)
        )
    }
}
