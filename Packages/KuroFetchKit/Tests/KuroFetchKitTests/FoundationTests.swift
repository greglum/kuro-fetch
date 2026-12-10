import XCTest
import SwiftUI
import Shelfwake
@testable import KuroFetchKit

final class FoundationTests: XCTestCase {
    func testMarkdownSafetyAndTokens() {
        let parsed = KuroMarkdownParser.tokenize(
            "Ship **WAL** & `fts5` *fast* ~~old~~ [Docs](https://example.com) [Wiki](https://en.wikipedia.org/wiki/Foo_(bar)) and [Bad](javascript:alert(1))"
        )
        XCTAssertTrue(parsed.contains(.strong("WAL")))
        XCTAssertTrue(parsed.contains(.code("fts5")))
        XCTAssertTrue(parsed.contains(.emphasis("fast")))
        XCTAssertTrue(parsed.contains(.strike("old")))
        XCTAssertTrue(parsed.contains(.link(label: "Docs", url: URL(string: "https://example.com")!)))
        XCTAssertTrue(parsed.contains(.link(label: "Wiki", url: URL(string: "https://en.wikipedia.org/wiki/Foo_(bar)")!)))
        XCTAssertTrue(parsed.contains(.text(" and Bad")))
        XCTAssertFalse(parsed.contains(where: {
            if case .link(let label, _) = $0 { return label == "Bad" }
            return false
        }))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("javascript:alert(1)"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("file:///etc/passwd"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("https://ok.com\nbad"))
        XCTAssertNil(KuroMarkdownParser.sanitizeExternalURL("obsidian://new?vault=main&file=x"))
        XCTAssertNotNil(KuroMarkdownParser.sanitizeExternalURL("obsidian://open?vault=main"))
        XCTAssertEqual(KuroMarkdownParser.plainText(from: "**Hi** [Kuro](https://kuro.dev) `x`"), "Hi Kuro x")
        XCTAssertEqual(KuroMarkdownParser.plainText(from: #"Budget \*Q1\*"#), "Budget *Q1*")
        XCTAssertEqual(KuroMarkdownParser.plainText(from: #"C:\Users\greg and \\*bold*"#), #"C:\Users\greg and \bold"#)
        let escapedTokens = KuroMarkdownParser.tokenize(#"**a \*\* b** `\*` [Q1 \[draft\]](https://example.com)"#)
        XCTAssertTrue(escapedTokens.contains(.strong("a ** b")))
        XCTAssertTrue(escapedTokens.contains(.code(#"\*"#)))
        XCTAssertTrue(escapedTokens.contains(.link(label: "Q1 [draft]", url: URL(string: "https://example.com")!)))
    }

    func testGoalPaletteOrderAndFormatters() {
        let theme = KuroTheme(surface: .slate, colorScheme: .light, contrast: .standard)
        XCTAssertEqual(theme.goalRGBPalette.count, 6)
        XCTAssertEqual(theme.goalRGB(hue: 4).red, theme.goalKelpRGB.red, accuracy: 0.0001)
        XCTAssertEqual(theme.goalRGB(hue: 5).red, theme.values.input.red, accuracy: 0.0001)
        XCTAssertEqual(KuroFormatters.formatMinutes(0), "0m")
        XCTAssertEqual(KuroFormatters.formatMinutes(90), "1h30m")
        XCTAssertEqual(KuroFormatters.formatActorLabel("mcp:claude"), "Claude")
        XCTAssertEqual(KuroFormatters.formatActorLabel("mcp:cursor"), "Grok Build")
        XCTAssertEqual(KuroFormatters.formatActorLabel("ai:codex"), "Codex")
        XCTAssertTrue(KuroFormatters.isExternalMcpActor("mcp"))
        XCTAssertFalse(KuroFormatters.isExternalMcpActor("ai:claude"))
        XCTAssertTrue(KuroFormatters.isAiActor("ai"))

        XCTAssertEqual(WeekDateHelpers.formatShortDate("2026-01-05"), "Jan 5")
        XCTAssertEqual(WeekDateHelpers.formatShortDate("2026-12-09"), "Dec 9")

        XCTAssertEqual(WeekDateHelpers.formatLongDay("2026-12-09"), "Wednesday, December 9")

        let expectedActivityDate = Date(timeIntervalSince1970: 1796811300) // 2026-12-09T10:15:00Z
        let expectedActivityStr = expectedActivityDate.formatted(date: .abbreviated, time: .shortened)
        XCTAssertEqual(KuroFormatters.formatActivityTime("2026-12-09T10:15:00Z"), expectedActivityStr)
        XCTAssertEqual(KuroFormatters.formatActivityTime("1796811300000-0"), expectedActivityStr)
    }

    func testTodayIsoUsesLocalGregorianAcrossCalendarPreferencesAndNearMidnight() {
        let pst = TimeZone(secondsFromGMT: -8 * 3600)!
        var gregorian = Calendar(identifier: .gregorian)
        gregorian.timeZone = pst

        let beforeMidnight = gregorian.date(from: DateComponents(
            timeZone: pst, year: 2026, month: 12, day: 9, hour: 23, minute: 59, second: 30
        ))!
        let afterMidnight = gregorian.date(from: DateComponents(
            timeZone: pst, year: 2026, month: 12, day: 10, hour: 0, minute: 0, second: 30
        ))!

        for identifier in [Calendar.Identifier.buddhist, .japanese, .gregorian] {
            var cal = Calendar(identifier: identifier)
            cal.timeZone = pst
            XCTAssertEqual(
                WeekDateHelpers.todayIso(fixedIso: nil, now: beforeMidnight, calendar: cal),
                "2026-12-09",
                "Failed for calendar \(identifier) before midnight"
            )
            XCTAssertEqual(
                WeekDateHelpers.todayIso(fixedIso: nil, now: afterMidnight, calendar: cal),
                "2026-12-10",
                "Failed for calendar \(identifier) after midnight"
            )
            XCTAssertEqual(
                WeekDateHelpers.todayIso(fixedIso: "2026-12-25", now: beforeMidnight, calendar: cal),
                "2026-12-25"
            )
        }
    }

    func testSaturatingMinuteAggregatesDoNotTrapOnInt64Max() {
        let ev1 = KuroBlock(
            id: "e1", weekId: "wk-2026-12-07", dayKey: .mon, kind: .event,
            textMd: "Standup", done: false, minutes: Int64.max - 10, carries: 0,
            goalId: nil, sortKey: "a", updatedAt: "2026-12-09T09:00:00Z"
        )
        let ev2 = KuroBlock(
            id: "e2", weekId: "wk-2026-12-07", dayKey: .mon, kind: .event,
            textMd: "Sync", done: false, minutes: 25, carries: 0,
            goalId: nil, sortKey: "b", updatedAt: "2026-12-09T09:00:00Z"
        )
        XCTAssertEqual(KuroFormatters.totalEventMinutes(in: [ev1, ev2]), Int64.max)

        let goalRows = [
            GoalBalanceRow(goalId: "g1", goalName: "Core", hue: 0, doneMinutes: Int64.max - 5, openMinutes: 20, doneCount: 1, openCount: 1),
            GoalBalanceRow(goalId: "g2", goalName: "Extra", hue: 1, doneMinutes: 30, openMinutes: 15, doneCount: 1, openCount: 1),
        ]
        let summary = KuroFormatters.goalBalanceSummary(goalRows)
        XCTAssertEqual(summary.totalMinutes, Int64.max)
        XCTAssertEqual(summary.maxRowMinutes, Int64.max)

        let normalRows = [
            GoalBalanceRow(goalId: "g1", goalName: "Core", hue: 0, doneMinutes: 60, openMinutes: 30, doneCount: 1, openCount: 1),
        ]
        let normalSummary = KuroFormatters.goalBalanceSummary(normalRows)
        XCTAssertEqual(normalSummary.totalMinutes, 90)
        XCTAssertEqual(normalSummary.maxRowMinutes, 90)
        XCTAssertEqual(KuroFormatters.formatMinutes(normalSummary.totalMinutes), "1h30m")
    }

    func testAllWebPAssetsDecodeViaBundleModule() {
        XCTAssertNotNil(KuroAssets.loadCGImage(name: "logo-round-64", subdirectory: "brand"))
        XCTAssertNotNil(KuroAssets.loadCGImage(name: "logo-round-128", subdirectory: "brand"))
        for name in KuroAssets.expectedMascotNames {
            XCTAssertNotNil(KuroAssets.loadCGImage(name: name, subdirectory: "mascot"), "Missing WebP asset: \(name)")
        }
    }

    func testWcagContrastAcrossAllSurfacesAndAppearances() {
        let textPairs: [(String, KeyPath<ShelfwakeModeValues, ShelfwakeRGB>, KeyPath<ShelfwakeModeValues, ShelfwakeRGB>)] = [
            ("foreground/surface", \.foreground, \.surface),
            ("foreground/background", \.foreground, \.background),
            ("foreground/panel", \.foreground, \.panel),
            ("foreground/elevated", \.foreground, \.elevated),
            ("mutedForeground/surface", \.mutedForeground, \.surface),
            ("mutedForeground/panel", \.mutedForeground, \.panel),
            ("primaryForeground/primary", \.primaryForeground, \.primary),
            ("accentForeground/accent", \.accentForeground, \.accent),
            ("successForeground/success", \.successForeground, \.success),
            ("warningForeground/warning", \.warningForeground, \.warning),
            ("dangerForeground/danger", \.dangerForeground, \.danger),
            ("aiForeground/ai", \.aiForeground, \.ai),
        ]
        let uiOnSurface: [(String, KeyPath<ShelfwakeModeValues, ShelfwakeRGB>)] = [
            ("primary", \.primary), ("accent", \.accent), ("success", \.success),
            ("warning", \.warning), ("danger", \.danger), ("ai", \.ai),
            ("input", \.input), ("ring", \.ring),
        ]
        for surface in KuroSurface.allCases {
            for scheme in [ColorScheme.light, ColorScheme.dark] {
                for contrast in [ColorSchemeContrast.standard, ColorSchemeContrast.increased] {
                    let theme = KuroTheme(kuroSurface: surface, colorScheme: scheme, contrast: contrast)
                    let v = theme.values
                    let label = "\(surface) \(scheme) \(contrast)"
                    for (name, fg, bg) in textPairs {
                        let ratio = KuroContrastMath.contrastRatio(v[keyPath: fg], v[keyPath: bg])
                        XCTAssertGreaterThanOrEqual(ratio, 4.5, "\(name) text failed for \(label)")
                    }
                    for (name, key) in uiOnSurface {
                        let ratio = KuroContrastMath.contrastRatio(v[keyPath: key], v.surface)
                        XCTAssertGreaterThanOrEqual(ratio, 3.0, "\(name) UI on surface failed for \(label)")
                    }
                    if contrast == .increased {
                        let borderRatio = KuroContrastMath.contrastRatio(v.border, v.surface)
                        XCTAssertGreaterThanOrEqual(borderRatio, 3.0, "border on surface failed in High Contrast for \(label)")
                    }
                    let kelpOnSurface = KuroContrastMath.contrastRatio(theme.goalKelpRGB, v.surface)
                    XCTAssertGreaterThanOrEqual(kelpOnSurface, 3.0, "goalKelp UI on surface failed for \(label)")
                }
            }
        }
    }

    @MainActor
    func testAppModelBootAndActionsWithFixtureStore() async {
        let store = FixtureStoreClient()
        let model = AppModel(store: store, launchConfig: KuroLaunchConfig())
        await model.boot()
        XCTAssertTrue(model.isBooted)
        XCTAssertNotNil(model.week)
        await model.addBlock(dayKey: .mon, kind: .todo, textMd: "Write SwiftUI views")
        XCTAssertTrue(model.week?.bucket(for: .mon).blocks.contains(where: { $0.textMd == "Write SwiftUI views" }) ?? false)
        await model.loadWorkbackPlans()
        XCTAssertNotNil(model.workback.computed)
        model.shutdown()
    }
}
