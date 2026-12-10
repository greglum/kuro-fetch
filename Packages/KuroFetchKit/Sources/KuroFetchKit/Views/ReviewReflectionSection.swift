import Shelfwake
import SwiftUI

/// "Weekly Wins & Highlights": a Markdown reflection for the open week. Shows rendered inline
/// Markdown, one paragraph per line, and edits in a multiline editor with explicit Save and Cancel.
struct ReviewReflectionSection: View {
    @Environment(\.kuroTheme) private var theme
    let model: AppModel

    @State private var isEditing = false
    @State private var draft = ""
    /// Text the editor opened with. An untouched draft follows background (MCP) updates and never
    /// writes over them on Save.
    @State private var originalDraft = ""
    @State private var editingWeekId: String?
    @State private var saving = false

    private var stored: String { model.week?.reflectionMd ?? "" }
    private var hasChanges: Bool { draft != originalDraft }

    var body: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            header
            if isEditing {
                editor
            } else if stored.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Text("Note what went well, what you finished, and what you want to keep doing.")
                    .font(.caption)
                    .foregroundStyle(theme.mutedForeground)
            } else {
                rendered
            }
        }
        .padding(theme.cardPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous).stroke(theme.border, lineWidth: 1))
        .onChange(of: stored) { _, updated in
            guard isEditing, !hasChanges else { return }
            draft = updated
            originalDraft = updated
        }
        .onChange(of: model.week?.id) { _, next in
            if isEditing && next != editingWeekId { closeEditor() }
        }
    }

    private var header: some View {
        HStack(alignment: .firstTextBaseline) {
            Text("Weekly Wins & Highlights").font(.headline).foregroundStyle(theme.foreground)
            Spacer()
            if !isEditing {
                Button(stored.isEmpty ? "Write Reflection" : "Edit Reflection") { openEditor() }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(model.week == nil)
                    .accessibilityLabel(stored.isEmpty ? "Write weekly reflection" : "Edit weekly reflection")
            }
        }
    }

    private var rendered: some View {
        let lines = stored.components(separatedBy: "\n")
        return VStack(alignment: .leading, spacing: 4) {
            ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                if line.trimmingCharacters(in: .whitespaces).isEmpty {
                    Color.clear.frame(height: 4)
                } else {
                    KuroInlineMarkdownText(line, onOpenURL: model.openSafeURL)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    private var editor: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            TextEditor(text: $draft)
                .font(.system(size: 13))
                .foregroundStyle(theme.foreground)
                .scrollContentBackground(.hidden)
                .padding(6)
                .frame(minHeight: 120, maxHeight: 260)
                .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous).stroke(theme.ring, lineWidth: 1.5))
                .disabled(saving)
                .accessibilityLabel("Weekly reflection")
            HStack(spacing: ShelfwakeSpacing.xs) {
                Text("Formatting: **bold**, *italic*, `highlight`, and links.")
                    .font(.caption2)
                    .foregroundStyle(theme.mutedForeground)
                Spacer()
                Button("Cancel") { closeEditor() }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(saving)
                    .accessibilityLabel("Cancel reflection edit")
                Button(saving ? "Saving…" : "Save") { Task { await save() } }
                    .buttonStyle(.borderedProminent)
                    .tint(theme.primary)
                    .controlSize(.small)
                    .disabled(saving)
                    .accessibilityLabel("Save weekly reflection")
            }
        }
    }

    private func openEditor() {
        draft = stored
        originalDraft = stored
        editingWeekId = model.week?.id
        isEditing = true
    }

    private func closeEditor() {
        isEditing = false
        draft = ""
        originalDraft = ""
        editingWeekId = nil
    }

    private func save() async {
        guard !saving else { return }
        guard hasChanges, model.week?.id == editingWeekId else {
            closeEditor()
            return
        }
        saving = true
        let ok = await model.setWeekReflection(draft)
        saving = false
        if ok { closeEditor() }
    }
}
