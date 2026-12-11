import Foundation
import Shelfwake
import SwiftUI

public struct BacklogView: View {
    private let model: AppModel
    @Environment(\.kuroTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State private var items: [KuroBlock] = []
    @State private var newText: String = ""
    @State private var newMinutes: String = ""
    @State private var selectedGoalId: String = ""
    @State private var loading: Bool = true
    @State private var submitting: Bool = false
    @State private var loadSeq: Int = 0

    public init(model: AppModel) {
        self.model = model
    }

    private var activeWeekStart: String {
        model.weekStart.isEmpty ? model.store.currentWeekStartDate() : model.weekStart
    }

    private var activeGoals: [KuroGoal] {
        (model.week?.goals ?? []).filter { !$0.archived }
    }

    private var goalById: [String: KuroGoal] {
        Dictionary(uniqueKeysWithValues: (model.week?.goals ?? []).map { ($0.id, $0) })
    }

    public var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
                    headerSection
                    quickAddCard
                    listSection
                }
                .padding(ShelfwakeSpacing.md)
                .padding(.bottom, (model.selectionMode || !model.selectedBlockIds.isEmpty) ? 56 : 0)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .task(id: "\(model.highlightedBlockId ?? "")-\(items.count)") {
                guard let id = model.highlightedBlockId, items.contains(where: { $0.id == id }) else { return }
                await Task.yield()
                withAnimation(reduceMotion ? nil : .easeOut(duration: 0.2)) { proxy.scrollTo(id, anchor: .center) }
            }
        }
        .background(theme.background)
        .overlay(alignment: .bottom) {
            if model.selectionMode || !model.selectedBlockIds.isEmpty {
                BulkSelectionBar(model: model, includeBacklogAction: false, schedulingInBacklog: true)
                    .padding(.horizontal, ShelfwakeSpacing.md)
                    .padding(.bottom, 12)
            }
        }
        .task { await loadBacklog() }
        .onChange(of: model.uiRevision) { _, _ in
            Task { await loadBacklog() }
        }
        .onChange(of: model.iceboxItems) { _, next in
            // Reveal and placement refresh the shared list without bumping uiRevision.
            loadSeq += 1
            items = next
            loading = false
        }
    }

    private var headerSection: some View {
        HStack(alignment: .firstTextBaseline) {
            Text("Backlog")
                .font(.title2.weight(.semibold))
                .foregroundStyle(theme.foreground)
            Spacer()
            Button(model.selectionMode ? "Done" : "Select") {
                model.toggleSelectionMode()
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityLabel(model.selectionMode ? "Exit selection mode" : "Select backlog items")

            Text(KuroFormatters.countLabel(items.count, "parked item"))
                .font(.caption)
                .foregroundStyle(theme.mutedForeground)
                .monospacedDigit()
        }
    }

    private var quickAddCard: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: ShelfwakeSpacing.xs) {
                addTextField
                addMinutesField
                addGoalPicker
                addButton
            }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                addTextField
                HStack(spacing: ShelfwakeSpacing.xs) {
                    addMinutesField
                    addGoalPicker
                    Spacer(minLength: 0)
                    addButton
                }
            }
        }
        .padding(theme.cardPadding)
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous)
                .stroke(theme.border, lineWidth: 1)
        )
    }

    private var addTextField: some View {
        TextField("Park an idea or upcoming task…", text: $newText)
            .textFieldStyle(.plain)
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                    .stroke(theme.border, lineWidth: 1)
            )
            .onSubmit {
                Task { await addItem() }
            }
    }

    private var addMinutesField: some View {
        HStack(spacing: 4) {
            TextField("Min", text: $newMinutes)
                .textFieldStyle(.plain)
                .multilineTextAlignment(.trailing)
                .monospacedDigit()
                .frame(width: 46)
                .padding(.horizontal, 6)
                .padding(.vertical, 6)
                .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                        .stroke(theme.border, lineWidth: 1)
                )
            Text("m")
                .font(.caption)
                .foregroundStyle(theme.mutedForeground)
        }
    }

    private var addGoalPicker: some View {
        Picker("Goal", selection: $selectedGoalId) {
            Text("No goal").tag("")
            ForEach(activeGoals) { goal in
                Text(goal.name).tag(goal.id)
            }
        }
        .pickerStyle(.menu)
        .labelsHidden()
    }

    private var addButton: some View {
        Button("Add") {
            Task { await addItem() }
        }
        .buttonStyle(.borderedProminent)
        .tint(theme.primary)
        .controlSize(.small)
        .disabled(submitting || newText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }

    @ViewBuilder
    private var listSection: some View {
        if loading && items.isEmpty {
            Text("Loading backlog…")
                .font(.caption)
                .foregroundStyle(theme.mutedForeground)
                .padding(.vertical, ShelfwakeSpacing.sm)
        } else if items.isEmpty {
            VStack(spacing: ShelfwakeSpacing.xs) {
                KuroPupView(mood: .resting, width: 48)
                Text("Backlog is empty. Park tasks here for future weeks.")
                    .font(.caption)
                    .foregroundStyle(theme.mutedForeground)
            }
            .frame(maxWidth: .infinity)
            .padding(ShelfwakeSpacing.lg)
            .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous)
                    .stroke(theme.border, lineWidth: 1)
            )
        } else {
            let goals = goalById
            LazyVStack(spacing: ShelfwakeSpacing.xs) {
                ForEach(items) { item in
                    backlogRow(item, goal: item.goalId.flatMap { goals[$0] })
                }
            }
        }
    }

    private func backlogRow(_ item: KuroBlock, goal: KuroGoal?) -> some View {
        let selected = model.selectedBlockIds.contains(item.id)
        let highlighted = model.highlightedBlockId == item.id
        return ViewThatFits(in: .horizontal) {
            HStack(alignment: .center, spacing: ShelfwakeSpacing.sm) {
                backlogRowMain(item, goal: goal)
                Spacer(minLength: ShelfwakeSpacing.xs)
                backlogRowActions(item)
            }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                backlogRowMain(item, goal: goal)
                HStack {
                    Spacer(minLength: 0)
                    backlogRowActions(item)
                }
            }
        }
        .padding(theme.cardPadding)
        .background(selected || highlighted ? theme.primarySoft : theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous)
                .stroke(highlighted ? theme.ring : (selected ? theme.primaryTintBorder : theme.border), lineWidth: highlighted ? 2 : 1)
        )
        .id(item.id)
        .contentShape(Rectangle())
        .draggable(KuroBlockDragPayload(block: item).encodedString())
        .onTapGesture {
            if model.selectionMode {
                model.toggleBlockSelection(item.id)
            }
        }
        .contextMenu {
            Button(selected ? "Deselect" : "Select") {
                model.toggleBlockSelection(item.id)
            }
            Button(role: .destructive) {
                Task {
                    await model.deleteBlock(blockId: item.id)
                    await loadBacklog()
                }
            } label: {
                Label("Delete", systemImage: "trash")
            }
        }
    }

    private func backlogRowMain(_ item: KuroBlock, goal: KuroGoal?) -> some View {
        let selected = model.selectedBlockIds.contains(item.id)
        let title = KuroMarkdownParser.plainText(from: item.textMd)
        return HStack(alignment: .top, spacing: ShelfwakeSpacing.xs) {
            if model.selectionMode {
                Button {
                    model.toggleBlockSelection(item.id)
                } label: {
                    Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                        .font(.system(size: 16))
                        .foregroundStyle(selected ? theme.primary : theme.mutedForeground)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(selected ? "Deselect \(title)" : "Select \(title)")
            }

            Button {
                Task {
                    await model.toggleTodo(blockId: item.id)
                    await loadBacklog()
                }
            } label: {
                Image(systemName: item.done ? "checkmark.square.fill" : "square")
                    .font(.system(size: 16))
                    .foregroundStyle(item.done ? theme.primary : theme.input)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(item.done ? "Mark undone" : "Mark done"): \(KuroMarkdownParser.plainText(from: item.textMd))")

            VStack(alignment: .leading, spacing: 4) {
                KuroInlineMarkdownText(item.textMd, strikethrough: item.done, onOpenURL: model.openSafeURL)
                HStack(spacing: 6) {
                    if let goal {
                        let color = theme.goalColor(hue: goal.hue)
                        Text(goal.name)
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(color)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(color.opacity(theme.isDark ? 0.18 : 0.12), in: Capsule())
                    }
                    if let mins = item.minutes {
                        Text(KuroFormatters.formatMinutes(mins))
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(theme.mutedForeground)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(theme.elevated, in: Capsule())
                            .overlay(Capsule().stroke(theme.border, lineWidth: 1))
                    }
                }
            }
        }
    }

    private func backlogRowActions(_ item: KuroBlock) -> some View {
        let itemTitle = KuroMarkdownParser.plainText(from: item.textMd)
        return HStack(spacing: ShelfwakeSpacing.xs) {
            Menu("Schedule") {
                ForEach(DayKey.all) { day in
                    Button(day.label) {
                        Task { await scheduleItem(blockId: item.id, day: day) }
                    }
                }
            }
            .controlSize(.small)
            .accessibilityLabel("Schedule \(itemTitle)")

            Button(role: .destructive) {
                Task {
                    await model.deleteBlock(blockId: item.id)
                    await loadBacklog()
                }
            } label: {
                Image(systemName: "trash")
                    .foregroundStyle(theme.danger)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Delete \(itemTitle)")
        }
    }

    private func loadBacklog() async {
        loadSeq += 1
        let seq = loadSeq
        do {
            let list = try await model.store.listIcebox()
            guard seq == loadSeq else { return }
            items = list
            loading = false
        } catch {
            guard seq == loadSeq else { return }
            loading = false
            model.showNotice(error.localizedDescription)
        }
    }

    private func addItem() async {
        guard !submitting else { return }
        let submittedText = newText
        let submittedMinutes = newMinutes
        let clean = submittedText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return }
        let trimmedMins = submittedMinutes.trimmingCharacters(in: .whitespacesAndNewlines)
        let mins: Int64? = Int64(trimmedMins).map { max(1, $0) }
        let goal: String? = selectedGoalId.isEmpty ? nil : selectedGoalId
        submitting = true
        defer { submitting = false }
        let revisionBefore = model.uiRevision
        let saved = await model.runMutation({
            _ = try await model.store.addIceboxItem(textMd: clean, minutes: mins, goalId: goal)
        }, toast: "Added item to Backlog")
        if saved {
            if newText == submittedText {
                newText = ""
            }
            if newMinutes == submittedMinutes {
                newMinutes = ""
            }
            if model.uiRevision == revisionBefore {
                await loadBacklog()
            }
        }
    }

    private func scheduleItem(blockId: String, day: DayKey) async {
        let targetWeek = activeWeekStart
        await model.runMutation({
            _ = try await model.store.moveBlockToWeek(blockId: blockId, targetWeekStart: targetWeek, targetDay: day)
        }, toast: "Scheduled to \(day.label)")
        await loadBacklog()
    }
}
