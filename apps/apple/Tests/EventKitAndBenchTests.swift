import XCTest
import KuroFetchKit

final class EventKitAndBenchTests: XCTestCase {
    func testEventKitRejectsInvalidDatesAndEmptyExternalIdFallsBack() throws {
        let tz = try XCTUnwrap(TimeZone(identifier: "America/Los_Angeles"))
        let window = try EventKitMapper.weekWindow(for: "2026-12-07", timeZone: tz)
        XCTAssertThrowsError(try EventKitMapper.weekWindow(for: "2026-02-31", timeZone: tz)) { err in
            XCTAssertTrue(err is KuroStoreError, "unexpected error type: \(err)")
        }
        XCTAssertThrowsError(try EventKitMapper.weekWindow(for: "2026-13-01", timeZone: tz)) { err in
            XCTAssertTrue(err is KuroStoreError, "unexpected error type: \(err)")
        }

        let mapped = EventKitMapper.mapEvent(
            EventKitSnapshot(
                externalIdentifier: "",
                eventIdentifier: "local-ev-42",
                startDate: window.start,
                endDate: window.start.addingTimeInterval(1800),
                occurrenceDate: window.start,
                title: "Sync",
                isAllDay: false,
                isFreeAvailability: false,
                isCanceled: false,
                isDeclinedByCurrentUser: false
            ),
            timeZone: tz
        )
        XCTAssertEqual(mapped.eventId, "local-ev-42")
    }

    func testBenchRecorderAppendsAtomicallyAcrossRuns() {
        let logDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("kf_bench_\(UUID().uuidString)", isDirectory: true)
        let logFile = logDir.appendingPathComponent("bench.log")
        defer { try? FileManager.default.removeItem(at: logDir) }

        for idx in 0..<4 {
            let run = BenchRecorder()
            run.stamp("step_\(idx)")
            run.finishFrame1(env: ["KURO_FETCH_BENCH_LOG": logFile.path])
        }

        let written = (try? String(contentsOf: logFile, encoding: .utf8)) ?? ""
        let lines = written.split(separator: "\n")
        XCTAssertEqual(lines.count, 4)
        for idx in 0..<4 {
            XCTAssertTrue(lines[idx].contains("step_\(idx)_ms="), "missing step_\(idx) in line \(lines[idx])")
        }
    }
}
