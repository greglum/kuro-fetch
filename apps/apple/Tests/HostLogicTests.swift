import XCTest
import Carbon
import KuroFetchKit

final class HostLogicTests: XCTestCase {
    func testEventKitMapperTimedAllDayDeclinedCanceledAndFree() throws {
        let tz = try XCTUnwrap(TimeZone(identifier: "America/Los_Angeles"))
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = tz
        let start = try XCTUnwrap(cal.date(from: DateComponents(year: 2026, month: 12, day: 9, hour: 9, minute: 30)))
        let end = try XCTUnwrap(cal.date(from: DateComponents(year: 2026, month: 12, day: 9, hour: 10, minute: 15)))

        let timed = EventKitMapper.mapEvent(
            EventKitSnapshot(
                externalIdentifier: "ext-123",
                eventIdentifier: "local-999",
                startDate: start,
                endDate: end,
                occurrenceDate: start,
                title: "Architecture sync",
                isAllDay: false,
                isFreeAvailability: false,
                isCanceled: false,
                isDeclinedByCurrentUser: false
            ),
            timeZone: tz
        )
        XCTAssertEqual(timed.sourcePrefix, "ek")
        XCTAssertEqual(timed.eventId, "ext-123")
        XCTAssertEqual(timed.occurrenceStart, "2026-12-09T09:30")
        XCTAssertEqual(timed.localDate, "2026-12-09")
        XCTAssertEqual(timed.startTimeLabel, "09:30")
        XCTAssertEqual(timed.minutes, 45)
        XCTAssertFalse(timed.allDay)
        XCTAssertTrue(timed.busy)
        XCTAssertFalse(timed.cancelled)
        XCTAssertFalse(timed.declined)

        let allDay = EventKitMapper.mapEvent(
            EventKitSnapshot(
                externalIdentifier: nil,
                eventIdentifier: "fallback-id",
                startDate: start,
                endDate: end,
                occurrenceDate: nil,
                title: "Focus Day",
                isAllDay: true,
                isFreeAvailability: true,
                isCanceled: true,
                isDeclinedByCurrentUser: true
            ),
            timeZone: tz
        )
        XCTAssertEqual(allDay.eventId, "fallback-id")
        XCTAssertNil(allDay.startTimeLabel)
        XCTAssertNil(allDay.minutes)
        XCTAssertTrue(allDay.allDay)
        XCTAssertFalse(allDay.busy)
        XCTAssertTrue(allDay.cancelled)
        XCTAssertTrue(allDay.declined)
    }

    func testEventKitWeekWindowSpansSevenLocalDays() throws {
        let tz = try XCTUnwrap(TimeZone(identifier: "America/Los_Angeles"))
        let window = try EventKitMapper.weekWindow(for: "2026-12-07", timeZone: tz)
        XCTAssertEqual(Int(window.end.timeIntervalSince(window.start)), 7 * 86_400)
        XCTAssertThrowsError(try EventKitMapper.weekWindow(for: "2026-02-31", timeZone: tz))
        XCTAssertThrowsError(try EventKitMapper.weekWindow(for: "2026-13-01", timeZone: tz))

        let emptyExternal = EventKitMapper.mapEvent(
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
        XCTAssertEqual(emptyExternal.eventId, "local-ev-42")
    }

    func testHotkeyParserValidatesModifiersAndKeys() {
        let parsed = HotkeySpec.parse("CmdOrCtrl+Alt+W")
        XCTAssertEqual(parsed?.keyCode, UInt32(kVK_ANSI_W))
        XCTAssertEqual(parsed?.carbonModifiers, UInt32(cmdKey) | UInt32(optionKey))

        let multi = HotkeySpec.parse("Ctrl+Shift+Space")
        XCTAssertEqual(multi?.keyCode, UInt32(kVK_Space))
        XCTAssertEqual(multi?.carbonModifiers, UInt32(controlKey) | UInt32(shiftKey))

        XCTAssertNil(HotkeySpec.parse("W"))
        XCTAssertNil(HotkeySpec.parse("Cmd+"))
        XCTAssertNil(HotkeySpec.parse("Cmd+W+K"))
        XCTAssertNil(HotkeySpec.parse("Cmd++W"))
        XCTAssertNil(HotkeySpec.parse("+Cmd+W"))
        XCTAssertNil(HotkeySpec.parse("Cmd+W+"))

        MainActor.assumeIsolated {
            let manager = GlobalHotkeyManager()
            XCTAssertFalse(manager.isRegisteredForTesting)
            let badStatus = manager.register(shortcut: "W") {}
            XCTAssertTrue(badStatus.hasPrefix("unavailable"), "expected unavailable for invalid syntax, got \(badStatus)")
            XCTAssertFalse(manager.isRegisteredForTesting)

            let regStatus = manager.register(shortcut: "Ctrl+Alt+Shift+Cmd+Slash") {}
            if regStatus.hasPrefix("active") {
                XCTAssertTrue(manager.isRegisteredForTesting)
            }
            manager.unregister()
            XCTAssertFalse(manager.isRegisteredForTesting)
        }
    }

    func testBenchRecorderAndHarnessIsolationChecks() {
        let recorder = BenchRecorder()
        let line = recorder.formatLine(stamps: [("store_open", 12.34)], totalMs: 45.67)
        XCTAssertEqual(line, "store_open_ms=12.34 total_to_data_paint_ms=45.67\n")

        let logDir = FileManager.default.temporaryDirectory.appendingPathComponent("kf_bench_\(UUID().uuidString)")
        let logFile = logDir.appendingPathComponent("bench.log")
        defer { try? FileManager.default.removeItem(at: logDir) }
        for idx in 0..<4 {
            let run = BenchRecorder()
            run.stamp("step_\(idx)")
            run.finishFrame1(env: ["KURO_FETCH_BENCH_LOG": logFile.path])
        }
        let written = (try? String(contentsOf: logFile, encoding: .utf8)) ?? ""
        XCTAssertEqual(written.split(separator: "\n").count, 4)

        MainActor.assumeIsolated {
            let runner = HarnessRunner()
            var liveCfg = KuroLaunchConfig()
            liveCfg.harnessMode = true
            liveCfg.seedFixture = false
            XCTAssertFalse(runner.validateEnvironment(config: liveCfg, env: [:]))
            XCTAssertTrue(runner.validateEnvironment(config: liveCfg, env: ["KURO_FETCH_DB": "/tmp/kf_safe/test.db"]))

            var fixtureCfg = KuroLaunchConfig()
            fixtureCfg.harnessMode = true
            fixtureCfg.seedFixture = true
            let prodPath = (NSHomeDirectory() as NSString)
                .appendingPathComponent("Library/Application Support/com.greglum.kuro-fetch/kuro-fetch.db")
            XCTAssertFalse(runner.validateEnvironment(config: fixtureCfg, env: ["KURO_FETCH_DB": prodPath]))
            XCTAssertTrue(runner.validateEnvironment(config: fixtureCfg, env: [:]))
        }
    }
}
