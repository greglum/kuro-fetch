import Shelfwake
import SwiftUI

public struct FocusTimerBar: View {
    @Environment(\.kuroTheme) private var theme

    public let model: AppModel

    public init(model: AppModel) {
        self.model = model
    }

    private var activeBlock: KuroBlock? {
        guard let blockId = model.focus.blockId, let week = model.week else { return nil }
        for day in week.days {
            if let hit = day.blocks.first(where: { $0.id == blockId }) {
                return hit
            }
        }
        return nil
    }

    private var hasBlock: Bool {
        model.focus.blockId != nil
    }

    private var statusLabel: String {
        if model.focus.running { return "Running" }
        if model.focus.completedAt != nil { return "Complete" }
        if hasBlock { return "Paused" }
        return "Ready"
    }

    public var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 12) {
                titleCluster
                Spacer(minLength: 8)
                controlsCluster
            }

            VStack(alignment: .leading, spacing: 10) {
                titleCluster
                controlsCluster
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous)
                .stroke(model.focus.running ? theme.primaryTintBorder : theme.border, lineWidth: 1)
        )
        .shadow(
            color: theme.usesCardShadow ? Color.black.opacity(0.04) : .clear,
            radius: theme.usesCardShadow ? 6 : 0,
            y: theme.usesCardShadow ? 2 : 0
        )
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Focus session timer")
    }

    private var titleCluster: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(model.focus.running ? theme.primary : theme.mutedForeground.opacity(0.45))
                .frame(width: 8, height: 8)
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 1) {
                Text(hasBlock && !model.focus.blockTitle.isEmpty ? model.focus.blockTitle : "Select a task below to focus")
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(hasBlock ? theme.foreground : theme.mutedForeground)
                    .lineLimit(1)

                Text(statusLabel)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(model.focus.running ? theme.primary : theme.mutedForeground)
            }
        }
    }

    private var controlsCluster: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                clockText
                playPauseButton
                presetButtons
                stopButton
                doneToggleButton
            }

            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    clockText
                    playPauseButton
                    stopButton
                    doneToggleButton
                }
                presetButtons
            }
        }
    }

    private var clockText: some View {
        Text(KuroFormatters.formatFocusDuration(seconds: model.focus.remainingSeconds))
            .font(.system(size: 20, weight: .bold, design: .monospaced))
            .monospacedDigit()
            .foregroundStyle(theme.foreground)
            .accessibilityLabel("Remaining time \(KuroFormatters.formatFocusDuration(seconds: model.focus.remainingSeconds))")
    }

    private var playPauseButton: some View {
        let playDisabled = !hasBlock || model.focus.remainingSeconds == 0
        return Button {
            if model.focus.running {
                model.pauseFocus()
            } else {
                model.resumeFocus()
            }
        } label: {
            Label(
                model.focus.running ? "Pause" : "Play",
                systemImage: model.focus.running ? "pause.fill" : "play.fill"
            )
            .font(.system(size: 12, weight: .semibold))
            .fixedSize(horizontal: true, vertical: false)
            .foregroundStyle(playDisabled ? theme.mutedForeground : theme.primaryForeground)
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(
                playDisabled ? theme.elevated : theme.primary,
                in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm)
            )
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm)
                    .stroke(playDisabled ? theme.border : .clear, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .disabled(playDisabled)
    }

    private var presetButtons: some View {
        HStack(spacing: 4) {
            ForEach([15, 25, 45], id: \.self) { mins in
                let active = model.focus.plannedMinutes == mins && hasBlock
                Button {
                    model.resetFocus(minutes: mins)
                } label: {
                    Text("\(mins)m")
                        .font(.system(size: 11, weight: .semibold, design: .monospaced))
                        .monospacedDigit()
                        .fixedSize(horizontal: true, vertical: false)
                        .foregroundStyle(active ? theme.primary : theme.mutedForeground)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 4)
                        .background(
                            active ? theme.primarySoft : theme.elevated,
                            in: RoundedRectangle(cornerRadius: ShelfwakeRadius.xs)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: ShelfwakeRadius.xs)
                                .stroke(active ? theme.primary : theme.border, lineWidth: 1)
                        )
                }
                .buttonStyle(.plain)
                .disabled(!hasBlock)
                .accessibilityLabel("Reset focus timer to \(mins) minutes")
                .accessibilityAddTraits(active ? .isSelected : [])
            }
        }
    }

    private var stopButton: some View {
        Button {
            model.stopFocus()
        } label: {
            Label("Stop", systemImage: "stop.fill")
                .labelStyle(.titleOnly)
                .font(.system(size: 12, weight: .medium))
                .fixedSize(horizontal: true, vertical: false)
                .foregroundStyle(theme.mutedForeground)
                .padding(.horizontal, 8)
                .padding(.vertical, 5)
                .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                .overlay(
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.sm)
                        .stroke(theme.border, lineWidth: 1)
                )
        }
        .buttonStyle(.plain)
        .disabled(!hasBlock && !model.focus.running)
    }

    @ViewBuilder
    private var doneToggleButton: some View {
        if let blockId = model.focus.blockId {
            let isDone = activeBlock?.done ?? false
            Button {
                if !isDone {
                    model.stopFocus()
                }
                Task { await model.toggleTodo(blockId: blockId) }
            } label: {
                Label(isDone ? "Reopen" : "Done", systemImage: isDone ? "arrow.uturn.backward" : "checkmark")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(isDone ? theme.mutedForeground : theme.primary)
                    .padding(.horizontal, 9)
                    .padding(.vertical, 5)
                    .background(
                        isDone ? theme.elevated : theme.primarySoft,
                        in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: ShelfwakeRadius.sm)
                            .stroke(isDone ? theme.border : theme.primaryTintBorder, lineWidth: 1)
                    )
            }
            .buttonStyle(.plain)
        }
    }
}
