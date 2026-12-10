import SwiftUI
import Shelfwake

public struct RoutinesSheet: View {
    @Environment(\.kuroTheme) private var theme
    public let model: AppModel

    @State private var routines: [KuroRoutine] = []
    @State private var text = ""
    @State private var days: Set<DayKey> = [.mon, .wed, .fri]
    @State private var minutesRaw = ""
    @State private var goalId = ""
    @State private var editingRoutineId: String?
    @State private var busy = false
    @FocusState private var textFocused: Bool

    public init(model: AppModel) {
        self.model = model
    }

    private var goals: [KuroGoal] {
        model.week?.goals ?? []
    }

    private var orderedDays: [DayKey] {
        DayKey.scheduleDays.filter { days.contains($0) }
    }

    public var body: some View {
        KuroSheetContainer(
            title: "Routines",
            maxWidth: 560,
            contentSized: true,
            onClose: { model.closeModal(.routines) }
        ) {
            addForm
            Divider().overlay(theme.border)
            routineList
        } footer: {
            KuroPrimaryActionButton(
                "Apply to Week",
                disabled: busy || routines.isEmpty || model.weekStart.isEmpty
            ) {
                Task { await applyToWeek() }
            }

            KuroSecondaryActionButton("Done") {
                model.closeModal(.routines)
            }
        }
        .task {
            await loadRoutines()
            textFocused = true
        }
        .onChange(of: model.uiRevision) { _, _ in
            Task { await loadRoutines() }
        }
    }

    private var addForm: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
            TextField(
                text: $text,
                prompt: Text("New routine (e.g. Inbox zero)…").foregroundStyle(theme.mutedForeground)
            ) {
                EmptyView()
            }
            .kuroModalInput(theme)
            .focused($textFocused)
            .onSubmit {
                Task { await submitForm() }
            }
            .accessibilityLabel("New routine title")

