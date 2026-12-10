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
        PaletteCommand(id: "view-week", title: "This Week", subtitle: "Your Monday to Friday week", icon: "calendar", keywords: ["week", "grid"]) { model, _ in
            await model.selectView(.week)
        },
        PaletteCommand(id: "view-review", title: "Review", subtitle: "Review unfinished tasks, goals, and weekly summary", icon: "checkmark.seal", keywords: ["review", "triage", "digest", "unfinished"]) { model, _ in
            await model.selectView(.review)
        },
        PaletteCommand(id: "view-workback", title: "Workback", subtitle: "Plan backward from a deadline", icon: "arrow.left.to.line", keywords: ["workback", "timeline", "deadline", "dag"]) { model, _ in
            await model.selectView(.workback)
        },
        PaletteCommand(id: "view-backlog", title: "Backlog", subtitle: "Tasks saved for later", icon: "tray", keywords: ["backlog", "icebox", "parked"]) { model, _ in
            await model.selectView(.backlog)
        },
        PaletteCommand(id: "view-archive", title: "Archive", subtitle: "Previous weeks", icon: "archivebox", keywords: ["archive", "past", "history"]) { model, _ in
            await model.selectView(.archive)
        },
        PaletteCommand(id: "modal-capture", title: "Quick Capture", subtitle: "Add a task with a day, duration, or #goal", icon: "plus.circle", keywords: ["capture", "add", "quick", "task"]) { model, _ in
            model.openModal(.capture)
        },
        PaletteCommand(id: "modal-ask", title: "Ask Kuro", subtitle: "Ask AI to help plan your week", icon: "sparkles", keywords: ["ask", "ai", "plan", "rebalance"]) { model, _ in
            model.openModal(.ask)
        },
        PaletteCommand(id: "modal-activity", title: "Activity Log", subtitle: "Recent changes and undo history", icon: "clock.arrow.circlepath", keywords: ["activity", "log", "undo", "mcp"]) { model, _ in
            model.openModal(.activity)
        },
        PaletteCommand(id: "modal-goals", title: "Goals", subtitle: "Create, edit, or archive goals", icon: "tag", keywords: ["goals", "colors"]) { model, _ in
            model.openModal(.goals)
        },
        PaletteCommand(id: "modal-routines", title: "Routines", subtitle: "Recurring weekly habits", icon: "repeat", keywords: ["routines", "recurring", "habits"]) { model, _ in
            model.openModal(.routines)
        },
        PaletteCommand(id: "modal-settings", title: "Settings", subtitle: "Appearance, daily hours, calendar, AI, and backups", icon: "gearshape", keywords: ["settings", "preferences", "backup", "restore", "connect"]) { model, _ in
            model.openModal(.settings)
        },
        PaletteCommand(id: "modal-help", title: "Kuro Fetch Help", subtitle: "Adding tasks, calendars, connecting AI, and where data lives", icon: "questionmark.circle", keywords: ["help", "guide", "getting started", "calendar", "ai", "data"]) { model, _ in
            model.openHelp()
        },
        PaletteCommand(id: "action-sync-calendar", title: "Sync Calendar", subtitle: "Bring in meetings from Mac Calendar", icon: "arrow.triangle.2.circlepath", keywords: ["calendar", "sync", "eventkit"]) { model, _ in
            await model.syncCalendar()
        },
        PaletteCommand(id: "action-rollover", title: "Bring Unfinished Tasks", subtitle: "Move unfinished tasks from last week into this week", icon: "arrow.uturn.right", keywords: ["rollover", "carry", "unfinished", "move"]) { model, _ in
            await model.triggerRollover()
        },
        PaletteCommand(id: "action-prep-meetings", title: "Prep Meetings", subtitle: "Add a 15-minute prep task before meetings", icon: "person.2", keywords: ["prep", "meetings", "calendar"]) { model, _ in
            model.openModal(.prepMeetings)
        },
        PaletteCommand(id: "action-toggle-theme", title: "Toggle Light/Dark", subtitle: "Switch color appearance", icon: "circle.lefthalf.filled", keywords: ["theme", "dark", "light", "appearance"]) { model, scheme in
            await model.toggleTheme(systemColorScheme: scheme)
        },
    ]
}
