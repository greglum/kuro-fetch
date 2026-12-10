import KuroFetchKit
import SwiftUI

/// Compact Today cockpit shown from the menu bar item. Reads only `model.todaySnapshot`
/// (never `model.week`, which may be browsing another week) and never writes on appear.
struct MenuBarTodayPopoverView: View {
    let model: AppModel
    let onOpenMainWindow: @MainActor () -> Void
    let onClosePopover: @MainActor () -> Void

    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var contrast
    @State private var draft = ""
    @State private var isAdding = false
    @FocusState private var captureFocused: Bool

    static let size = CGSize(width: 340, height: 420)

    private var theme: KuroTheme {
        model.resolvedTheme(colorScheme: colorScheme, contrast: contrast)
    }

    /// Today's bucket, only when the snapshot is the current week (guards a stale snapshot after rollover).
    private var todayBucket: (bucket: DayBucket, dayHours: Int64)? {
        guard let snapshot = model.todaySnapshot, snapshot.startDate == model.currentWeekStartIso else {
            return nil
        }
        return (snapshot.bucket(for: model.todayDayKey), snapshot.settings.dayHours)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            header
            if model.focus.blockId != nil { focusRow }
            if let today = todayBucket {
                capacityRow(bucket: today.bucket, dayHours: today.dayHours)
                todoList(bucket: today.bucket)
            } else {
                emptyState
            }
            captureField
            footer
        }
        .padding(14)
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
        .background(theme.background)
        .foregroundStyle(theme.foreground)
        .tint(theme.primary)
        .environment(\.kuroTheme, theme)
        .onExitCommand { onClosePopover() }
    }

    private var header: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text("Today")
                .font(.system(size: 20, weight: .bold, design: .rounded))
            Text(Self.formattedDate(model.todayIso))
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(theme.mutedForeground)
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }

    private func capacityRow(bucket: DayBucket, dayHours: Int64) -> some View {
        let capMins = dayHours.multipliedReportingOverflow(by: 60).overflow ? Int64.max : dayHours * 60
        let planned = max(0, bucket.plannedMinutes)
        let showsCap = model.todayDayKey.isWeekday && capMins > 0
        let ratio = showsCap ? min(1, Double(planned) / Double(capMins)) : 0
        let over = showsCap && planned > capMins
        let plannedLabel = showsCap
            ? "\(KuroFormatters.formatHours(planned)) of \(KuroFormatters.formatHours(capMins)) planned"
            : "\(KuroFormatters.formatHours(planned)) planned"
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Text("\(bucket.openTodos) open · \(bucket.doneTodos) done")
                Spacer(minLength: 8)
                Text(plannedLabel).foregroundStyle(over ? theme.danger : theme.mutedForeground)
            }
            .font(.system(size: 12, weight: .medium))
            if showsCap {
                GeometryReader { geo in
                    ZStack(alignment: .leading) {
                        Capsule().fill(theme.muted)
                        Capsule()
                            .fill(over ? theme.danger : theme.primary)
                            .frame(width: geo.size.width * ratio)
                    }
                }
                .frame(height: 5)
                .accessibilityHidden(true)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var focusRow: some View {
        let running = model.focus.running
        return HStack(spacing: 10) {
            Image(systemName: "timer").foregroundStyle(theme.primary).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                Text("Focus").font(.system(size: 10, weight: .semibold)).foregroundStyle(theme.mutedForeground)
                Text(model.focus.blockTitle).font(.system(size: 12, weight: .medium)).lineLimit(1)
            }
            Spacer(minLength: 6)
            Text(KuroFormatters.formatFocusDuration(seconds: model.focus.remainingSeconds))
                .font(.system(size: 14, weight: .semibold, design: .monospaced))
                .accessibilityLabel("Time left \(KuroFormatters.formatFocusDuration(seconds: model.focus.remainingSeconds))")
            Button {
                if running { model.pauseFocus() } else { model.resumeFocus() }
            } label: {
                Image(systemName: running ? "pause.fill" : "play.fill").frame(width: 22, height: 22)
            }
            .buttonStyle(.borderless)
            .disabled(!running && model.focus.remainingSeconds <= 0)
            .accessibilityLabel(running ? "Pause focus timer" : "Resume focus timer")
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.primarySoft))
    }

    private func todoList(bucket: DayBucket) -> some View {
        let open = bucket.blocks.filter { $0.kind == .todo && !$0.done }
        return Group {
            if open.isEmpty {
                Text(bucket.doneTodos > 0 ? "All clear for today." : "Nothing planned for today yet")
                    .font(.system(size: 12))
                    .foregroundStyle(theme.mutedForeground)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(open) { block in todoRow(block) }
                    }
                }
                .frame(maxHeight: .infinity)
            }
        }
    }

    private func todoRow(_ block: KuroBlock) -> some View {
        let title = KuroMarkdownParser.plainText(from: block.textMd)
        return HStack(alignment: .firstTextBaseline, spacing: 8) {
            Button {
                Task { @MainActor in await model.toggleTodo(blockId: block.id) }
            } label: {
                Image(systemName: "circle").foregroundStyle(theme.mutedForeground)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Mark done: \(title)")
            Text(title).font(.system(size: 12)).lineLimit(2)
            Spacer(minLength: 4)
            if let minutes = block.minutes, minutes > 0 {
                Text(KuroFormatters.formatMinutes(minutes))
                    .font(.system(size: 11)).foregroundStyle(theme.mutedForeground)
            }
        }
        .padding(.vertical, 3)
    }

    private var emptyState: some View {
        VStack(spacing: 6) {
            Image(systemName: "sun.max").font(.system(size: 22)).foregroundStyle(theme.mutedForeground)
                .accessibilityHidden(true)
            Text("Nothing planned for today yet")
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(theme.mutedForeground)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var captureField: some View {
        HStack(spacing: 6) {
            TextField("Add to today", text: $draft)
                .textFieldStyle(.roundedBorder)
                .focused($captureFocused)
                .onSubmit { addDraft() }
                .disabled(isAdding)
                .accessibilityLabel("Add a task to today")
            Button { addDraft() } label: {
                Image(systemName: "plus.circle.fill").font(.system(size: 16))
            }
            .buttonStyle(.borderless)
            .disabled(isAdding || draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            .accessibilityLabel("Add to today")
        }
    }

    private var footer: some View {
        HStack(spacing: 8) {
            Button("Quick Capture…") {
                onOpenMainWindow()
                model.openModal(.capture)
            }
            Spacer(minLength: 8)
            Button("Open Kuro Fetch") { onOpenMainWindow() }
        }
        .controlSize(.small)
    }

    private func addDraft() {
        let raw = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty, !isAdding else { return }
        isAdding = true
        Task { @MainActor in
            if await model.addTodayTask(raw: raw) { draft = "" }
            isAdding = false
            captureFocused = true
        }
    }

    private static func formattedDate(_ iso: String) -> String {
        guard let date = WeekDateHelpers.parseIsoUTC(iso) else { return iso }
        let utc = TimeZone(secondsFromGMT: 0) ?? .current
        return date.formatted(Date.FormatStyle(timeZone: utc).weekday(.wide).month(.abbreviated).day())
    }
}
