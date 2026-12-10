import SwiftUI
import Shelfwake

public struct GoalsSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    private static let hueNames = ["Blue", "Teal", "Green", "Amber", "Copper", "Slate"]

    @State private var name = ""
    @State private var hue: Int64 = 0
    @State private var allGoals: [KuroGoal] = []
    @State private var loaded = false
    @State private var editingGoalId: String?
    @State private var editName = ""
    @State private var editHue: Int64 = 0
    @State private var showArchived = false
    @State private var busy = false
    @FocusState private var nameFocused: Bool

    public init(model: AppModel) {
        self.model = model
    }

    private var activeGoals: [KuroGoal] {
        loaded ? allGoals.filter { !$0.archived } : (model.week?.goals ?? [])
    }

    private var archivedGoals: [KuroGoal] {
        allGoals.filter(\.archived)
    }

    public var body: some View {
        KuroSheetContainer(
            title: "Goals",
            maxWidth: 560,
            contentSized: true,
            onClose: { model.closeModal(.goals) }
        ) {
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
                TextField(
                    text: $name,
                    prompt: Text("New goal name…").foregroundStyle(theme.mutedForeground)
                ) {
                    EmptyView()
                }
                .kuroModalInput(theme)
                .focused($nameFocused)
                .onSubmit {
                    Task { await createGoal() }
                }
                .accessibilityLabel("New goal name")

                HStack(spacing: ShelfwakeSpacing.xs) {
                    swatchStrip(selectedHue: hue) { hue = $0 }
                        .padding(.leading, 2)

                    Spacer()

                    KuroPrimaryActionButton(
                        "Add Goal",
                        disabled: name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || busy
                    ) {
                        Task { await createGoal() }
                    }
                }
            }

            Divider().overlay(theme.border)

            if activeGoals.isEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .happy, width: 42)
                    Text("No active goals yet. Create one above to track goal balance across your week.")
                        .font(.system(size: 12.5))
                        .foregroundStyle(theme.mutedForeground)
                }
            } else {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    ForEach(activeGoals) { goal in
                        goalRow(goal)
                    }
                }
            }

            if !archivedGoals.isEmpty {
                DisclosureGroup("Archived Goals (\(archivedGoals.count))", isExpanded: $showArchived) {
                    VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                        ForEach(archivedGoals) { goal in
                            HStack(spacing: ShelfwakeSpacing.sm) {
                                Circle()
                                    .fill(theme.goalColor(hue: goal.hue))
                                    .frame(width: 10, height: 10)
                                Text(goal.name)
                                    .font(.system(size: 13))
                                    .foregroundStyle(theme.mutedForeground)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                KuroSecondaryActionButton("Restore", disabled: busy) {
                                    Task { await setGoalArchived(goal.id, archived: false) }
                                }
                                .accessibilityLabel("Restore \(goal.name)")
                            }
                            .padding(.horizontal, ShelfwakeSpacing.sm)
                            .padding(.vertical, ShelfwakeSpacing.xs)
                            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
                            .overlay(
                                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                                    .stroke(theme.border, lineWidth: 1)
                            )
                        }
                    }
                    .padding(.top, 4)
                }
                .font(.system(size: 12, weight: .semibold))
            }
        } footer: {
            KuroSecondaryActionButton("Done") {
                model.closeModal(.goals)
            }
        }
        .task {
            name = ""
            nameFocused = true
            await reloadGoals()
        }
        .onChange(of: model.uiRevision) { _, _ in
            Task { await reloadGoals() }
        }
    }

    @ViewBuilder
    private func goalRow(_ goal: KuroGoal) -> some View {
        if editingGoalId == goal.id {
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                TextField("Goal name", text: $editName)
                    .kuroModalInput(theme)
                    .onSubmit { Task { await saveEdit(goal.id) } }
                    .accessibilityLabel("Edit goal name for \(goal.name)")

                HStack(spacing: ShelfwakeSpacing.xs) {
                    swatchStrip(selectedHue: editHue) { editHue = $0 }
                    Spacer()
                    KuroSecondaryActionButton("Cancel", disabled: busy) {
                        editingGoalId = nil
                    }
                    KuroPrimaryActionButton(
                        "Save",
                        disabled: editName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || busy
                    ) {
                        Task { await saveEdit(goal.id) }
                    }
                }
            }
            .padding(ShelfwakeSpacing.sm)
            .background(theme.elevated, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous).stroke(theme.primary, lineWidth: 1))
        } else {
            HStack(spacing: ShelfwakeSpacing.sm) {
                Circle()
                    .fill(theme.goalColor(hue: goal.hue))
                    .frame(width: 10, height: 10)
                Text(goal.name)
                    .font(.system(size: 13))
                    .frame(maxWidth: .infinity, alignment: .leading)
                Button {
                    editingGoalId = goal.id
                    editName = goal.name
                    editHue = goal.hue
                } label: {
                    Image(systemName: "pencil")
                        .font(.system(size: 12))
                        .foregroundStyle(theme.mutedForeground)
                }
                .buttonStyle(.plain)
                .disabled(busy)
                .accessibilityLabel("Edit \(goal.name)")

                KuroSecondaryActionButton("Archive", disabled: busy) {
                    Task { await setGoalArchived(goal.id, archived: true) }
                }
                .accessibilityLabel("Archive \(goal.name)")
            }
            .padding(.horizontal, ShelfwakeSpacing.sm)
            .padding(.vertical, ShelfwakeSpacing.xs)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                    .stroke(theme.border, lineWidth: 1)
            )
        }
    }

    private func swatchStrip(selectedHue: Int64, onSelect: @escaping (Int64) -> Void) -> some View {
        HStack(spacing: ShelfwakeSpacing.xs) {
            ForEach(0..<theme.goalColors.count, id: \.self) { index in
                let selected = Int(selectedHue) == index
                let colorName = index < Self.hueNames.count ? Self.hueNames[index] : "Color \(index + 1)"
                Button {
                    onSelect(Int64(index))
                } label: {
                    Circle()
                        .fill(theme.goalColors[index])
                        .frame(width: 22, height: 22)
                        .overlay(
                            Circle()
                                .stroke(theme.foreground, lineWidth: selected ? 2 : 0)
                                .padding(-2)
                        )
                }
                .buttonStyle(.plain)
                .help(colorName)
                .accessibilityLabel("\(colorName) goal color")
            }
        }
    }

    private func reloadGoals() async {
        allGoals = await model.listAllGoals()
        loaded = true
    }

    private func createGoal() async {
        let submittedName = name
        let clean = submittedName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !busy else { return }
        let submittedHue = hue
        busy = true
        defer { busy = false }
        let saved = await model.runMutation {
            _ = try await model.store.createGoal(name: clean, hue: submittedHue)
        }
        if saved {
            if name == submittedName {
                name = ""
            }
            if hue == submittedHue {
                hue = (submittedHue + 1) % Int64(theme.goalColors.count)
            }
            await reloadGoals()
        }
    }

    private func saveEdit(_ goalId: String) async {
        let clean = editName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !busy else { return }
        busy = true
        defer { busy = false }
        if await model.updateGoal(goalId: goalId, name: clean, hue: editHue) {
            editingGoalId = nil
            await reloadGoals()
        }
    }

    private func setGoalArchived(_ goalId: String, archived: Bool) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        if editingGoalId == goalId && archived {
            editingGoalId = nil
        }
        if await model.updateGoal(goalId: goalId, archived: archived) {
            await reloadGoals()
        }
    }
}
