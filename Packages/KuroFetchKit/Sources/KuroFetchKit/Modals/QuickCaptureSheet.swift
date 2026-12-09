import SwiftUI
import Shelfwake

#if canImport(AppKit) && !targetEnvironment(macCatalyst)
import AppKit
#elseif canImport(UIKit)
import UIKit
#endif

enum KuroClipboard {
    static func copy(_ text: String) {
        #if canImport(AppKit) && !targetEnvironment(macCatalyst)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #elseif canImport(UIKit)
        UIPasteboard.general.string = text
        #endif
    }
}

struct KuroSheetContainer<BodyContent: View, FooterContent: View>: View {
    @Environment(\.kuroTheme) private var theme
    let title: String
    let closeDisabled: Bool
    let maxWidth: CGFloat
    let onClose: () -> Void
    @ViewBuilder let content: () -> BodyContent
    @ViewBuilder let footer: () -> FooterContent

    init(
        title: String,
        closeDisabled: Bool = false,
        maxWidth: CGFloat = 580,
        onClose: @escaping () -> Void,
        @ViewBuilder content: @escaping () -> BodyContent,
        @ViewBuilder footer: @escaping () -> FooterContent = { EmptyView() }
    ) {
        self.title = title
        self.closeDisabled = closeDisabled
        self.maxWidth = maxWidth
        self.onClose = onClose
        self.content = content
        self.footer = footer
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: ShelfwakeSpacing.sm) {
                Text(title)
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(theme.foreground)
                Spacer(minLength: ShelfwakeSpacing.xs)
                Button {
                    onClose()
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(theme.mutedForeground)
                        .frame(width: 26, height: 26)
                        .background(theme.muted, in: Circle())
                }
                .buttonStyle(.plain)
                .disabled(closeDisabled)
                .keyboardShortcut(.escape, modifiers: [])
                .accessibilityLabel("Close \(title)")
            }
            .padding(.horizontal, ShelfwakeSpacing.lg)
            .padding(.vertical, ShelfwakeSpacing.sm)

            Divider().overlay(theme.border)

            ScrollView {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.md) {
                    content()
                }
                .padding(ShelfwakeSpacing.lg)
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            if FooterContent.self != EmptyView.self {
                Divider().overlay(theme.border)
                HStack(spacing: ShelfwakeSpacing.xs) {
                    Spacer()
                    footer()
                }
                .padding(.horizontal, ShelfwakeSpacing.lg)
                .padding(.vertical, ShelfwakeSpacing.sm)
            }
        }
        .frame(minWidth: 320, idealWidth: maxWidth, maxWidth: maxWidth, minHeight: 240, maxHeight: 680)
        .background(theme.cardSurface)
        .foregroundStyle(theme.foreground)
    }
}

public struct QuickCaptureSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    @State private var text = ""
    @State private var dayKey: DayKey = .mon
    @State private var parsed: ParsedCapture?
    @State private var submitting = false
    @State private var previewTask: Task<Void, Never>?
    @FocusState private var inputFocused: Bool

    private static let captureDays: [DayKey] = [.notes] + DayKey.scheduleDays

    public init(model: AppModel) {
        self.model = model
    }

    private var targetWeekStart: String {
        model.captureWeekStart.isEmpty ? model.weekStart : model.captureWeekStart
    }

    public var body: some View {
        KuroSheetContainer(title: "Quick capture", onClose: { model.closeModal(.capture) }) {
            Text("Adding to week of \(parsed?.weekStart ?? targetWeekStart)")
                .font(.system(size: 12))
                .foregroundStyle(theme.mutedForeground)

            TextField(
                "e.g. tomorrow Ship spec #core 45m, or @ fri Design sync 1h…",
                text: $text
            )
            .textFieldStyle(.plain)
            .font(.system(size: 14))
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.md)
                    .stroke(theme.border, lineWidth: 1)
            )
            .focused($inputFocused)
            .onSubmit {
                Task { await submit() }
            }
            .accessibilityLabel("Quick capture task")

            if let parsed {
                FlowTagsPreview(parsed: parsed)
            }

            LazyVGrid(
                columns: [GridItem(.adaptive(minimum: 94), spacing: ShelfwakeSpacing.xs)],
                alignment: .leading,
                spacing: ShelfwakeSpacing.xs
            ) {
                ForEach(Self.captureDays, id: \.self) { key in
                    Button {
                        dayKey = key
                        schedulePreview()
                    } label: {
                        Text(key.label)
                            .lineLimit(1)
                            .minimumScaleFactor(0.9)
                            .font(.system(size: 12, weight: dayKey == key ? .semibold : .regular))
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 6)
                            .padding(.horizontal, 8)
                            .background(dayKey == key ? theme.primarySoft : theme.muted)
                            .foregroundStyle(dayKey == key ? theme.primary : theme.foreground)
                            .clipShape(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                            .overlay(
                                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm)
                                    .stroke(dayKey == key ? theme.primary : theme.border, lineWidth: 1)
                            )
                    }
                    .buttonStyle(.plain)
                }
            }

            Text("Shorthand: leading/trailing day (today, tomorrow, next mon), kind (@ event, note:), #goal, trailing duration.")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)

            HStack {
                Button {
                    Task { await submit() }
                } label: {
                    Text(submitting ? "Adding…" : "Add to week ↵")
                        .font(.system(size: 13, weight: .semibold))
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .background(theme.primary, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md))
                        .foregroundStyle(theme.primaryForeground)
                }
                .buttonStyle(.plain)
                .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || submitting)
                .keyboardShortcut(.defaultAction)
                Spacer()
            }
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
        .onDisappear {
            previewTask?.cancel()
        }
    }

    private func schedulePreview() {
        previewTask?.cancel()
        let clean = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !targetWeekStart.isEmpty else {
            parsed = nil
            return
        }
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
                if !Task.isCancelled {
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
        let clean = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !submitting, !targetWeekStart.isEmpty else { return }
        submitting = true
        defer { submitting = false }
        do {
            _ = try await model.store.quickCapture(
                raw: clean,
                referenceWeekStart: targetWeekStart,
                defaultDay: dayKey
            )
            if !model.weekStart.isEmpty {
                try await model.refresh(targetStart: model.weekStart)
            }
            text = ""
            parsed = nil
            model.closeModal(.capture)
            model.showNotice("Captured to \(dayKey.label)")
        } catch {
            model.showNotice(error.localizedDescription)
        }
    }
}

private struct FlowTagsPreview: View {
    @Environment(\.kuroTheme) private var theme
    let parsed: ParsedCapture

    var body: some View {
        HStack(spacing: ShelfwakeSpacing.xs) {
            chip("\(parsed.dayKey.label) (\(parsed.weekStart))")
            chip(parsed.kind.rawValue)
            if let mins = parsed.minutes {
                chip(KuroFormatters.formatMinutes(mins))
            }
            if let goal = parsed.goalName, !goal.isEmpty {
                chip("#\(goal)")
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Parsed shorthand preview")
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
