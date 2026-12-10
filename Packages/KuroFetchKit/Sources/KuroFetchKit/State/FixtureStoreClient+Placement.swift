import Foundation

/// Fixture mirrors of core's weekly reflection, read-only week peek, and guarded block placement.
extension FixtureStoreClient {
    static let iceboxWeekId = "wm-icebox"
    static let iceboxStartDate = "1970-01-05"

    static func isIceboxTarget(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return trimmed == "icebox" || trimmed == "backlog" || trimmed == iceboxStartDate
    }

    /// Same rules as core's `normalize_reflection`: unify line endings, drop trailing whitespace and
    /// leading blank lines, keep the first content line's indentation and inner line breaks.
    static func normalizeReflection(_ raw: String) -> String {
        let unified = raw
            .replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        var body = Substring(unified)
        while let last = body.last, last.isWhitespace { body.removeLast() }
        guard let firstContent = body.firstIndex(where: { !$0.isWhitespace }) else { return "" }
        let lineStart = body[..<firstContent].lastIndex(of: "\n").map { body.index(after: $0) } ?? body.startIndex
        return String(body[lineStart...])
    }

    static func validatedMonday(_ raw: String) throws -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = trimmed.split(separator: "-", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0].count == 4, parts[1].count == 2, parts[2].count == 2,
              parts.allSatisfy({ $0.allSatisfy(\.isASCII) && $0.allSatisfy(\.isNumber) }) else {
            throw KuroStoreError.invalidDate("invalid week start: \(raw)")
        }
        return WeekDateHelpers.mondayOf(iso: trimmed)
    }

    public func setWeekReflection(weekStart: String, reflectionMd: String) async throws -> String {
        let norm = try Self.validatedMonday(weekStart)
        guard norm != Self.iceboxStartDate else {
            throw KuroStoreError.invalidDate("\(weekStart) is reserved for the icebox")
        }
        let clean = Self.normalizeReflection(reflectionMd)
        return try sync {
            materializedWeeks.insert(norm)
            if reflections[norm, default: ""] != clean {
                reflections[norm] = clean
                version += 1
            }
            return clean
        }
    }

    public func peekWeek(weekStart: String) async throws -> WeekView? {
        let norm = try Self.validatedMonday(weekStart)
        guard norm != Self.iceboxStartDate else {
            throw KuroStoreError.invalidDate("\(weekStart) is reserved for the icebox")
        }
        return try sync {
            let wkId = "wk-\(norm)"
            let exists = materializedWeeks.contains(norm)
                || intentions[norm] != nil
                || reflections[norm] != nil
                || reviewedWeeks.contains(norm)
                || blocks.contains { $0.weekId == wkId }
            return exists ? buildWeekViewLocked(norm) : nil
        }
    }

    public func placeBlock(_ request: PlaceBlockRequest) async throws -> KuroBlock {
        let blockId = request.blockId
        let targetWeekId: String
        let day: DayKey
        var targetMonday: String?
        if Self.isIceboxTarget(request.targetWeekStart) {
            targetWeekId = Self.iceboxWeekId
            day = .notes
        } else {
            let monday = try Self.validatedMonday(request.targetWeekStart)
            targetMonday = monday
            targetWeekId = "wk-\(monday)"
            day = request.targetDay
        }
        return try sync {
            guard let idx = blocks.firstIndex(where: { $0.id == blockId }) else {
                throw KuroStoreError.notFound("block \(blockId)")
            }
            let current = blocks[idx]
            guard current.weekId == request.expectedWeekId, current.dayKey == request.expectedDayKey else {
                throw KuroStoreError.validation(
                    "conflict: block \(blockId) is now in \(current.weekId)/\(current.dayKey.rawValue), "
                        + "not \(request.expectedWeekId)/\(request.expectedDayKey.rawValue); refresh and retry"
                )
            }
            var order = blocks
                .filter { $0.weekId == targetWeekId && $0.dayKey == day && $0.id != blockId }
                .sorted { $0.sortKey < $1.sortKey }
                .map(\.id)
            let insertAt: Int
            if let anchor = request.beforeBlockId {
                guard anchor != blockId else {
                    throw KuroStoreError.validation("cannot place a block before itself")
                }
                guard let pos = order.firstIndex(of: anchor) else {
                    throw KuroStoreError.validation(
                        "conflict: anchor block \(anchor) is not in \(targetWeekId)/\(day.rawValue); refresh and retry"
                    )
                }
                insertAt = pos
            } else {
                insertAt = order.count
            }
            order.insert(blockId, at: insertAt)
            if let targetMonday { materializedWeeks.insert(targetMonday) }
            blocks[idx].weekId = targetWeekId
            blocks[idx].dayKey = day
            for (position, id) in order.enumerated() {
                if let j = blocks.firstIndex(where: { $0.id == id }) {
                    blocks[j].sortKey = String(format: "p%05d", position)
                }
            }
            blocks[idx].updatedAt = "2026-12-09T12:00:00Z"
            version += 1
            return blocks[idx]
        }
    }
}
