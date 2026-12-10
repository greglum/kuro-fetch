import SwiftUI
import Shelfwake

public struct QuickCaptureSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    @State private var text = ""
    @State private var dayKey: DayKey = .mon
    @State private var parsed: ParsedCapture?
    @State private var submitting = false
    @State private var previewTask: Task<Void, Never>?
    @FocusState private var inputFocused: Bool

    private static let weekdayButtons: [DayKey] = [.mon, .tue, .wed, .thu, .fri]
    private static let secondaryBuckets: [DayKey] = [.weekend, .notes]

    public init(model: AppModel) {
        self.model = model
    }

    private var targetWeekStart: String {
        model.captureWeekStart.isEmpty ? model.weekStart : model.captureWeekStart
    }

    private var targetWeekLabel: String {
        let ws = parsed?.weekStart ?? targetWeekStart
        guard !ws.isEmpty else { return "this week" }
        return "Week of \(WeekDateHelpers.formatMonthDayRange(startIso: ws))"
    }

    public var body: some View {
        KuroSheetContainer(
            title: "Quick Capture",
            maxWidth: 560,
            contentSized: true,
            onClose: { model.closeModal(.capture) }
        ) {
            Text("Adding to \(targetWeekLabel)")
                .font(.system(size: 12))
                .foregroundStyle(theme.mutedForeground)

            TextField(
                text: $text,
                prompt: Text("e.g. tomorrow Finish slide deck #work 45m, or @ fri Team lunch 1h…")
                    .foregroundStyle(theme.mutedForeground)
            ) {
                EmptyView()
            }
            .kuroModalInput(theme, fontSize: 14)
            .focused($inputFocused)
            .onSubmit {
                Task { await submit() }
            }
            .accessibilityLabel("Quick capture task")

            if let parsed {
                FlowTagsPreview(parsed: parsed)
                CapturePreviewStrip(
                    minutes: parsed.minutes,
                    goalName: parsed.goalName,
                    goalHue: parsed.goalId.flatMap { id in model.week?.goals.first { $0.id == id }?.hue }
                )
            }

            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                HStack(spacing: ShelfwakeSpacing.xs) {
                    ForEach(Self.weekdayButtons, id: \.self) { key in
                        dayButton(key)
                    }
                }
                HStack(spacing: ShelfwakeSpacing.xs) {
                    ForEach(Self.secondaryBuckets, id: \.self) { key in
                        dayButton(key)
                    }
                }
            }

            Text("Optional shortcuts: day (today, tomorrow, next mon), @ for a meeting, note: for a note, #goal, and time (30m, 1h).")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)
        } footer: {
            KuroSecondaryActionButton("Cancel") {
                model.closeModal(.capture)
            }

            KuroPrimaryActionButton(
                submitting ? "Adding…" : "Add to Week ↵",
                disabled: text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || submitting
            ) {
                Task { await submit() }
            }
            .keyboardShortcut(.defaultAction)
        }
        .onAppear {
            dayKey = model.todayDayKey
            text = ""
            parsed = nil
            inputFocused = true
        }
        .onChange(of: text) { _, _ in
            schedulePreview()
        }
        .onChange(of: targetWeekStart) { _, _ in
            schedulePreview()
        }
        .onDisappear {
            previewTask?.cancel()
        }
    }

    private func dayButton(_ key: DayKey) -> some View {
        let selected = dayKey == key
        return Button {
            dayKey = key
            schedulePreview()
        } label: {
            Text(key.label)
                .lineLimit(1)
                .font(.system(size: 12, weight: selected ? .semibold : .medium))
                .frame(maxWidth: .infinity)
                .padding(.vertical, 6)
                .padding(.horizontal, 8)
                .background(selected ? theme.primarySoft : theme.muted, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
                .foregroundStyle(selected ? theme.primary : theme.foreground)
                .overlay(
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                        .stroke(selected ? theme.primary : theme.border, lineWidth: 1)
                )
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    /// Clears the old chips at once so a stale parse never shows next to new input or a new week.
    private func schedulePreview() {
        previewTask?.cancel()
        parsed = nil
        let clean = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !targetWeekStart.isEmpty else { return }
        let refWeek = targetWeekStart
        let defDay = dayKey
        previewTask = Task {
            try? await Task.sleep(for: .milliseconds(100))
            guard !Task.isCancelled else { return }
            do {
                let res = try await model.store.previewQuickCapture(
                    raw: clean,
                    referenceWeekStart: refWeek,
                    defaultDay: defDay
                )
                if !Task.isCancelled, refWeek == targetWeekStart, defDay == dayKey,
                   clean == text.trimmingCharacters(in: .whitespacesAndNewlines) {
                    parsed = res
                }
            } catch {
                if !Task.isCancelled {
                    parsed = nil
                }
            }
        }
    }

    private func submit() async {
        let submittedText = text
        let clean = submittedText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !submitting, !targetWeekStart.isEmpty else { return }
        submitting = true
        defer { submitting = false }
        let committed = await model.submitQuickCapture(
            raw: clean,
            referenceWeekStart: targetWeekStart,
            defaultDay: dayKey
        )
        if committed {
            if text == submittedText {
                text = ""
            }
            parsed = nil
        }
    }
}

private struct FlowTagsPreview: View {
    @Environment(\.kuroTheme) private var theme
    let parsed: ParsedCapture

    private var kindLabel: String {
        switch parsed.kind {
        case .todo: return "Task"
        case .text: return "Note"
        case .event: return "Meeting"
        }
    }

    var body: some View {
        HStack(spacing: ShelfwakeSpacing.xs) {
            chip("\(parsed.dayKey.label) (\(parsed.weekStart))")
            chip(kindLabel)
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Will add as \(kindLabel) on \(parsed.dayKey.label)")
    }

    private func chip(_ label: String) -> some View {
        Text(label)
            .font(.system(size: 11, weight: .medium))
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(theme.primarySoft, in: Capsule())
            .foregroundStyle(theme.primary)
    }
}
