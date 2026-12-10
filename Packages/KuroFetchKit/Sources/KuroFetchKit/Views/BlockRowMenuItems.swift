import SwiftUI

/// Context and overflow menu items for a week grid row. Shared by the row's context menu and its
/// "Actions" button so both stay in sync.
struct BlockRowMenuItems: View {
    let model: AppModel
    let block: KuroBlock
    let goals: [KuroGoal]
    let canMoveUp: Bool
    let canMoveDown: Bool
    let onMoveUp: (() -> Void)?
    let onMoveDown: (() -> Void)?
    let onEdit: () -> Void

    private var isSelected: Bool {
        model.selectedBlockIds.contains(block.id)
    }

    private var activeGoals: [KuroGoal] {
        BlockGoalMenuItems.activeGoals(goals, for: block)
    }

    var body: some View {
        Button {
            model.toggleBlockSelection(block.id)
        } label: {
            Label(isSelected ? "Deselect" : "Select", systemImage: isSelected ? "checkmark.circle.fill" : "checkmark.circle")
        }

        Button(action: onEdit) {
            Label("Edit", systemImage: "pencil")
        }

        Menu {
            MoveBlockMenuContent(model: model, block: block, includeBacklog: false)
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
                BlockGoalMenuItems(model: model, block: block, goals: goals)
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
}

/// Goal choices for a block: active goals plus the block's current goal even if archived.
struct BlockGoalMenuItems: View {
    let model: AppModel
    let block: KuroBlock
    let goals: [KuroGoal]

    static func activeGoals(_ goals: [KuroGoal], for block: KuroBlock) -> [KuroGoal] {
        goals.filter { !$0.archived || $0.id == block.goalId }
    }

    var body: some View {
        ForEach(Self.activeGoals(goals, for: block)) { g in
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
}
