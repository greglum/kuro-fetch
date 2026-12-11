import Shelfwake
import SwiftUI

public struct HelpSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel
    @State private var showAcknowledgements = false

    public init(model: AppModel) {
        self.model = model
    }

    public var body: some View {
        if showAcknowledgements {
            AcknowledgementsView { showAcknowledgements = false }
        } else {
            helpContent
        }
    }

    private var helpContent: some View {
        KuroSheetContainer(
            title: "Kuro Fetch Help",
            maxWidth: 560,
            contentSized: true,
            onClose: { model.closeHelp() }
        ) {
            helpSection(
                icon: "plus.circle",
                title: "Adding tasks",
                lines: [
                    "Press `⇧⌘N` or click **Quick Capture** anytime to add a task, or type directly at the bottom of any day.",
                    "Include optional shortcuts like `tomorrow`, `30m`, `1h`, or `#goal` to place and tag a task automatically.",
                ]
            )

            Divider().overlay(theme.border)

            helpSection(
                icon: "calendar",
                title: "Getting your calendar meetings in",
                lines: [
                    "Kuro Fetch reads meetings from Apple Calendar on your Mac so you can plan around them.",
                    "1. Add your Google, Outlook, or iCloud account in **System Settings > Internet Accounts** and turn on **Calendars**.",
                    "2. Open **Settings > Calendar** (or click **Sync Calendar** in the week toolbar) and allow calendar access.",
                ]
            )

            Divider().overlay(theme.border)

            helpSection(
                icon: "sparkles",
                title: "Connecting an AI app",
                lines: [
                    "AI features are optional. **Ask Kuro** needs an AI app installed on your Mac (**Claude Code**, **Codex**, **Antigravity**, or **Grok Build**) or **Ollama** running locally. A browser-only chat subscription is not enough on its own.",
                    "To let a desktop AI app such as **Claude Desktop**, **Claude Code**, or **Codex** view and update your week directly, open **Settings** and copy the setup command. Changes to tasks, goals, routines, and reflections can be undone. Settings changes, reviewed weeks, calendar imports, and Workback plan saves cannot.",
                ]
            )

            Divider().overlay(theme.border)

            helpSection(
                icon: "internaldrive",
                title: "Where your data lives",
                lines: [
                    "Your plan is saved **on your Mac** inside `~/Library/Application Support/com.greglum.kuro-fetch/`.",
                    "There is no account or sign-up. If you use **Ask Kuro** or connect an AI app, that app gets your plan and may send it to its own online service. With **Ollama**, Kuro Fetch talks only to Ollama on this Mac.",
                    "Automatic backups are saved on your Mac and can be exported or restored anytime in **Settings**.",
                ]
            )
        } footer: {
            KuroSecondaryActionButton("Acknowledgements") {
                showAcknowledgements = true
            }
            KuroSecondaryActionButton("Open Settings") {
                model.closeHelp()
                model.openModal(.settings)
            }
            KuroPrimaryActionButton("Done") {
                model.closeHelp()
            }
            .keyboardShortcut(.defaultAction)
        }
    }

    private func helpSection(icon: String, title: String, lines: [String]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 7) {
                Image(systemName: icon)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(theme.primary)
                    .frame(width: 18)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(theme.foreground)
            }
            ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                KuroInlineMarkdownText(line, fontSize: 12.5, onOpenURL: model.openSafeURL)
            }
        }
    }
}
