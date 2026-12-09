import Shelfwake
import SwiftUI

public struct BlockRowView: View {
    @Environment(\.kuroTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public let model: AppModel
    public let block: KuroBlock
    public let goal: KuroGoal?
    public let goals: [KuroGoal]
    public let canMoveUp: Bool
    public let canMoveDown: Bool
    public let onMoveUp: (() -> Void)?
    public let onMoveDown: (() -> Void)?

    @State private var isEditing = false
    @State private var draft = ""
    @State private var originalDraft = ""
    @State private var isHovered = false
    @FocusState private var editFocused: Bool

    public init(
        model: AppModel,
        block: KuroBlock,
        goal: KuroGoal? = nil,
        goals: [KuroGoal] = [],
        canMoveUp: Bool = false,
        canMoveDown: Bool = false,
        onMoveUp: (() -> Void)? = nil,
        onMoveDown: (() -> Void)? = nil
    ) {
        self.model = model
        self.block = block
        self.goal = goal
        self.goals = goals
        self.canMoveUp = canMoveUp
        self.canMoveDown = canMoveDown
        self.onMoveUp = onMoveUp
        self.onMoveDown = onMoveDown
    }

    private var plainText: String {
        KuroMarkdownParser.plainText(from: block.textMd)
    }

    private var activeGoals: [KuroGoal] {
        goals.filter { !$0.archived || $0.id == block.goalId }
    }

    public var body: some View {
        HStack(alignment: .top, spacing: 8) {
            leadingControl

            VStack(alignment: .leading, spacing: 3) {
                if isEditing {
                    TextField("Edit item", text: $draft)
                        .textFieldStyle(.plain)
                        .font(.system(size: theme.isCompact ? 12.5 : 13))
                        .foregroundStyle(theme.foreground)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 4)
                        .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.xs))
                        .overlay(
                            RoundedRectangle(cornerRadius: ShelfwakeRadius.xs)
                                .stroke(theme.ring, lineWidth: 1.5)
                        )
                        .focused($editFocused)
                        .onSubmit { commitEdit() }
                        .onKeyPress(.escape) {
                            cancelEdit()
                            return .handled
                        }
                        .onChange(of: editFocused) { _, focused in
                            if !focused && isEditing {
                                commitEdit()
                            }
                        }
                } else {
                    KuroInlineMarkdownText(
                        block.textMd,
                        strikethrough: block.done,
                        fontSize: theme.isCompact ? 12.5 : 13,
                        onOpenURL: model.openSafeURL
                    )
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                    .onTapGesture(count: 2) { beginEdit() }
                }

                if hasMeta {
                    metaRow
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            if !isEditing {
                actionMenuButton
                    .opacity(isHovered ? 1 : 0.72)
            }
        }
        .padding(.vertical, theme.rowVerticalPadding)
        .padding(.horizontal, theme.rowHorizontalPadding)
        .background(rowBackground)
        .overlay(alignment: .leading) {
            if block.kind == .event {
                Rectangle()
                    .fill(theme.accent)
                    .frame(width: 2.5)
                    .clipShape(RoundedRectangle(cornerRadius: 1.5))
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
        .contentShape(Rectangle())
        .onHover { hovering in
            isHovered = hovering
        }
        .draggable(block.id)
        .contextMenu { rowMenuItems }
        .focusable(!isEditing)
        .onKeyPress(keys: [.upArrow, .downArrow]) { press in
            guard !isEditing, press.modifiers.contains(.option) else { return .ignored }
            if press.key == .upArrow, canMoveUp {
                onMoveUp?()
                return .handled
            }
            if press.key == .downArrow, canMoveDown {
                onMoveDown?()
                return .handled
            }
            return .ignored
        }
    }

    @ViewBuilder
    private var leadingControl: some View {
        if block.kind == .todo {
            Button {
                Task { await model.toggleTodo(blockId: block.id) }
            } label: {
                ZStack {
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.xs, style: .continuous)
                        .fill(block.done ? theme.primary : Color.clear)
                        .frame(width: 16, height: 16)
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.xs, style: .continuous)
                        .stroke(block.done ? theme.primary : theme.input, lineWidth: 1.5)
                        .frame(width: 16, height: 16)
                    if block.done {
                        Image(systemName: "checkmark")
                            .font(.system(size: 9.5, weight: .bold))
                            .foregroundStyle(theme.primaryForeground)
                    }
                }
                .padding(.top, 2)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Done: \(plainText)")
            .accessibilityValue(block.done ? "Completed" : "Open")
            .animation(ShelfwakeMotion.completionSpring(reduceMotion: reduceMotion), value: block.done)
        } else {
            Text(block.kind == .event ? "•" : "·")
                .font(.system(size: 14, weight: .bold))
                .foregroundStyle(block.kind == .event ? theme.accent : theme.mutedForeground)
                .frame(width: 16, alignment: .center)
                .padding(.top, 1)
                .accessibilityHidden(true)
        }
    }

    private var hasMeta: Bool {
        (block.minutes ?? 0) > 0 || block.carries > 0 || goal != nil
    }

    private var metaRow: some View {
        let stats = HStack(spacing: 6) {
            if let mins = block.minutes, mins > 0 {
                Text(KuroFormatters.formatMinutes(mins))
                    .font(.system(size: 11, design: .monospaced))
                    .monospacedDigit()
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
                    .foregroundStyle(theme.mutedForeground)
            }

            if block.carries > 0 {
                Text("↻\(block.carries)")
                    .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
                    .monospacedDigit()
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
                    .foregroundStyle(theme.warning)
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1)
                    .background(theme.warningSoft, in: Capsule())
                    .accessibilityLabel("Carried over \(KuroFormatters.countLabel(block.carries, "week"))")
            }
        }

        return ViewThatFits(in: .horizontal) {
            HStack(spacing: 6) {
                stats
                if let goal {
                    goalPickerChip(goal: goal)
                }
            }

            VStack(alignment: .leading, spacing: 3) {
                if (block.minutes ?? 0) > 0 || block.carries > 0 {
                    stats
                }
                if let goal {
                    goalPickerChip(goal: goal)
                }
            }
        }
    }