            HStack(spacing: ShelfwakeSpacing.xxs) {
                ForEach(DayKey.scheduleDays, id: \.self) { key in
                    let active = days.contains(key)
                    Button {
                        if active { days.remove(key) } else { days.insert(key) }
                    } label: {
                        Text(key == .weekend ? "Weekend" : key.shortLabel)
                            .font(.system(size: 11.5, weight: active ? .semibold : .regular))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(active ? theme.primarySoft : theme.muted, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
                            .foregroundStyle(active ? theme.primary : theme.foreground)
                            .overlay(
                                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                                    .stroke(active ? theme.primary : theme.border, lineWidth: 1)
                            )
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(active ? .isSelected : [])
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Routine days")

            HStack(spacing: ShelfwakeSpacing.xs) {
                HStack(spacing: 4) {
                    TextField(
                        text: $minutesRaw,
                        prompt: Text("15").foregroundStyle(theme.mutedForeground)
                    ) {
                        EmptyView()
                    }
                    .multilineTextAlignment(.trailing)
                    .monospacedDigit()
                    .kuroModalInput(theme)
                    .frame(width: 56)
                    .accessibilityLabel("Routine minutes")
                    Text("m")
                        .font(.system(size: 12))
                        .foregroundStyle(theme.mutedForeground)
                }

                Picker("Routine goal", selection: $goalId) {
                    Text("No goal").tag("")
                    ForEach(goals) { goal in
                        Text(goal.name).tag(goal.id)
                    }
                }
                .labelsHidden()
                .frame(maxWidth: 200, alignment: .leading)

                Spacer(minLength: 0)

                if editingRoutineId != nil {
                    KuroSecondaryActionButton("Cancel", disabled: busy) {
                        cancelEdit()
                    }
                }
                KuroPrimaryActionButton(
                    editingRoutineId == nil ? "Add Routine" : "Save Changes",
                    disabled: busy || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || orderedDays.isEmpty
                ) {
                    Task { await submitForm() }
                }
            }
        }
    }

    private var routineList: some View {
        let goalById = Dictionary(uniqueKeysWithValues: goals.map { ($0.id, $0) })
        return VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            if routines.isEmpty {
                HStack(spacing: ShelfwakeSpacing.sm) {
                    KuroPupView(mood: .resting, width: 42)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("No recurring routines yet")
                            .font(.system(size: 12.5, weight: .semibold))
                            .foregroundStyle(theme.foreground)
                        Text("Save habits above and apply them across matching days whenever you start a new week.")
                            .font(.system(size: 11.5))
                            .foregroundStyle(theme.mutedForeground)
                    }
                }
                .padding(.vertical, ShelfwakeSpacing.xs)
            } else {
                ForEach(routines) { routine in
                    let goal = routine.goalId.flatMap { goalById[$0] }
                    HStack(alignment: .top, spacing: ShelfwakeSpacing.sm) {
                        VStack(alignment: .leading, spacing: 4) {
                            KuroInlineMarkdownText(routine.textMd, fontSize: 13, onOpenURL: model.openSafeURL)
                            HStack(spacing: ShelfwakeSpacing.xs) {
                                Text(routine.days.map(\.shortLabel).joined(separator: ", "))
                                    .font(.system(size: 11))
                                    .foregroundStyle(theme.mutedForeground)
                                if let mins = routine.minutes {
                                    Text(KuroFormatters.formatMinutes(mins))
                                        .font(.system(size: 11))
                                        .foregroundStyle(theme.mutedForeground)
                                }
                                if let goal {
                                    HStack(spacing: 4) {
                                        Circle()
                                            .fill(theme.goalColor(hue: goal.hue))
                                            .frame(width: 7, height: 7)
                                        Text(goal.name)
                                            .font(.system(size: 11))
                                    }
                                    .padding(.horizontal, 7)
                                    .padding(.vertical, 2)
                                    .background(theme.muted, in: Capsule())
                                }
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)

                        Button {
                            beginEdit(routine)
                        } label: {
                            Image(systemName: "pencil")
                                .font(.system(size: 12))
                                .foregroundStyle(theme.mutedForeground)
                        }
                        .buttonStyle(.plain)
                        .disabled(busy)
                        .accessibilityLabel("Edit routine \(KuroMarkdownParser.plainText(from: routine.textMd))")

                        Button {
                            Task { await deleteRoutine(routine.id) }
                        } label: {
                            Image(systemName: "trash")
                                .font(.system(size: 12))
                                .foregroundStyle(theme.danger)
                        }
                        .buttonStyle(.plain)
                        .disabled(busy)
                        .accessibilityLabel("Delete routine \(KuroMarkdownParser.plainText(from: routine.textMd))")
                    }
                    .padding(ShelfwakeSpacing.sm)
                    .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(
                        RoundedRectangle(cornerRadius: ShelfwakeRadius.sm)
                            .stroke(editingRoutineId == routine.id ? theme.primary : theme.border, lineWidth: 1)
                    )
                }
            }
        }
    }

    private func beginEdit(_ routine: KuroRoutine) {
        editingRoutineId = routine.id
        text = routine.textMd
        days = Set(routine.days)
        minutesRaw = routine.minutes.map(String.init) ?? ""
        goalId = routine.goalId ?? ""
        textFocused = true
    }

    private func cancelEdit() {
        editingRoutineId = nil
        text = ""
        days = [.mon, .wed, .fri]
        minutesRaw = ""
        goalId = ""
    }

    private func submitForm() async {
        if let editingId = editingRoutineId {
            let clean = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !clean.isEmpty, !orderedDays.isEmpty, !busy else { return }
            let mins = Int64(minutesRaw.trimmingCharacters(in: .whitespacesAndNewlines)).flatMap { $0 >= 1 ? $0 : nil }
            busy = true
            defer { busy = false }
            let ok = await model.updateRoutine(
                UpdateRoutineInput(
                    id: editingId,
                    textMd: clean,
                    days: orderedDays,
                    minutes: mins,
                    goalId: goalId.isEmpty ? nil : goalId
                )
            )
            if ok {
                cancelEdit()
                await loadRoutines()
            }
        } else {
            await addRoutine()
        }
    }

    private func loadRoutines() async {
        do {
            routines = try await model.store.listRoutines()
        } catch {
            model.showNotice(error.localizedDescription)
        }
    }

    private func addRoutine() async {
        let submittedText = text
        let submittedMinutes = minutesRaw
        let clean = submittedText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, !orderedDays.isEmpty, !busy else { return }
        let mins = Int64(submittedMinutes.trimmingCharacters(in: .whitespacesAndNewlines)).flatMap { $0 >= 1 ? $0 : nil }
        busy = true
        defer { busy = false }
        do {
            _ = try await model.store.addRoutine(
                AddRoutineInput(textMd: clean, days: orderedDays, minutes: mins, goalId: goalId.isEmpty ? nil : goalId)
            )
            if text == submittedText {
                text = ""
            }
            if minutesRaw == submittedMinutes {
                minutesRaw = ""
            }
            await loadRoutines()
            if !model.weekStart.isEmpty {
                try await model.refresh(targetStart: model.weekStart)
            }
            model.showNotice("Added recurring routine")
        } catch {
            model.showNotice(error.localizedDescription)
        }
    }

    private func deleteRoutine(_ routineId: String) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            try await model.store.deleteRoutine(routineId: routineId)
            await loadRoutines()
            if !model.weekStart.isEmpty {
                try await model.refresh(targetStart: model.weekStart)
            }
            model.showNotice("Removed routine")
        } catch {
            model.showNotice(error.localizedDescription)
        }
    }

    private func applyToWeek() async {
        guard !busy, !model.weekStart.isEmpty else { return }
        busy = true
        defer { busy = false }
        do {
            let count = try await model.store.seedWeekRoutines(weekStart: model.weekStart)
            try await model.refresh(targetStart: model.weekStart)
            let msg = count > 0
                ? "Applied \(KuroFormatters.countLabel(count, "routine item")) to week \(model.weekStart)"
                : "No new routine items needed for week \(model.weekStart)"
            model.showNotice(msg)
        } catch {
            model.showNotice(error.localizedDescription)
        }
    }
}
