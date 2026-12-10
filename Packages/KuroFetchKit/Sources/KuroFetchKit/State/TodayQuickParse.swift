import Foundation

public struct TodayQuickParseResult: Sendable, Equatable {
    public let cleanedText: String
    public let minutes: Int64?
    public let goalId: String?
    public let goalName: String?
    public let goalHue: Int64?

    public var isEmpty: Bool { cleanedText.isEmpty }

    public init(cleanedText: String, minutes: Int64?, goalId: String?, goalName: String?, goalHue: Int64?) {
        self.cleanedText = cleanedText
        self.minutes = minutes
        self.goalId = goalId
        self.goalName = goalName
        self.goalHue = goalHue
    }
}

/// Today quick-add parser. Mirrors core's `strip_goal` + `extract_trailing_duration`
/// (crates/core/src/capture.rs, week_math.rs) but skips kind prefixes and day words, because
/// Today input is always a todo for today: `tomorrow`, `mon`, `@` and `-` stay literal.
public enum TodayQuickParse {
    public static func parse(_ raw: String, goals: [KuroGoal]) -> TodayQuickParseResult {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let (afterGoal, goal) = stripGoal(trimmed, goals: goals)
        let (text, minutes) = extractTrailingDuration(afterGoal)
        return TodayQuickParseResult(
            cleanedText: text,
            minutes: minutes,
            goalId: goal?.id,
            goalName: goal?.name,
            goalHue: goal?.hue
        )
    }

    /// Removes the first `#tag` (at the start or after whitespace) that names one active goal.
    static func stripGoal(_ text: String, goals: [KuroGoal]) -> (String, KuroGoal?) {
        for idx in text.indices where text[idx] == "#" {
            let head = text[..<idx]
            if let last = head.last, !last.isWhitespace { continue }
            let rest = text[text.index(after: idx)...]
            let tagEnd = rest.firstIndex(where: \.isWhitespace) ?? rest.endIndex
            guard let goal = matchGoal(String(rest[..<tagEnd]), goals: goals) else { continue }
            let cleaned = trimTrailingWhitespace(head) + text[tagEnd...]
            return (cleaned.trimmingCharacters(in: .whitespacesAndNewlines), goal)
        }
        return (text, nil)
    }

    /// Port of core `match_goal`: exact name, then exact alphanumeric key, then a unique prefix.
    /// Duplicate matches and all-numeric tags stay literal.
    static func matchGoal(_ tag: String, goals: [KuroGoal]) -> KuroGoal? {
        let key = goalKey(tag)
        guard !key.isEmpty else { return nil }
        let active = goals.filter { !$0.archived }
        let lowerTag = tag.lowercased()
        let named = active.filter { $0.name.lowercased() == lowerTag }
        if let first = named.first {
            return named.count == 1 ? first : nil
        }
        if key.unicodeScalars.allSatisfy({ $0.properties.numericType != nil }) {
            return nil
        }
        var exact: KuroGoal?
        var prefix: KuroGoal?
        var prefixCount = 0
        for goal in active {
            let candidate = goalKey(goal.name)
            if candidate == key {
                if exact != nil { return nil }
                exact = goal
            } else if candidate.hasPrefix(key) {
                prefix = goal
                prefixCount += 1
            }
        }
        return exact ?? (prefixCount == 1 ? prefix : nil)
    }

    static func goalKey(_ name: String) -> String {
        var scalars = String.UnicodeScalarView()
        for scalar in name.unicodeScalars
        where scalar.properties.isAlphabetic || scalar.properties.numericType != nil {
            scalars.append(scalar)
        }
        return String(scalars).lowercased()
    }

    /// Splits off the last whitespace-separated token when it is a duration and text remains.
    static func extractTrailingDuration(_ raw: String) -> (String, Int64?) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let split = trimmed.lastIndex(where: \.isWhitespace) else { return (trimmed, nil) }
        let tail = String(trimmed[trimmed.index(after: split)...])
        if let mins = parseDurationToken(tail) {
            let clean = trimTrailingWhitespace(trimmed[..<split])
            if !clean.isEmpty { return (clean, mins) }
        }
        return (trimmed, nil)
    }

    /// Port of core `parse_duration_token`: `30m`, `1h`, `1.5h`, `1h30`, `1h30m`; 1...1440 minutes.
    /// `45min` is not a core token, so it stays in the text.
    static func parseDurationToken(_ token: String) -> Int64? {
        let lower = asciiLowercased(token.trimmingCharacters(in: .whitespacesAndNewlines))
        guard !lower.isEmpty else { return nil }
        if let hIdx = lower.firstIndex(of: "h") {
            let hoursText = lower[..<hIdx]
            let minutesText = lower[lower.index(after: hIdx)...]
            // Swift's Double parser also takes hex floats, which Rust's f64 parser rejects.
            guard !hoursText.contains("x"), let hours = Double(hoursText), hours >= 0, hours.isFinite else {
                return nil
            }
            var extra: Int64 = 0
            if !minutesText.isEmpty {
                let clean = minutesText.hasSuffix("m") ? minutesText.dropLast() : minutesText
                guard let parsed = Int64(clean) else { return nil }
                extra = parsed
            }
            // Rust's `as i64` saturates; Swift's Int64(_:) would trap on out-of-range values.
            let scaled = (hours * 60).rounded()
            let hourMinutes: Int64 = scaled >= 9.2e18 ? Int64.max : Int64(scaled)
            let (total, overflow) = hourMinutes.addingReportingOverflow(extra)
            guard !overflow, (1...1440).contains(total) else { return nil }
            return total
        }
        if lower.hasSuffix("m"), let mins = Int64(lower.dropLast()), (1...1440).contains(mins) {
            return mins
        }
        return nil
    }

    private static func asciiLowercased(_ text: String) -> String {
        var scalars = String.UnicodeScalarView()
        for scalar in text.unicodeScalars {
            if (65...90).contains(scalar.value), let lower = Unicode.Scalar(scalar.value + 32) {
                scalars.append(lower)
            } else {
                scalars.append(scalar)
            }
        }
        return String(scalars)
    }

    private static func trimTrailingWhitespace(_ text: Substring) -> String {
        var out = text
        while let last = out.last, last.isWhitespace { out.removeLast() }
        return String(out)
    }
}
