import Shelfwake
import SwiftUI

internal struct TodayTaskRow: View {
    @Environment(\.kuroTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    let model: AppModel
    let task: KuroBlock
    let goal: KuroGoal?
    let isSelected: Bool
    let nextKey: DayKey
    /// Task whose title is being edited inline; owned by TodayView so its keys stand down.
    @Binding var editingTaskId: String?
    let onSelect: () -> Void
    let onToggleFocus: () -> Void
    let onBump: () -> Void

    @State private var draft = ""
    @State private var originalDraft = ""
    @State private var saving = false
    @FocusState private var editFocused: Bool

    private var isEditing: Bool { editingTaskId == task.id }

    private static let quickDurations: [(label: String, minutes: Int64)] = [
        ("15m", 15), ("30m", 30), ("1h", 60), ("2h", 120),
    ]

    var body: some View {
        let isFocusing = model.focus.blockId == task.id && model.focus.running
        let taskTitle = KuroMarkdownParser.plainText(from: task.textMd)
        return HStack(alignment: .top, spacing: 8) {
            Button { Task { await model.toggleTodo(blockId: task.id) } } label: {
                ZStack {
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.xs)
                        .fill(task.done ? theme.primary : Color.clear).frame(width: 16, height: 16)
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.xs)
                        .stroke(task.done ? theme.primary : theme.input, lineWidth: 1.5).frame(width: 16, height: 16)
                    if task.done {
                        Image(systemName: "checkmark").font(.system(size: 9.5, weight: .bold)).foregroundStyle(theme.primaryForeground)
                    }
                }.padding(.top, 2)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Done: \(taskTitle)")
            .accessibilityValue(task.done ? "Completed" : "Open")
            .animation(ShelfwakeMotion.completionSpring(reduceMotion: reduceMotion), value: task.done)

            VStack(alignment: .leading, spacing: 4) {
                if isEditing {
                    editField
                } else {
                    KuroInlineMarkdownText(task.textMd, strikethrough: task.done, onOpenURL: model.openSafeURL)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                        .onTapGesture(count: 2) { beginEdit() }
                }
                let primaryPills = primaryPillsRow(isFocusing: isFocusing, taskTitle: taskTitle)
                if !task.done && isSelected {
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 6) {
                            primaryPills
                            quickDurationsRow(taskTitle: taskTitle)
                        }
                        VStack(alignment: .leading, spacing: 5) {
                            primaryPills
                            quickDurationsRow(taskTitle: taskTitle)
                        }
                    }
                } else {
                    primaryPills
                }
            }

