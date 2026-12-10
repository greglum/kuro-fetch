import Foundation

/// Typed drag payload for moving blocks. Encoded as `kuro-block:v1:` + JSON so drop targets that
/// accept `String` can reject text dragged in from other apps instead of treating it as a block id.
public struct KuroBlockDragPayload: Codable, Sendable, Equatable {
    public static let prefix = "kuro-block:v1:"
    /// Real payloads are well under this; anything longer is not ours.
    public static let maxEncodedBytes = 2048

    public let blockId: String
    public let sourceWeekId: String
    public let sourceDayKey: DayKey

    public init(blockId: String, sourceWeekId: String, sourceDayKey: DayKey) {
        self.blockId = blockId
        self.sourceWeekId = sourceWeekId
        self.sourceDayKey = sourceDayKey
    }

    public init(block: KuroBlock) {
        self.init(blockId: block.id, sourceWeekId: block.weekId, sourceDayKey: block.dayKey)
    }

    public func encodedString() -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let data = try? encoder.encode(self), let json = String(data: data, encoding: .utf8) else {
            return ""
        }
        return Self.prefix + json
    }

    /// Nil for anything that is not a well-formed Kuro Fetch block payload.
    public static func decode(_ raw: String) -> KuroBlockDragPayload? {
        guard raw.utf8.count <= maxEncodedBytes, raw.hasPrefix(prefix) else { return nil }
        let json = raw.dropFirst(prefix.count)
        guard let payload = try? JSONDecoder().decode(KuroBlockDragPayload.self, from: Data(json.utf8)) else {
            return nil
        }
        let blank = { (s: String) in s.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
        guard !blank(payload.blockId), !blank(payload.sourceWeekId) else { return nil }
        return payload
    }

    /// Guarded placement request built from where the block was when the drag started.
    public func placeRequest(targetWeekStart: String, targetDay: DayKey, beforeBlockId: String? = nil) -> PlaceBlockRequest {
        PlaceBlockRequest(
            blockId: blockId,
            expectedWeekId: sourceWeekId,
            expectedDayKey: sourceDayKey,
            targetWeekStart: targetWeekStart,
            targetDay: targetDay,
            beforeBlockId: beforeBlockId
        )
    }
}