    private func goalPickerChip(goal: KuroGoal) -> some View {
        let color = theme.goalColor(hue: goal.hue)
        return HStack(spacing: 4) {
            Circle()
                .fill(color)
                .frame(width: 6, height: 6)
            Menu {
                goalMenuItems
            } label: {
                Text(goal.name)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(theme.foreground)
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            #if os(macOS)
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            #endif
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 2)
        .background(color.opacity(theme.isDark ? 0.22 : 0.14), in: Capsule())
        .accessibilityLabel("Goal: \(goal.name)")
    }

    private var actionMenuButton: some View {
        Menu {
            rowMenuItems
        } label: {
            Image(systemName: "ellipsis")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(theme.mutedForeground)
                .frame(width: 20, height: 20)
                .background(
                    isHovered ? theme.panel : Color.clear,
                    in: RoundedRectangle(cornerRadius: ShelfwakeRadius.xs)
                )
        }
        #if os(macOS)
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        #endif
        .frame(width: 20, height: 20)
        .accessibilityLabel("Actions for \(plainText)")
    }

    @ViewBuilder
    private var rowMenuItems: some View {
        Button {
            beginEdit()
        } label: {
            Label("Edit", systemImage: "pencil")
        }

        Menu {
            ForEach(DayKey.all) { targetDay in
                Button {
                    Task { await model.moveBlock(blockId: block.id, targetDay: targetDay) }
                } label: {
                    if targetDay == block.dayKey {
                        Label(targetDay.label, systemImage: "checkmark")
                    } else {
                        Text(targetDay.label)
                    }
                }
                .disabled(targetDay == block.dayKey)
            }
        } label: {
            Label("Move to Day", systemImage: "calendar")
        }

        if canMoveUp {
            Button {
                onMoveUp?()
            } label: {
                Label("Move Up", systemImage: "arrow.up")
            }
        }

        if canMoveDown {
            Button {
                onMoveDown?()
            } label: {
                Label("Move Down", systemImage: "arrow.down")
            }
        }

        if !activeGoals.isEmpty {
            Menu {
                goalMenuItems
            } label: {
                Label("Goal", systemImage: "tag")
            }
        }

        Menu {
            ForEach([15, 30, 45, 60, 120], id: \.self) { mins in
                Button(KuroFormatters.formatMinutes(Int64(mins))) {
                    Task { await model.setBlockMinutes(blockId: block.id, minutes: Int64(mins)) }
                }
            }
            if block.minutes != nil {
                Divider()
                Button("Clear duration") {
                    Task { await model.setBlockMinutes(blockId: block.id, minutes: nil) }
                }
            }
        } label: {
            Label("Duration", systemImage: "clock")
        }

        Divider()

        Button {
            Task { await model.sendToBacklog(blockId: block.id) }
        } label: {
            Label("Send to Backlog", systemImage: "archivebox")
        }

        Button(role: .destructive) {
            Task { await model.deleteBlock(blockId: block.id) }
        } label: {
            Label("Delete", systemImage: "trash")
        }
    }

    @ViewBuilder
    private var goalMenuItems: some View {
        ForEach(activeGoals) { g in
            Button {
                Task { await model.setBlockGoal(blockId: block.id, goalId: g.id) }
            } label: {
                if g.id == block.goalId {
                    Label(g.name, systemImage: "checkmark")
                } else {
                    Text(g.name)
                }
            }
        }
        if block.goalId != nil {
            Divider()
            Button("Clear goal") {
                Task { await model.setBlockGoal(blockId: block.id, goalId: nil) }
            }
        }
    }

    private var rowBackground: Color {
        if block.kind == .event {
            return theme.accent.opacity(theme.isDark ? 0.16 : 0.11)
        }
        if isHovered {
            return theme.muted.opacity(0.45)
        }
        return Color.clear
    }

    private func beginEdit() {
        originalDraft = block.textMd
        draft = block.textMd
        isEditing = true
        editFocused = true
    }

    private func cancelEdit() {
        draft = block.textMd
        originalDraft = block.textMd
        isEditing = false
        editFocused = false
    }

    private func commitEdit() {
        isEditing = false
        editFocused = false
        guard draft != originalDraft else { return }
        let clean = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, clean != block.textMd else { return }
        Task { await model.updateBlockText(blockId: block.id, textMd: clean) }
    }
}
