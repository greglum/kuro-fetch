import Foundation

public enum DayKey: String, CaseIterable, Codable, Sendable, Identifiable {
    case mon, tue, wed, thu, fri, weekend, notes

    public var id: String { rawValue }
    public static let all: [DayKey] = [.mon, .tue, .wed, .thu, .fri, .weekend, .notes]
    public static let weekdays: [DayKey] = [.mon, .tue, .wed, .thu, .fri]
    public static let scheduleDays: [DayKey] = [.mon, .tue, .wed, .thu, .fri, .weekend]

    public var isWeekday: Bool {
        switch self {
        case .mon, .tue, .wed, .thu, .fri: return true
        case .weekend, .notes: return false
        }
    }

    public var label: String {
        switch self {
        case .mon: return "Monday"
        case .tue: return "Tuesday"
        case .wed: return "Wednesday"
        case .thu: return "Thursday"
        case .fri: return "Friday"
        case .weekend: return "Weekend"
        case .notes: return "Notes"
        }
    }

    public var cardLabel: String {
        self == .notes ? "Notes & Carry-ins" : label
    }

    public var shortLabel: String {
        switch self {
        case .mon: return "Mon"
        case .tue: return "Tue"
        case .wed: return "Wed"
        case .thu: return "Thu"
        case .fri: return "Fri"
        case .weekend: return "Wknd"
        case .notes: return "Notes"
        }
    }

    public var nextDay: DayKey {
        let idx = Self.all.firstIndex(of: self) ?? 0
        return Self.all[(idx + 1) % Self.all.count]
    }
}

public enum BlockKind: String, CaseIterable, Codable, Sendable {
    case todo, text, event
}

public struct KuroBlock: Identifiable, Hashable, Sendable {
    public let id: String
    public var weekId: String
    public var dayKey: DayKey
    public var kind: BlockKind
    public var textMd: String
    public var done: Bool
    public var minutes: Int64?
    public var carries: Int64
    public var goalId: String?
    public var sortKey: String
    public var updatedAt: String

    public init(
        id: String, weekId: String, dayKey: DayKey, kind: BlockKind, textMd: String,
        done: Bool, minutes: Int64?, carries: Int64, goalId: String?, sortKey: String, updatedAt: String
    ) {
        self.id = id
        self.weekId = weekId
        self.dayKey = dayKey
        self.kind = kind
        self.textMd = textMd
        self.done = done
        self.minutes = minutes
        self.carries = carries
        self.goalId = goalId
        self.sortKey = sortKey
        self.updatedAt = updatedAt
    }
}

public struct KuroGoal: Identifiable, Hashable, Sendable {
    public let id: String
    public var name: String
    public var hue: Int64
    public var archived: Bool
    public var updatedAt: String

    public init(id: String, name: String, hue: Int64, archived: Bool, updatedAt: String) {
        self.id = id
        self.name = name
        self.hue = hue
        self.archived = archived
        self.updatedAt = updatedAt
    }
}

public struct KuroSettings: Hashable, Sendable {
    public var theme: String
    public var density: String
    public var surface: String
    public var accent: String
    public var dayHours: Int64
    public var captureShortcut: String
    public var obsidianDir: String?
    public var aiProvider: String?
    public var aiModel: String?
    public var aiOllamaUrl: String?
    public var calendarAutoSync: Bool

    public init(
        theme: String = "system", density: String = "comfortable", surface: String = "slate",
        accent: String = "cerulean", dayHours: Int64 = 8, captureShortcut: String = "CmdOrCtrl+Alt+W",
        obsidianDir: String? = nil, aiProvider: String? = nil, aiModel: String? = nil,
        aiOllamaUrl: String? = nil, calendarAutoSync: Bool = false
    ) {
        self.theme = theme
        self.density = density
        self.surface = surface
        self.accent = accent
        self.dayHours = dayHours
        self.captureShortcut = captureShortcut
        self.obsidianDir = obsidianDir
        self.aiProvider = aiProvider
        self.aiModel = aiModel
        self.aiOllamaUrl = aiOllamaUrl
        self.calendarAutoSync = calendarAutoSync
    }
}

public struct UpdateSettingsPatch: Sendable {
    public var theme: String?
    public var density: String?
    public var surface: String?
    public var accent: String?
    public var dayHours: Int64?
    public var captureShortcut: String?
    public var obsidianDir: String?
    public var aiProvider: String?
    public var aiModel: String?
    public var aiOllamaUrl: String?
    public var calendarAutoSync: Bool?

    public init(
        theme: String? = nil, density: String? = nil, surface: String? = nil, accent: String? = nil,
        dayHours: Int64? = nil, captureShortcut: String? = nil, obsidianDir: String? = nil,
        aiProvider: String? = nil, aiModel: String? = nil, aiOllamaUrl: String? = nil,
        calendarAutoSync: Bool? = nil
    ) {
        self.theme = theme
        self.density = density
        self.surface = surface
        self.accent = accent
        self.dayHours = dayHours
        self.captureShortcut = captureShortcut
        self.obsidianDir = obsidianDir
        self.aiProvider = aiProvider
        self.aiModel = aiModel
        self.aiOllamaUrl = aiOllamaUrl
        self.calendarAutoSync = calendarAutoSync
    }
}

public struct DayBucket: Identifiable, Hashable, Sendable {
    public var id: DayKey { dayKey }
    public let dayKey: DayKey
    public var blocks: [KuroBlock]
    public var plannedMinutes: Int64
    public var openTodos: Int64
    public var doneTodos: Int64

