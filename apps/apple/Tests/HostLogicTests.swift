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

        for raw in ["Cmd+Q", "Cmd+W", "Cmd+Space", "Cmd+Tab", "Cmd+H", "Cmd+M", "Cmd+,", "Cmd+Option+Escape"] {
            XCTAssertEqual(HotkeySpec.parse(raw)?.isReservedSystemShortcut, true, raw)
        }
        for raw in ["CmdOrCtrl+Alt+W", "Ctrl+Shift+Space", "Cmd+Option+H", "Cmd+Shift+K"] {
            XCTAssertEqual(HotkeySpec.parse(raw)?.isReservedSystemShortcut, false, raw)
        }
    }

    @MainActor
    func testHotkeyManagerKeepsBindingOnRejectionAndSuspendsCleanly() {
        let probe = HotkeyProbe()
        let manager = GlobalHotkeyManager(
            register: { spec in
                if probe.failNext != noErr {
                    defer { probe.failNext = noErr }
                    return probe.failNext
                }
                probe.armed.append(spec.canonicalString)
                return noErr
            },
            unregister: { probe.releases += 1 }
        )
        XCTAssertEqual(try manager.registerChecked(shortcut: "CmdOrCtrl+Alt+W") {}.get(), "active (CmdOrCtrl+Alt+W)")

        // Invalid or reserved input never touches the live binding.
        XCTAssertThrowsError(try manager.registerChecked(shortcut: "W") {}.get())
        XCTAssertThrowsError(try manager.registerChecked(shortcut: "Cmd+Q") {}.get())
        XCTAssertEqual(probe.releases, 0)
        XCTAssertEqual(manager.activeShortcut, "CmdOrCtrl+Alt+W")
        XCTAssertTrue(manager.isLive)

        // A system refusal re-arms the previous shortcut so the user is never left unbound.
        probe.failNext = OSStatus(eventHotKeyExistsErr)
        let refused = manager.registerChecked(shortcut: "Ctrl+Shift+Space") {}
        XCTAssertThrowsError(try refused.get()) { error in
            XCTAssertTrue(error.localizedDescription.hasPrefix("unavailable (Ctrl+Shift+Space)"))
        }
        XCTAssertEqual(manager.activeShortcut, "CmdOrCtrl+Alt+W")
        XCTAssertTrue(manager.isLive)
        XCTAssertEqual(probe.armed.last, "CmdOrCtrl+Alt+W")

        // Suspend is idempotent; a change made while suspended stays quiet until resume.
        manager.suspend()
        manager.suspend()
        XCTAssertTrue(manager.isSuspended)
        XCTAssertFalse(manager.isLive)
        XCTAssertNoThrow(try manager.registerChecked(shortcut: "Ctrl+Shift+Space") {}.get())
        XCTAssertFalse(manager.isLive)
        XCTAssertEqual(manager.activeShortcut, "Ctrl+Shift+Space")
        XCTAssertTrue(manager.resume())
        XCTAssertTrue(manager.resume())
        XCTAssertFalse(manager.isSuspended)
        XCTAssertTrue(manager.isLive)
        XCTAssertEqual(probe.armed.last, "Ctrl+Shift+Space")
        XCTAssertNil(manager.resumeStatus())

        manager.suspend()
        XCTAssertEqual(manager.resumeStatus(), "active (Ctrl+Shift+Space)")

        manager.suspend()
        probe.failNext = OSStatus(eventHotKeyExistsErr)
        XCTAssertEqual(manager.resumeStatus(), "unavailable (Ctrl+Shift+Space): status \(eventHotKeyExistsErr)")
        XCTAssertFalse(manager.isSuspended)
        XCTAssertFalse(manager.isLive)

        manager.unregister()
        XCTAssertNil(manager.activeShortcut)
        XCTAssertFalse(manager.isLive)
    }

    func testBenchRecorderAndHarnessIsolationChecks() {
        let recorder = BenchRecorder()
        let line = recorder.formatLine(stamps: [("store_open", 12.34)], totalMs: 45.67)
        XCTAssertEqual(line, "store_open_ms=12.34 total_to_data_paint_ms=45.67\n")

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

@MainActor
private final class HotkeyProbe {
    var armed: [String] = []
    var failNext: OSStatus = noErr
    var releases = 0
}
