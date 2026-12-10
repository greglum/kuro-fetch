@preconcurrency import EventKit
import Foundation
import KuroFetchKit
import os

public struct EventKitSnapshot: Sendable {
    public let externalIdentifier: String?
    public let eventIdentifier: String?
    public let startDate: Date
    public let endDate: Date?
    public let occurrenceDate: Date?
    public let title: String?
    public let isAllDay: Bool
    public let isFreeAvailability: Bool
    public let isCanceled: Bool
    public let isDeclinedByCurrentUser: Bool

    public init(
        externalIdentifier: String?,
        eventIdentifier: String?,
        startDate: Date,
        endDate: Date?,
        occurrenceDate: Date?,
        title: String?,
        isAllDay: Bool,
        isFreeAvailability: Bool,
        isCanceled: Bool,
        isDeclinedByCurrentUser: Bool
    ) {
        self.externalIdentifier = externalIdentifier
        self.eventIdentifier = eventIdentifier
        self.startDate = startDate
        self.endDate = endDate
        self.occurrenceDate = occurrenceDate
        self.title = title
        self.isAllDay = isAllDay
        self.isFreeAvailability = isFreeAvailability
        self.isCanceled = isCanceled
        self.isDeclinedByCurrentUser = isDeclinedByCurrentUser
    }
}

private struct EventKitDateFormatters {
    let date: DateFormatter
    let time: DateFormatter
    let occurrence: DateFormatter

    init(timeZone: TimeZone) {
        let locale = Locale(identifier: "en_US_POSIX")
        func make(_ format: String) -> DateFormatter {
            let fmt = DateFormatter()
            fmt.locale = locale
            fmt.timeZone = timeZone
            fmt.dateFormat = format
            return fmt
        }
        date = make("yyyy-MM-dd")
        time = make("HH:mm")
        occurrence = make("yyyy-MM-dd'T'HH:mm")
    }
}

public enum EventKitMapper {
    public static func mapEvent(_ snapshot: EventKitSnapshot, timeZone: TimeZone = .current) -> CalendarEventInput {
        mapEvent(snapshot, formatters: EventKitDateFormatters(timeZone: timeZone))
    }

    fileprivate static func mapEvent(_ snapshot: EventKitSnapshot, formatters: EventKitDateFormatters) -> CalendarEventInput {
        let external = snapshot.externalIdentifier?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let evId = external.isEmpty ? (snapshot.eventIdentifier ?? "") : external
        let occStart = formatters.occurrence.string(from: snapshot.occurrenceDate ?? snapshot.startDate)
        let localDate = formatters.date.string(from: snapshot.startDate)
        let startTimeLabel: String? = snapshot.isAllDay ? nil : formatters.time.string(from: snapshot.startDate)

        var mins: Int64?
        if !snapshot.isAllDay, let endDate = snapshot.endDate, endDate > snapshot.startDate {
            let rounded = Int64(llround(endDate.timeIntervalSince(snapshot.startDate) / 60.0))
            if rounded > 0 {
                mins = rounded
            }
        }

        return CalendarEventInput(
            sourcePrefix: "ek",
            eventId: evId,
            occurrenceStart: occStart.isEmpty ? localDate : occStart,
            localDate: localDate,
            startTimeLabel: startTimeLabel,
            title: snapshot.title ?? "",
            minutes: mins,
            allDay: snapshot.isAllDay,
            busy: !snapshot.isFreeAvailability,
            cancelled: snapshot.isCanceled,
            declined: snapshot.isDeclinedByCurrentUser
        )
    }

    public static func weekWindow(for weekStart: String, timeZone: TimeZone = .current) throws -> (start: Date, end: Date) {
        let parts = weekStart.split(separator: "-")
        guard parts.count == 3,
              let y = Int(parts[0]),
              let m = Int(parts[1]),
              let d = Int(parts[2]) else {
            throw KuroStoreError.invalidDate("Invalid weekStart: \(weekStart)")
        }
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = timeZone
        var comps = DateComponents()
        comps.calendar = cal
        comps.timeZone = timeZone
        comps.year = y
        comps.month = m
        comps.day = d
        comps.hour = 0
        comps.minute = 0
        comps.second = 0
        guard comps.isValidDate(in: cal),
              let start = cal.date(from: comps),
              let end = cal.date(byAdding: .day, value: 7, to: start) else {
            throw KuroStoreError.invalidDate("Invalid weekStart: \(weekStart)")
        }
        return (start, end)
    }
}

