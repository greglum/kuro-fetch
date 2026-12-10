import SwiftUI

struct PaletteCommand: Identifiable {
    let id: String
    let title: String
    let subtitle: String
    let icon: String
    let keywords: [String]
    let run: @MainActor (AppModel, ColorScheme) async -> Void

    func matches(_ query: String) -> Bool {
        if query.isEmpty { return true }
        let needle = query.lowercased()
        if title.lowercased().contains(needle) || subtitle.lowercased().contains(needle) {
            return true
        }
        return keywords.contains { $0.lowercased().contains(needle) }
    }

    static let all: [PaletteCommand] = [
        PaletteCommand(id: "view-today", title: "Today", subtitle: "Focus view", icon: "sun.max", keywords: ["today", "focus", "day"]) { model, _ in
            await model.selectView(.today)
        },
        PaletteCommand(id: "view-week", title: "This Week", subtitle: "5-day + notes grid", icon: "calendar", keywords: ["week", "grid"]) { model, _ in
            await model.selectView(.week)
        },
        PaletteCommand(id: "view-review", title: "Review", subtitle: "Triage, goal balance & digest", icon: "checkmark.seal", keywords: ["review", "triage", "digest"]) { model, _ in
            await model.selectView(.review)
        },
        PaletteCommand(id: "view-workback", title: "Workback", subtitle: "Capacity-aware timeline planner", icon: "arrow.left.to.line", keywords: ["workback", "timeline", "dag"]) { model, _ in
            await model.selectView(.workback)
        },
        PaletteCommand(id: "view-backlog", title: "Backlog", subtitle: "Parked upcoming items", icon: "tray", keywords: ["backlog", "icebox", "parked"]) { model, _ in
            await model.selectView(.backlog)
        },
        PaletteCommand(id: "view-archive", title: "Archive", subtitle: "Past weekly snapshots", icon: "archivebox", keywords: ["archive", "past", "history"]) { model, _ in
            await model.selectView(.archive)
        },
        PaletteCommand(id: "modal-capture", title: "Quick Capture", subtitle: "Capture todo with duration or #goal", icon: "plus.circle", keywords: ["capture", "add", "quick"]) { model, _ in
            model.openModal(.capture)
        },
        PaletteCommand(id: "modal-ask", title: "Ask Kuro", subtitle: "AI planning & rebalance", icon: "sparkles", keywords: ["ask", "ai", "plan", "rebalance"]) { model, _ in
            model.openModal(.ask)
        },
        PaletteCommand(id: "modal-activity", title: "Activity Log", subtitle: "Recent edits & undo timeline", icon: "clock.arrow.circlepath", keywords: ["activity", "log", "undo", "mcp"]) { model, _ in
            model.openModal(.activity)
        },
        PaletteCommand(id: "modal-goals", title: "Goals", subtitle: "Create, edit or archive goals", icon: "tag", keywords: ["goals", "colors"]) { model, _ in
            model.openModal(.goals)
        },
        PaletteCommand(id: "modal-routines", title: "Routines", subtitle: "Recurring weekly habits", icon: "repeat", keywords: ["routines", "recurring", "habits"]) { model, _ in
            model.openModal(.routines)
        },
        PaletteCommand(id: "modal-settings", title: "Settings", subtitle: "Theme, capacity, vault & backups", icon: "gearshape", keywords: ["settings", "preferences", "backup", "restore"]) { model, _ in
            model.openModal(.settings)
        },
        PaletteCommand(id: "action-sync-calendar", title: "Sync Calendar", subtitle: "Refresh Mac Calendar events for current week", icon: "arrow.triangle.2.circlepath", keywords: ["calendar", "sync", "eventkit"]) { model, _ in
            await model.syncCalendar()
        },
        PaletteCommand(id: "action-rollover", title: "Rollover Week", subtitle: "Carry unfinished todos from last week", icon: "arrow.uturn.right", keywords: ["rollover", "carry"]) { model, _ in
            await model.triggerRollover()
        },
        PaletteCommand(id: "action-prep-meetings", title: "Prep Meetings", subtitle: "Create 15m prep todos before meetings", icon: "person.2", keywords: ["prep", "meetings", "calendar"]) { model, _ in
            model.openModal(.prepMeetings)
        },
        PaletteCommand(id: "action-toggle-theme", title: "Toggle Light/Dark", subtitle: "Switch color appearance", icon: "circle.lefthalf.filled", keywords: ["theme", "dark", "light", "appearance"]) { model, scheme in
            await model.toggleTheme(systemColorScheme: scheme)
        },
    ]
}
