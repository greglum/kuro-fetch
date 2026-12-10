import Foundation

public enum WeekDateHelpers {
    private static let utcCalendar: Calendar = {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(secondsFromGMT: 0) ?? .gmt
        return cal
    }()

    public static func parseIsoUTC(_ iso: String) -> Date? {
        let parts = iso.split(separator: "-")
        guard parts.count == 3,
              let y = Int(parts[0]),
              let m = Int(parts[1]),
              let d = Int(parts[2]) else {
            return nil
        }
        var comps = DateComponents()
        comps.calendar = utcCalendar
        comps.timeZone = utcCalendar.timeZone
        comps.year = y
        comps.month = m
        comps.day = d
        comps.hour = 12
        return utcCalendar.date(from: comps)
    }

    public static func formatIsoUTC(_ date: Date) -> String {
        let comps = utcCalendar.dateComponents([.year, .month, .day], from: date)
        let y = comps.year ?? 1970
        let m = comps.month ?? 1
        let d = comps.day ?? 1
        return String(format: "%04d-%02d-%02d", y, m, d)
    }

    public static func addDays(_ iso: String, _ days: Int) -> String {
        guard let base = parseIsoUTC(iso),
              let next = utcCalendar.date(byAdding: .day, value: days, to: base) else {
            return iso
        }
        return formatIsoUTC(next)
    }

    public static func diffDays(_ fromIso: String, _ toIso: String) -> Int {
        guard let a = parseIsoUTC(fromIso), let b = parseIsoUTC(toIso) else { return 0 }
        return utcCalendar.dateComponents([.day], from: a, to: b).day ?? 0
    }

    public static func mondayOf(iso: String) -> String {
        guard let base = parseIsoUTC(iso) else { return iso }
        let weekday = utcCalendar.component(.weekday, from: base)
        let offsetFromMonday = (weekday + 5) % 7
        return addDays(iso, -offsetFromMonday)
    }

    public static func todayIso(fixedIso: String? = nil) -> String {
        if let fixedIso, !fixedIso.isEmpty {
            return fixedIso
        }
        let now = Date()
        let cal = Calendar.current
        let comps = cal.dateComponents([.year, .month, .day], from: now)
        return String(format: "%04d-%02d-%02d", comps.year ?? 1970, comps.month ?? 1, comps.day ?? 1)
    }

    public static func todayDayKey(fixedIso: String? = nil) -> DayKey {
        if let fixedIso, let d = parseIsoUTC(fixedIso) {
            return dayKeyForWeekday(utcCalendar.component(.weekday, from: d))
        }
        let weekday = Calendar.current.component(.weekday, from: Date())
        return dayKeyForWeekday(weekday)
    }

    public static func dayKeyForWeekday(_ weekday: Int) -> DayKey {
        switch weekday {
        case 2: return .mon
        case 3: return .tue
        case 4: return .wed
        case 5: return .thu
        case 6: return .fri
        default: return .weekend
        }
    }

    public static func dateIso(weekStart: String, dayKey: DayKey) -> String? {
        switch dayKey {
        case .mon: return weekStart
        case .tue: return addDays(weekStart, 1)
        case .wed: return addDays(weekStart, 2)
        case .thu: return addDays(weekStart, 3)
        case .fri: return addDays(weekStart, 4)
        case .weekend: return addDays(weekStart, 5)
        case .notes: return nil
        }
    }

    public static func formatShortDate(_ iso: String) -> String {
        guard let d = parseIsoUTC(iso) else { return iso }
        let fmt = DateFormatter()
        fmt.calendar = utcCalendar
        fmt.timeZone = utcCalendar.timeZone
        fmt.locale = Locale(identifier: "en_US_POSIX")
        fmt.dateFormat = "MMM d"
        return fmt.string(from: d)
    }