public enum EventKitSyncService {
    private static let ekQueue = DispatchQueue(label: "com.greglum.kurofetch.eventkit", qos: .userInitiated)
    // Serialized exclusively on `ekQueue`.
    private nonisolated(unsafe) static var sharedStore: EKEventStore?

    private static func eventStoreOnQueue() -> EKEventStore {
        if let existing = sharedStore {
            return existing
        }
        let created = EKEventStore()
        sharedStore = created
        return created
    }

    public static func warmObserverIfAuthorized() {
        guard hasFullAccess() else { return }
        ekQueue.async {
            _ = eventStoreOnQueue()
        }
    }

    public static func hasFullAccess() -> Bool {
        EKEventStore.authorizationStatus(for: .event) == .fullAccess
    }

    public static func syncWeek(weekStart: String, store: any KuroStoreClient) async throws -> CalendarImportSummary {
        guard let summary = try await syncWeekInternal(weekStart: weekStart, store: store, allowPrompt: true) else {
            throw KuroStoreError.io("Calendar permission denied. Allow access in System Settings > Privacy & Security > Calendars, or use Import .ics.")
        }
        return summary
    }

    public static func syncWeekIfAuthorized(weekStart: String, store: any KuroStoreClient) async throws -> CalendarImportSummary? {
        guard hasFullAccess() else { return nil }
        return try await syncWeekInternal(weekStart: weekStart, store: store, allowPrompt: false)
    }

    private static func syncWeekInternal(
        weekStart: String,
        store: any KuroStoreClient,
        allowPrompt: Bool
    ) async throws -> CalendarImportSummary? {
        let window = try EventKitMapper.weekWindow(for: weekStart)
        guard let events = try await fetchEvents(start: window.start, end: window.end, allowPrompt: allowPrompt) else {
            return nil
        }
        return try await store.importCalendarEvents(
            weekStart: weekStart,
            events: events,
            reconcileSourcePrefix: "ek"
        )
    }

    private static func fetchEvents(start: Date, end: Date, allowPrompt: Bool) async throws -> [CalendarEventInput]? {
        try await withCheckedThrowingContinuation { cont in
            ekQueue.async {
                let ekStore = eventStoreOnQueue()
                let status = EKEventStore.authorizationStatus(for: .event)
                if status != .fullAccess {
                    guard allowPrompt else {
                        cont.resume(returning: nil)
                        return
                    }
                    let sem = DispatchSemaphore(value: 0)
                    let authBox = OSAllocatedUnfairLock(initialState: (granted: false, message: nil as String?))

                    ekStore.requestFullAccessToEvents { ok, err in
                        let message = err?.localizedDescription
                        authBox.withLock { state in
                            state = (granted: ok, message: message)
                        }
                        sem.signal()
                    }

                    if sem.wait(timeout: .now() + .seconds(15)) == .timedOut {
                        cont.resume(throwing: KuroStoreError.timeout("Timed out waiting for macOS Calendar permission."))
                        return
                    }
                    let authResult = authBox.withLock { $0 }
                    if !authResult.granted {
                        let msg = authResult.message
                            ?? "Calendar permission denied. Allow access in System Settings > Privacy & Security > Calendars, or use Import .ics."
                        cont.resume(throwing: KuroStoreError.io(msg))
                        return
                    }
                }

                ekStore.reset()
                let pred = ekStore.predicateForEvents(withStart: start, end: end, calendars: nil)
                let rawEvents = ekStore.events(matching: pred)
                let formatters = EventKitDateFormatters(timeZone: .current)
                let mapped: [CalendarEventInput] = rawEvents.compactMap { ev in
                    guard let evStart = ev.startDate else { return nil }
                    let declined = (ev.attendees ?? []).contains {
                        $0.isCurrentUser && $0.participantStatus == .declined
                    }
                    let snap = EventKitSnapshot(
                        externalIdentifier: ev.calendarItemExternalIdentifier,
                        eventIdentifier: ev.eventIdentifier,
                        startDate: evStart,
                        endDate: ev.endDate,
                        occurrenceDate: ev.occurrenceDate,
                        title: ev.title,
                        isAllDay: ev.isAllDay,
                        isFreeAvailability: ev.availability == .free,
                        isCanceled: ev.status == .canceled,
                        isDeclinedByCurrentUser: declined
                    )
                    return EventKitMapper.mapEvent(snap, formatters: formatters)
                }
                cont.resume(returning: mapped)
            }
        }
    }
}