            if !task.done && !isEditing {
                trailingActions(taskTitle: taskTitle)
            }
        }
        .onChange(of: editingTaskId, initial: true) { _, editing in
            if editing == task.id && !editFocused { startEditing() }
        }
        .contextMenu {
            Button { beginEdit() } label: { Label("Edit task", systemImage: "pencil") }
        }
        .padding(.horizontal, 8).padding(.vertical, 6)
        .background(isSelected ? theme.primarySoft : Color.clear, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(isSelected ? theme.primaryTintBorder : .clear, lineWidth: 1))
        .contentShape(Rectangle()).onTapGesture { onSelect() }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }

    private func primaryPillsRow(isFocusing: Bool, taskTitle: String) -> some View {
        HStack(spacing: 6) {
            Button(action: onToggleFocus) {
                Text(isFocusing ? "Focusing" : "Focus")
                    .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
                    .fixedSize(horizontal: true, vertical: false)
                    .foregroundStyle(isSelected || isFocusing ? theme.primary : theme.mutedForeground)
                    .padding(.horizontal, 7).padding(.vertical, 2)
                    .background(isSelected || isFocusing ? theme.primarySoft : theme.elevated, in: Capsule())
                    .overlay(Capsule().stroke(isSelected || isFocusing ? theme.primary : theme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(isFocusing ? "Focusing" : "Focus"): \(taskTitle)")

            if let mins = task.minutes, mins > 0 {
                Text(KuroFormatters.formatMinutes(mins))
                    .font(.system(size: 11, design: .monospaced))
                    .monospacedDigit()
                    .fixedSize(horizontal: true, vertical: false)
                    .foregroundStyle(theme.mutedForeground)
            }
            if let goal {
                let color = theme.goalColor(hue: goal.hue)
                HStack(spacing: 4) {
                    Circle().fill(color).frame(width: 6, height: 6)
                    Text(goal.name)
                        .font(.system(size: 11, weight: .semibold))
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                        .foregroundStyle(theme.foreground)
                }
                .padding(.horizontal, 6).padding(.vertical, 1.5)
                .background(color.opacity(theme.isDark ? 0.22 : 0.14), in: Capsule())
            }
            if let externalLink = model.connectors.linksByBlockId[task.id] {
                ExternalSourceBadge(link: externalLink, onOpenURL: model.openSafeURL)
            }
        }
    }

    private func quickDurationsRow(taskTitle: String) -> some View {
        HStack(spacing: 5) {
            ForEach(Self.quickDurations, id: \.minutes) { item in
                let selected = task.minutes == item.minutes
                Button(item.label) { Task { await model.setBlockMinutes(blockId: task.id, minutes: item.minutes) } }
                    .buttonStyle(.plain)
                    .font(.system(size: 10.5, design: .monospaced))
                    .fixedSize(horizontal: true, vertical: false)
                    .foregroundStyle(selected ? theme.primary : theme.mutedForeground)
                    .padding(.horizontal, 6).padding(.vertical, 2)
                    .background(theme.elevated, in: Capsule())
                    .overlay(Capsule().stroke(selected ? theme.primary : theme.border, lineWidth: 1))
                    .accessibilityLabel("Set duration \(item.label) for \(taskTitle)")
                    .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
    }

    private var editField: some View {
        TextField("Edit task", text: $draft)
            .textFieldStyle(.plain)
            .font(.system(size: 13))
            .foregroundStyle(theme.foreground)
            .padding(.horizontal, 6)
            .padding(.vertical, 4)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.xs))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.xs).stroke(theme.ring, lineWidth: 1.5))
            .focused($editFocused)
            .disabled(saving)
            .onSubmit { commitEdit() }
            .onKeyPress(.escape) {
                cancelEdit()
                return .handled
            }
            .onChange(of: editFocused) { _, focused in
                if !focused && isEditing && !saving { commitEdit() }
            }
            .accessibilityLabel("Edit task title")
    }

    private func beginEdit() {
        onSelect()
        editingTaskId = task.id
    }

    private func startEditing() {
        originalDraft = task.textMd
        draft = task.textMd
        editFocused = true
    }

    private func cancelEdit() {
        draft = task.textMd
        originalDraft = task.textMd
        editFocused = false
        if editingTaskId == task.id { editingTaskId = nil }
    }

    /// Untouched drafts never write, so a background (MCP) rename is not overwritten. A failed
    /// save keeps the draft open for another try.
    private func commitEdit() {
        guard !saving else { return }
        let clean = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard draft != originalDraft, !clean.isEmpty, clean != task.textMd else {
            cancelEdit()
            return
        }
        saving = true
        let blockId = task.id
        Task { @MainActor in
            let saved = await model.runMutation {
                _ = try await model.store.updateBlockText(blockId: blockId, textMd: clean)
            }
            saving = false
            if saved {
                editFocused = false
                if editingTaskId == blockId { editingTaskId = nil }
            } else {
                originalDraft = task.textMd
            }
        }
    }

    private func trailingActions(taskTitle: String) -> some View {
        HStack(spacing: 4) {
            Button { beginEdit() } label: {
                Text("Edit")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(theme.mutedForeground)
                    .padding(.horizontal, 9).padding(.vertical, 5)
                    .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Edit task: \(taskTitle)")

            Button(action: onBump) {
                Text("Bump to \(nextKey.shortLabel)")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(theme.mutedForeground)
                    .padding(.horizontal, 9).padding(.vertical, 5)
                    .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Bump \(taskTitle) to \(nextKey.label)")

            Menu {
                MoveBlockMenuContent(model: model, block: task, includeBacklog: true)
            } label: {
                Text("Move ▾")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(theme.mutedForeground)
            }
            #if os(macOS)
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            #endif
            .padding(.horizontal, 9)
            .padding(.vertical, 5)
            .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
            .fixedSize()
            .accessibilityLabel("Move \(taskTitle)")
        }
    }
}
