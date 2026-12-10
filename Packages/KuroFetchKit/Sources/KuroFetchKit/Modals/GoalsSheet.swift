import SwiftUI
import Shelfwake

public struct GoalsSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    @State private var name = ""
    @State private var hue: Int64 = 0
    @State private var busy = false
    @FocusState private var nameFocused: Bool

    public init(model: AppModel) {
        self.model = model
    }

    private var goals: [KuroGoal] {
        model.week?.goals ?? []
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
                    ForEach(0..<theme.goalColors.count, id: \.self) { index in
                        let selected = Int(hue) == index
                        Button {
                            hue = Int64(index)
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
                        .accessibilityLabel("Color \(index + 1)")
                    }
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

            if goals.isEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .happy, width: 42)
                    Text("No active goals yet. Create one above to track goal balance across your week.")
                        .font(.system(size: 12.5))
                        .foregroundStyle(theme.mutedForeground)
                }
            } else {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    ForEach(goals) { goal in
                        HStack(spacing: ShelfwakeSpacing.sm) {
                            Circle()
                                .fill(theme.goalColor(hue: goal.hue))
                                .frame(width: 10, height: 10)
                            Text(goal.name)
                                .font(.system(size: 13))
                                .frame(maxWidth: .infinity, alignment: .leading)
                            KuroSecondaryActionButton("Archive", disabled: busy) {
                                Task { await archiveGoal(goal.id) }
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
            }
        } footer: {
            KuroSecondaryActionButton("Done") {
                model.closeModal(.goals)
            }
        }
        .onAppear {
            name = ""
            nameFocused = true
        }
    }

    private func createGoal() async {
        let clean = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !busy else { return }
        busy = true
        defer { busy = false }
        await model.runMutation {
            _ = try await model.store.createGoal(name: clean, hue: hue)
            name = ""
            hue = (hue + 1) % Int64(theme.goalColors.count)
        }
    }

    private func archiveGoal(_ goalId: String) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        await model.runMutation {
            try await model.store.archiveGoal(goalId: goalId)
        }
    }
}
