@preconcurrency import EventKit
import Foundation
import KuroFetchKit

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
    }
}

public enum EventKitMapper {
    public static func mapEvent(_ snapshot: EventKitSnapshot, timeZone: TimeZone = .current) -> CalendarEventInput {
        mapEvent(snapshot, formatters: EventKitDateFormatters(timeZone: timeZone))
    }

    fileprivate static func mapEvent(_ snapshot: EventKitSnapshot, formatters: EventKitDateFormatters) -> CalendarEventInput {
        let external = snapshot.externalIdentifier?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let evId = external.isEmpty ? (snapshot.eventIdentifier ?? "") : external
        let occurrence = snapshot.occurrenceDate.map { date in
            // All-day occurrences float with the system time zone in EventKit.
            snapshot.isAllDay ? formatters.date.string(from: date) : String(Int64(date.timeIntervalSince1970))
        } ?? ""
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
            occurrenceStart: occurrence,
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

    private static let selectionKey = "macCalendarSelection"

    public static var selectedCalendarIDs: Set<String>? {
        UserDefaults.standard.stringArray(forKey: selectionKey).map(Set.init)
    }

    public static func saveCalendarSelection(_ ids: Set<String>) {
        UserDefaults.standard.set(ids.sorted(), forKey: selectionKey)
    }

    public static func hasFullAccess() -> Bool {
        EKEventStore.authorizationStatus(for: .event) == .fullAccess
    }

    public static func calendarAccess() async -> MacCalendarAccess {
        switch EKEventStore.authorizationStatus(for: .event) {
        case .notDetermined, .writeOnly:
            return .notAsked
        case .fullAccess:
            return await withCheckedContinuation { continuation in
                ekQueue.async {
                    guard hasFullAccess() else {
                        continuation.resume(returning: .denied)
                        return
                    }
                    let store = eventStoreOnQueue()
                    store.reset()
                    let calendars = store.calendars(for: .event).map {
                        MacCalendarChoice(id: $0.calendarIdentifier, name: $0.title, account: $0.source.title)
                    }.sorted {
                        let byAccount = $0.account.localizedStandardCompare($1.account)
                        if byAccount != .orderedSame { return byAccount == .orderedAscending }
                        return $0.name.localizedStandardCompare($1.name) == .orderedAscending
                    }
                    continuation.resume(returning: .granted(calendars))
                }
            }
        default:
            return .denied
        }
    }

    private static let permissionDenied = KuroStoreError.io(
        "Kuro Fetch needs calendar access to import events. Open System Settings > Privacy & Security > Calendars and allow full access for Kuro Fetch."
    )

    public static func requestAccess() async throws {
        let status = EKEventStore.authorizationStatus(for: .event)
        if status == .fullAccess { return }
        guard status == .notDetermined || status == .writeOnly else { throw permissionDenied }
        let granted: Bool = try await withCheckedThrowingContinuation { continuation in
            ekQueue.async {
                eventStoreOnQueue().requestFullAccessToEvents { granted, error in
                    if let error {
                        continuation.resume(throwing: KuroStoreError.io(
                            "macOS could not grant calendar access. \(error.localizedDescription)"
                        ))
                    } else {
                        continuation.resume(returning: granted)
                    }
                }
            }
        }
        guard granted else { throw permissionDenied }
    }

    public static func syncWeek(weekStart: String, store: any KuroStoreClient) async throws -> CalendarImportSummary {
        try await requestAccess()
        guard let summary = try await syncWeekIfAuthorized(weekStart: weekStart, store: store) else {
            throw permissionDenied
        }
        return summary
    }

    public static func syncWeekIfAuthorized(weekStart: String, store: any KuroStoreClient) async throws -> CalendarImportSummary? {
        guard hasFullAccess() else { return nil }
        let timeZone = TimeZone.current
        let window = try EventKitMapper.weekWindow(for: weekStart, timeZone: timeZone)
        guard let events = await fetchEvents(start: window.start, end: window.end, timeZone: timeZone) else {
            return nil
        }
        return try await store.importCalendarEvents(
            weekStart: weekStart,
            events: events,
            reconcileSourcePrefix: "ek"
        )
    }

    private static func fetchEvents(start: Date, end: Date, timeZone: TimeZone) async -> [CalendarEventInput]? {
        await withCheckedContinuation { cont in
            ekQueue.async {
                guard hasFullAccess() else {
                    cont.resume(returning: nil)
                    return
                }
                let ekStore = eventStoreOnQueue()
                ekStore.reset()
                let selected = selectedCalendarIDs
                let available = ekStore.calendars(for: .event)
                let calendars = available.filter { selected?.contains($0.calendarIdentifier) ?? true }
                guard !calendars.isEmpty else {
                    cont.resume(returning: hasFullAccess() ? [] : nil)
                    return
                }
                let pred = ekStore.predicateForEvents(withStart: start, end: end, calendars: calendars)
                let rawEvents = ekStore.events(matching: pred).sorted { $0.compareStartDate(with: $1) == .orderedAscending }
                let formatters = EventKitDateFormatters(timeZone: timeZone)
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
                    let mapped = EventKitMapper.mapEvent(snap, formatters: formatters)
                    return mapped.eventId.isEmpty ? nil : mapped
                }
                cont.resume(returning: hasFullAccess() ? mapped : nil)
            }
        }
    }
}