    public static func formatMonthDayRange(startIso: String) -> String {
        let endIso = addDays(startIso, 6)
        guard let s = parseIsoUTC(startIso), let e = parseIsoUTC(endIso) else { return startIso }
        let sc = utcCalendar.dateComponents([.year, .month], from: s)
        let ec = utcCalendar.dateComponents([.year, .month], from: e)
        if sc.month == ec.month && sc.year == ec.year {
            let dayFmt = utcCalendar.component(.day, from: e)
            return "\(formatShortDate(startIso))–\(dayFmt)"
        }
        return "\(formatShortDate(startIso))–\(formatShortDate(endIso))"
    }
}

public enum KuroFormatters {
    public static func countLabel(_ count: Int, _ singular: String, plural: String? = nil) -> String {
        "\(count) \(count == 1 ? singular : (plural ?? "\(singular)s"))"
    }

    public static func countLabel(_ count: Int64, _ singular: String, plural: String? = nil) -> String {
        countLabel(Int(count), singular, plural: plural)
    }

    public static func formatMinutes(_ minutes: Int64?) -> String {
        guard let minutes else { return "" }
        if minutes <= 0 { return "0m" }
        let h = minutes / 60
        let m = minutes % 60
        if h == 0 { return "\(m)m" }
        if m == 0 { return "\(h)h" }
        return "\(h)h\(m)m"
    }

    public static func formatHours(_ minutes: Int64) -> String {
        let hrs = Double(minutes) / 60.0
        if minutes == 0 { return "0h" }
        if minutes % 60 == 0 { return "\(minutes / 60)h" }
        return String(format: "%.1fh", hrs)
    }

    public static func formatFocusDuration(seconds: Int) -> String {
        let safe = max(0, seconds)
        let m = safe / 60
        let s = safe % 60
        return String(format: "%02d:%02d", m, s)
    }

    private static let knownActorLabels: [(key: String, label: String)] = [
        ("claude-code", "Claude Code"),
        ("claude", "Claude"),
        ("openai-codex", "Codex"),
        ("codex", "Codex"),
        ("antigravity", "Antigravity"),
        ("agy", "Antigravity"),
        ("grok-build", "Grok Build"),
        ("grok", "Grok"),
        ("cursor", "Grok Build"),
        ("ollama", "Ollama"),
    ]

    public static func isExternalMcpActor(_ actor: String) -> Bool {
        let norm = actor.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return norm == "mcp" || norm.hasPrefix("mcp:")
    }

    public static func isAiActor(_ actor: String) -> Bool {
        let norm = actor.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return norm == "mcp" || norm.hasPrefix("mcp:") || norm == "ai" || norm.hasPrefix("ai:")
    }

    public static func formatActorLabel(_ actor: String) -> String {
        let norm = actor.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if norm == "desktop" { return "Desktop" }
        if norm == "mcp" { return "MCP" }
        if norm == "ai" { return "AI" }

        let slug: String
        if norm.hasPrefix("mcp:") {
            slug = String(norm.dropFirst(4))
        } else if norm.hasPrefix("ai:") {
            slug = String(norm.dropFirst(3))
        } else {
            slug = ""
        }
        guard !slug.isEmpty else { return "Unknown" }

        if let exact = knownActorLabels.first(where: { $0.key == slug }) {
            return exact.label
        }
        if let prefix = knownActorLabels.first(where: { slug.hasPrefix($0.key) }) {
            return prefix.label
        }
        return slug.prefix(1).uppercased() + slug.dropFirst()
    }

    public static func formatActivityTime(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = trimmed.split(separator: "-")
        let date: Date?
        if parts.count == 2, parts[0].count == 13, let ms = Double(parts[0]) {
            date = Date(timeIntervalSince1970: ms / 1000.0)
        } else {
            let iso = ISO8601DateFormatter()
            date = iso.date(from: trimmed)
        }
        guard let date else {
            return String(trimmed.prefix(19)).replacingOccurrences(of: "T", with: " ")
        }
        return date.formatted(date: .abbreviated, time: .shortened)
    }
}
