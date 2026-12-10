import Shelfwake
import SwiftUI

public struct ReviewTriageSection: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel
    public let week: WeekView

    public init(model: AppModel, week: WeekView) {
        self.model = model
        self.week = week
    }

    private var openNotesTodos: [KuroBlock] {
        week.bucket(for: .notes).blocks.filter { $0.kind == .todo && !$0.done }
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
            HStack {
                Text("Notes & Carry-ins Triage")
                    .font(.headline)
                    .foregroundStyle(theme.foreground)
                Spacer()
                Text(KuroFormatters.countLabel(openNotesTodos.count, "open item"))
                    .font(.caption)
                    .foregroundStyle(theme.mutedForeground)
                    .monospacedDigit()
            }

            if openNotesTodos.isEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .happy, width: 42)
                    Text("No open carry-ins or inbox todos in Notes.")
                        .font(.caption)
                        .foregroundStyle(theme.mutedForeground)
                }
                .padding(.vertical, ShelfwakeSpacing.xxs)
            } else {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    ForEach(openNotesTodos) { block in
                        triageRow(block)
                    }
                }
            }
        }
        .padding(theme.cardPadding)
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous).stroke(theme.border, lineWidth: 1))
    }

    private func triageRow(_ block: KuroBlock) -> some View {
        let plainTitle = KuroMarkdownParser.plainText(from: block.textMd)
        let summary = VStack(alignment: .leading, spacing: 4) {
            KuroInlineMarkdownText(block.textMd, onOpenURL: model.openSafeURL)
            HStack(spacing: 6) {
                if block.carries > 0 {
                    Text("Carried \(block.carries)x")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(theme.warning)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(theme.warningSoft, in: Capsule())
                        .monospacedDigit()
                }
                if let mins = block.minutes {
                    Text(KuroFormatters.formatMinutes(mins))
                        .font(.caption)
                        .foregroundStyle(theme.mutedForeground)
                        .monospacedDigit()
                }
            }
        }

        let actions = FlowLayoutSpacingRow(
            block: block,
            plainTitle: plainTitle,
            model: model,
            dangerColor: theme.danger
        )

        return ViewThatFits(in: .horizontal) {
            HStack(alignment: .center, spacing: ShelfwakeSpacing.sm) {
                summary
                Spacer(minLength: ShelfwakeSpacing.xs)
                actions
            }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                summary
                actions
            }
        }
        .padding(ShelfwakeSpacing.sm)
        .background(theme.elevated, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous).stroke(theme.border, lineWidth: 1))
    }
}

private struct FlowLayoutSpacingRow: View {
    let block: KuroBlock
    let plainTitle: String
    let model: AppModel
    let dangerColor: Color

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 4) {
                dayButtons
                outcomeButtons
            }
            VStack(alignment: .leading, spacing: 4) {
                dayButtons
                outcomeButtons
            }
        }
    }

    private var dayButtons: some View {
        HStack(spacing: 4) {
            ForEach(DayKey.scheduleDays) { day in
                Button(day.shortLabel) {
                    Task { await model.moveBlock(blockId: block.id, targetDay: day, beforeBlockId: nil) }
                }
                .buttonStyle(.bordered)
                .controlSize(.mini)
                .accessibilityLabel("Move \(plainTitle) to \(day.label)")
            }
        }
    }

    private var outcomeButtons: some View {
        HStack(spacing: 4) {
            Button("Backlog") {
                Task { await model.sendToBacklog(blockId: block.id) }
            }
            .buttonStyle(.bordered)
            .controlSize(.mini)
            .accessibilityLabel("Move \(plainTitle) to Backlog")

            Button("Done") {
                Task { await model.toggleTodo(blockId: block.id) }
            }
            .buttonStyle(.bordered)
            .controlSize(.mini)
            .accessibilityLabel("Complete \(plainTitle)")

            Button(role: .destructive) {
                Task { await model.deleteBlock(blockId: block.id) }
            } label: {
                Image(systemName: "trash")
                    .font(.caption)
                    .foregroundStyle(dangerColor)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Delete \(plainTitle)")
        }
    }
}
