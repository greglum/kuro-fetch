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
        todayIso(fixedIso: fixedIso, now: Date(), calendar: .current)
    }

    internal static func todayIso(fixedIso: String? = nil, now: Date, calendar: Calendar) -> String {
        if let fixedIso, !fixedIso.isEmpty {
            return fixedIso
        }
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = calendar.timeZone
        let comps = cal.dateComponents([.year, .month, .day], from: now)
        return String(format: "%04d-%02d-%02d", comps.year ?? 1970, comps.month ?? 1, comps.day ?? 1)
    }

    public static func todayDayKey(fixedIso: String? = nil) -> DayKey {
        todayDayKey(fixedIso: fixedIso, now: Date(), calendar: .current)
    }

    internal static func todayDayKey(fixedIso: String? = nil, now: Date, calendar: Calendar) -> DayKey {
        if let fixedIso, let d = parseIsoUTC(fixedIso) {
            return dayKeyForWeekday(utcCalendar.component(.weekday, from: d))
        }
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = calendar.timeZone
        let weekday = cal.component(.weekday, from: now)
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

    private static let shortDateStyle = Date.FormatStyle(
        locale: Locale(identifier: "en_US_POSIX"),
        calendar: utcCalendar,
        timeZone: utcCalendar.timeZone
    )
    .month(.abbreviated)
    .day()

    private static let longDayStyle = Date.FormatStyle(
        locale: Locale(identifier: "en_US"),
        calendar: utcCalendar,
        timeZone: utcCalendar.timeZone
    )
    .weekday(.wide)
    .month(.wide)
    .day()

    public static func formatShortDate(_ iso: String) -> String {
        guard let d = parseIsoUTC(iso) else { return iso }
        return shortDateStyle.format(d)
    }

    internal static func formatLongDay(_ iso: String) -> String {
        guard let d = parseIsoUTC(iso) else { return iso }
        return longDayStyle.format(d)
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

    internal static func saturatingAdd(_ lhs: Int64, _ rhs: Int64) -> Int64 {
        let (sum, overflow) = lhs.addingReportingOverflow(rhs)
        guard overflow else { return sum }
        return rhs >= 0 ? Int64.max : Int64.min
    }

    internal static func saturatingSubtract(_ lhs: Int64, _ rhs: Int64) -> Int64 {
        let (diff, overflow) = lhs.subtractingReportingOverflow(rhs)
        guard overflow else { return diff }
        return rhs >= 0 ? Int64.min : Int64.max
    }

    internal static func saturatingMultiply(_ lhs: Int64, _ rhs: Int64) -> Int64 {
        let (product, overflow) = lhs.multipliedReportingOverflow(by: rhs)
        guard overflow else { return product }
        return (lhs >= 0) == (rhs >= 0) ? Int64.max : Int64.min
    }

    internal static func totalEventMinutes(in blocks: [KuroBlock]) -> Int64 {
        struct CalendarDay: Hashable {
            let bucket: DayKey
            let sunday: Bool
        }
        var total: Int64 = 0
        var intervals: [CalendarDay: [(start: Int128, end: Int128)]] = [:]
        for block in blocks where block.kind == .event && !block.textMd.hasPrefix("All day · ") {
            let duration = max(0, block.minutes ?? 0)
            guard duration > 0, let start = eventStartMinute(block.textMd) else {
                total = saturatingAdd(total, duration)
                continue
            }
            let title = block.textMd.dropFirst(10)
            let sunday = block.dayKey == .weekend && title.hasPrefix("Sun · ")
            if block.dayKey == .weekend && !sunday && !title.hasPrefix("Sat · ") {
                total = saturatingAdd(total, duration)
                continue
            }
            let day = CalendarDay(bucket: block.dayKey, sunday: sunday)
            intervals[day, default: []].append((start, start + Int128(duration)))
        }
        for day in intervals.values {
            var coveredUntil: Int128 = 0
            for interval in day.sorted(by: { $0.start < $1.start }) {
                let uncovered = max(0, interval.end - max(interval.start, coveredUntil))
                total = saturatingAdd(total, Int64(uncovered))
                coveredUntil = max(coveredUntil, interval.end)
            }
        }
        return total
    }

    private static func eventStartMinute(_ text: String) -> Int128? {
        let prefix = Array(text.utf8.prefix(10))
        guard prefix.count == 10,
              prefix[0] == 42, prefix[1] == 42, prefix[4] == 58,
              prefix[7] == 42, prefix[8] == 42, prefix[9] == 32,
              prefix[2..<4].allSatisfy({ (48...57).contains($0) }),
              prefix[5..<7].allSatisfy({ (48...57).contains($0) }),
              let hours = Int128(String(decoding: prefix[2..<4], as: UTF8.self)),
              let minutes = Int128(String(decoding: prefix[5..<7], as: UTF8.self)),
              (0..<24).contains(hours), (0..<60).contains(minutes) else { return nil }
        return hours * 60 + minutes
    }

    internal static func goalBalanceSummary(_ rows: [GoalBalanceRow]) -> (totalMinutes: Int64, maxRowMinutes: Int64) {
        var total: Int64 = 0
        var maxRow: Int64 = 1
        for row in rows {
            let rowTotal = saturatingAdd(max(0, row.doneMinutes), max(0, row.openMinutes))
            total = saturatingAdd(total, rowTotal)
            if rowTotal > maxRow {
                maxRow = rowTotal
            }
        }
        return (total, maxRow)
    }

    internal static func clampedFocusMinutes(_ rawMinutes: Int64) -> Int {
        let maxMinutes = Int.max / 60
        if rawMinutes <= 1 { return 1 }
        if rawMinutes >= Int64(maxMinutes) { return maxMinutes }
        return Int(rawMinutes)
    }

    internal static func clampedFocusMinutes(_ rawMinutes: Int) -> Int {
        let maxMinutes = Int.max / 60
        return min(max(1, rawMinutes), maxMinutes)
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
        ("obsidian", "Obsidian"),
    ]

    public static func isExternalMcpActor(_ actor: String) -> Bool {
        let norm = actor.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return norm == "mcp" || norm.hasPrefix("mcp:")
    }

    public static func isConnectorActor(_ actor: String) -> Bool {
        let norm = actor.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return norm == "connector" || norm.hasPrefix("connector:")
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
        if norm == "connector" { return "Connector" }

        let slug: String
        let isConnector: Bool
        if norm.hasPrefix("mcp:") {
            slug = String(norm.dropFirst(4))
            isConnector = false
        } else if norm.hasPrefix("ai:") {
            slug = String(norm.dropFirst(3))
            isConnector = false
        } else if norm.hasPrefix("connector:") {
            slug = String(norm.dropFirst(10))
            isConnector = true
        } else {
            slug = ""
            isConnector = false
        }
        guard !slug.isEmpty else { return "Unknown" }

        if let exact = knownActorLabels.first(where: { $0.key == slug }) {
            return exact.label
        }
        if let prefix = knownActorLabels.first(where: { slug.hasPrefix($0.key) }) {
            return prefix.label
        }
        if isConnector {
            let words = slug.split(whereSeparator: { $0 == "-" || $0 == "_" || $0 == "." })
            if !words.isEmpty {
                return words.map { $0.prefix(1).uppercased() + $0.dropFirst() }.joined(separator: " ")
            }
        }
        return slug.prefix(1).uppercased() + slug.dropFirst()
    }

    private static let isoParserStyle = Date.ISO8601FormatStyle()
    private static let activityDisplayStyle = Date.FormatStyle(date: .abbreviated, time: .shortened)

    public static func displayBlockText(_ textMd: String, kind: BlockKind, hideMeetingTimes: Bool) -> String {
        guard kind == .event && hideMeetingTimes else { return textMd }
        let trimmed = textMd.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("**") else { return textMd }
        let afterOpen = trimmed.dropFirst(2)
        guard let closeRange = afterOpen.range(of: "** ") else { return textMd }
        let badge = String(afterOpen[..<closeRange.lowerBound]).trimmingCharacters(in: .whitespaces)
        let title = String(afterOpen[closeRange.upperBound...]).trimmingCharacters(in: .whitespaces)
        let lower = badge.lowercased()
        let hasDigit = badge.unicodeScalars.contains { CharacterSet.decimalDigits.contains($0) }
        let looksLikeTime = lower == "all day"
            || lower == "all-day"
            || (hasDigit && (badge.contains(":") || lower.hasSuffix("am") || lower.hasSuffix("pm")))
        return (looksLikeTime && !title.isEmpty) ? title : textMd
    }

    public static func formatActivityTime(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = trimmed.split(separator: "-")
        let date: Date?
        if parts.count == 2, parts[0].count == 13, let ms = Double(parts[0]) {
            date = Date(timeIntervalSince1970: ms / 1000.0)
        } else {
            date = try? isoParserStyle.parse(trimmed)
        }
        guard let date else {
            return String(trimmed.prefix(19)).replacingOccurrences(of: "T", with: " ")
        }
        return activityDisplayStyle.format(date)
    }
}
