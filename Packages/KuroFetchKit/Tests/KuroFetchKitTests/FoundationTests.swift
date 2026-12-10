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
    }

    func testAllWebPAssetsDecodeViaBundleModule() {
        XCTAssertNotNil(KuroAssets.loadCGImage(name: "logo-round-64", subdirectory: "brand"))
        XCTAssertNotNil(KuroAssets.loadCGImage(name: "logo-round-128", subdirectory: "brand"))
        for name in KuroAssets.expectedMascotNames {
            XCTAssertNotNil(KuroAssets.loadCGImage(name: name, subdirectory: "mascot"), "Missing WebP asset: \(name)")
        }
    }

    func testWcagContrastAcrossAllSurfacesAndAppearances() {
        for surface in ShelfwakeSurface.allCases {
            for scheme in [ColorScheme.light, ColorScheme.dark] {
                for contrast in [ColorSchemeContrast.standard, ColorSchemeContrast.increased] {
                    let theme = KuroTheme(surface: surface, colorScheme: scheme, contrast: contrast)
                    let fgBg = KuroContrastMath.contrastRatio(theme.values.foreground, theme.values.surface)
                    XCTAssertGreaterThanOrEqual(fgBg, 4.5, "fg on surface failed for \(surface) \(scheme) \(contrast)")
                    let mutedBg = KuroContrastMath.contrastRatio(theme.values.mutedForeground, theme.values.surface)
                    XCTAssertGreaterThanOrEqual(mutedBg, 4.5, "mutedForeground on surface failed for \(surface) \(scheme) \(contrast)")
                    let primaryOnSurface = KuroContrastMath.contrastRatio(theme.values.primary, theme.values.surface)
                    XCTAssertGreaterThanOrEqual(primaryOnSurface, 3.0, "primary UI on surface failed for \(surface) \(scheme) \(contrast)")
                    let kelpOnSurface = KuroContrastMath.contrastRatio(theme.goalKelpRGB, theme.values.surface)
                    XCTAssertGreaterThanOrEqual(kelpOnSurface, 3.0, "goalKelp UI on surface failed for \(surface) \(scheme) \(contrast)")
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