    public init(dayKey: DayKey, blocks: [KuroBlock], plannedMinutes: Int64, openTodos: Int64, doneTodos: Int64) {
        self.dayKey = dayKey
        self.blocks = blocks
        self.plannedMinutes = plannedMinutes
        self.openTodos = openTodos
        self.doneTodos = doneTodos
    }
}

public struct WeekView: Hashable, Sendable {
    public let id: String
    public let startDate: String
    public var intention: String
    public var days: [DayBucket]
    public var goals: [KuroGoal]
    public var settings: KuroSettings
    public var totalOpen: Int64
    public var totalDone: Int64
    public var totalPlannedMinutes: Int64
    public var weekCapacityMinutes: Int64
    public var dataVersion: Int64

    public init(
        id: String, startDate: String, intention: String, days: [DayBucket], goals: [KuroGoal],
        settings: KuroSettings, totalOpen: Int64, totalDone: Int64, totalPlannedMinutes: Int64,
        weekCapacityMinutes: Int64, dataVersion: Int64
    ) {
        self.id = id
        self.startDate = startDate
        self.intention = intention
        self.days = days
        self.goals = goals
        self.settings = settings
        self.totalOpen = totalOpen
        self.totalDone = totalDone
        self.totalPlannedMinutes = totalPlannedMinutes
        self.weekCapacityMinutes = weekCapacityMinutes
        self.dataVersion = dataVersion
    }

    public func bucket(for dayKey: DayKey) -> DayBucket {
        days.first { $0.dayKey == dayKey } ?? DayBucket(
            dayKey: dayKey, blocks: [], plannedMinutes: 0, openTodos: 0, doneTodos: 0
        )
    }
}

public struct AddBlockInput: Sendable {
    public let weekStart: String
    public let dayKey: DayKey
    public let kind: BlockKind
    public let textMd: String
    public let minutes: Int64?
    public let goalId: String?

    public init(weekStart: String, dayKey: DayKey, kind: BlockKind, textMd: String, minutes: Int64? = nil, goalId: String? = nil) {
        self.weekStart = weekStart
        self.dayKey = dayKey
        self.kind = kind
        self.textMd = textMd
        self.minutes = minutes
        self.goalId = goalId
    }
}

public struct RolloverSummary: Hashable, Sendable {
    public let fromWeekStart: String
    public let toWeekStart: String
    public let carriedCount: Int64
    public let skippedExisting: Int64
}

public struct SearchHit: Identifiable, Hashable, Sendable {
    public var id: String { blockId }
    public let blockId: String
    public let weekStart: String
    public let dayKey: DayKey
    public let kind: BlockKind
    public let textMd: String
    public let done: Bool
    public let goalId: String?
}

public struct CalendarEventInput: Hashable, Sendable {
    public let sourcePrefix: String
    public let eventId: String
    public let occurrenceStart: String
    public let localDate: String
    public let startTimeLabel: String?
    public let title: String
    public let minutes: Int64?
    public let allDay: Bool
    public let busy: Bool
    public let cancelled: Bool
    public let declined: Bool

    public init(
        sourcePrefix: String, eventId: String, occurrenceStart: String, localDate: String,
        startTimeLabel: String?, title: String, minutes: Int64?, allDay: Bool, busy: Bool,
        cancelled: Bool, declined: Bool
    ) {
        self.sourcePrefix = sourcePrefix
        self.eventId = eventId
        self.occurrenceStart = occurrenceStart
        self.localDate = localDate
        self.startTimeLabel = startTimeLabel
        self.title = title
        self.minutes = minutes
        self.allDay = allDay
        self.busy = busy
        self.cancelled = cancelled
        self.declined = declined
    }
}

public struct CalendarImportSummary: Hashable, Sendable {
    public let weekStart: String
    public let added: Int64
    public let updated: Int64
    public let restored: Int64
    public let skipped: Int64
    public let removedStale: Int64
}

public struct ExportResult: Hashable, Sendable {
    public let path: String
    public let weekStart: String
    public let preservedNotes: Bool
}

public struct KuroRoutine: Identifiable, Hashable, Sendable {
    public let id: String
    public let textMd: String
    public let days: [DayKey]
    public let minutes: Int64?
    public let goalId: String?
    public let updatedAt: String
}

public struct AddRoutineInput: Sendable {
    public let textMd: String
    public let days: [DayKey]
    public let minutes: Int64?
    public let goalId: String?

    public init(textMd: String, days: [DayKey], minutes: Int64?, goalId: String?) {
        self.textMd = textMd
        self.days = days
        self.minutes = minutes
        self.goalId = goalId
    }
}

public struct GoalBalanceRow: Identifiable, Hashable, Sendable {
    public var id: String { goalId }
    public let goalId: String
    public let goalName: String
    public let hue: Int64
    public let doneMinutes: Int64
    public let openMinutes: Int64
    public let doneCount: Int64
    public let openCount: Int64
}

public struct StaleItem: Identifiable, Hashable, Sendable {
    public var id: String { blockId }
    public let blockId: String
    public let weekStart: String
    public let dayKey: DayKey
    public let textMd: String
    public let carries: Int64
    public let minutes: Int64?
    public let goalId: String?
}

public struct ArchiveWeekSummary: Identifiable, Hashable, Sendable {
    public var id: String { weekId }
    public let weekId: String
    public let startDate: String
    public let intention: String
    public let doneCount: Int64
    public let openCount: Int64
    public let plannedMinutes: Int64
}
