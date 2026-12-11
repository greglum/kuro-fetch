import Shelfwake
import SwiftUI

/// Read-only plain-text view of the bundled THIRD_PARTY_NOTICES.txt.
struct AcknowledgementsView: View {
    @Environment(\.kuroTheme) private var theme
    let onClose: () -> Void

    private let paragraphs = AcknowledgementsView.loadParagraphs()

    var body: some View {
        KuroSheetContainer(
            title: "Acknowledgements",
            maxWidth: 560,
            onClose: onClose
        ) {
            if paragraphs.isEmpty {
                Text("The third-party license notices are not available in this build.")
                    .font(.system(size: 12.5))
                    .foregroundStyle(theme.mutedForeground)
            } else {
                LazyVStack(alignment: .leading, spacing: 8) {
                    ForEach(Array(paragraphs.enumerated()), id: \.offset) { _, paragraph in
                        Text(paragraph)
                            .font(.system(size: 10.5, design: .monospaced))
                            .foregroundStyle(theme.foreground)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
        } footer: {
            KuroPrimaryActionButton("Back to Help") {
                onClose()
            }
            .keyboardShortcut(.defaultAction)
        }
    }

    /// The file ships in the app bundle's Resources (apps/apple/Resources).
    static func loadParagraphs(bundle: Bundle = .main) -> [String] {
        guard
            let url = bundle.url(forResource: "THIRD_PARTY_NOTICES", withExtension: "txt"),
            let text = try? String(contentsOf: url, encoding: .utf8)
        else { return [] }
        return text.components(separatedBy: "\n\n").filter { !$0.isEmpty }
    }
}
