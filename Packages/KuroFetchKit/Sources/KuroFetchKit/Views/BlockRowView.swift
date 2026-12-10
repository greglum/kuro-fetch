import Shelfwake
import SwiftUI

public struct BlockRowView: View {
    @Environment(\.kuroTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(WeekGridKeyboardNav.self) private var nav: WeekGridKeyboardNav?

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
    @FocusState private var isRowFocused: Bool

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

    private var renderedText: String {
        KuroFormatters.displayBlockText(
            block.textMd,
            kind: block.kind,
            hideMeetingTimes: model.week?.settings.hideMeetingTimes ?? false
        )
    }

    private var plainText: String {
        KuroMarkdownParser.plainText(from: renderedText)
    }

    private var isSelected: Bool {
        model.selectedBlockIds.contains(block.id)
    }

    private var isHighlighted: Bool {
        model.highlightedBlockId == block.id
    }

    private var isKeyboardFocused: Bool {
        nav?.focusedBlockId == block.id
    }

    private var movePopoverShown: Binding<Bool> {
        Binding(
            get: { nav?.movePopoverBlockId == block.id },
            set: { shown in
                if !shown, nav?.movePopoverBlockId == block.id { nav?.movePopoverBlockId = nil }
            }
        )
    }

    private var dragPayload: String {
        KuroBlockDragPayload(block: block).encodedString()
    }

    public var body: some View {
        HStack(alignment: .top, spacing: 8) {
            if model.selectionMode {
                Button {
                    model.toggleBlockSelection(block.id)
                } label: {
                    Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                        .font(.system(size: 14))
                        .foregroundStyle(isSelected ? theme.primary : theme.mutedForeground)
                        .padding(.top, 2)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(isSelected ? "Deselect \(plainText)" : "Select \(plainText)")
            }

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
                        renderedText,
                        strikethrough: block.done,
                        fontSize: theme.isCompact ? 12.5 : 13,
                        onOpenURL: model.openSafeURL
                    )
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                    .onTapGesture(count: 2) {
                        if !model.selectionMode { beginEdit() }
                    }
                    .onTapGesture {
                        if model.selectionMode {
                            model.toggleBlockSelection(block.id)
                        }
                    }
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
        .overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                .stroke(isHighlighted || isKeyboardFocused ? theme.ring : .clear, lineWidth: isHighlighted ? 2 : 1.5)
        )
        .contentShape(Rectangle())
        .onHover { hovering in
            isHovered = hovering
        }
        .onDrag {
            nav?.draggingBlockId = block.id
            return NSItemProvider(object: dragPayload as NSString)
        }
        .contextMenu { menuItems }
        .focusable(!isEditing)
        .focused($isRowFocused)
        .onChange(of: isRowFocused) { _, focused in
            if focused {
                nav?.focusedDay = block.dayKey
                nav?.focusedBlockId = block.id
            }
        }
        .onKeyPress(keys: [.upArrow, .downArrow]) { press in
            let mods = press.modifiers.subtracting([.numericPad, .capsLock])
            guard !isEditing, mods == .option, model.activeModal == nil, !model.selectionMode,
                  !(nav?.isTextEntryActive ?? false), nav?.movePopoverBlockId == nil,
                  !WeekGridKeyboardNav.appKitTextHasFocus else { return .ignored }
            if press.key == .upArrow, canMoveUp {
                onMoveUp?()
            } else if press.key == .downArrow, canMoveDown {
                onMoveDown?()
            }
            // Handled even at a section edge, so the grid never reorders a different block.
            return .handled
        }
        .popover(isPresented: movePopoverShown) {
            KeyboardMovePopover(model: model, block: block) { nav?.movePopoverBlockId = nil }
        }
        .onChange(of: nav?.pendingEditBlockId, initial: true) { _, pending in
            guard pending == block.id else { return }
            nav?.pendingEditBlockId = nil
            if !model.selectionMode { beginEdit() }
        }
        .onChange(of: isEditing) { _, editing in
            if editing {
                nav?.editingBlockId = block.id
            } else if nav?.editingBlockId == block.id {
                nav?.editingBlockId = nil
            }
        }
        .onDisappear {
            if nav?.editingBlockId == block.id { nav?.editingBlockId = nil }
        }
    }

    private var menuItems: some View {
        BlockRowMenuItems(
            model: model,
            block: block,
            goals: goals,
            canMoveUp: canMoveUp,
            canMoveDown: canMoveDown,
            onMoveUp: onMoveUp,
            onMoveDown: onMoveDown,
            onEdit: beginEdit
        )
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

    private var externalLink: ExternalLinkInfo? {
        model.connectors.linksByBlockId[block.id]
    }

    private var hasMeta: Bool {
        (block.minutes ?? 0) > 0 || block.carries > 0 || goal != nil || externalLink != nil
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
                    .accessibilityLabel("Moved forward \(KuroFormatters.countLabel(block.carries, "week"))")
            }
        }

        return ViewThatFits(in: .horizontal) {
            HStack(spacing: 6) {
                stats
                if let goal {
                    goalPickerChip(goal: goal)
                }
                if let externalLink {
                    ExternalSourceBadge(link: externalLink, onOpenURL: model.openSafeURL)
                }
            }

            VStack(alignment: .leading, spacing: 3) {
                if (block.minutes ?? 0) > 0 || block.carries > 0 {
                    stats
                }
                HStack(spacing: 6) {
                    if let goal {
                        goalPickerChip(goal: goal)
                    }
                    if let externalLink {
                        ExternalSourceBadge(link: externalLink, onOpenURL: model.openSafeURL)
                    }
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
                BlockGoalMenuItems(model: model, block: block, goals: goals)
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
            menuItems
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

    private var rowBackground: Color {
        if isSelected || isHighlighted {
            return theme.primarySoft
        }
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
