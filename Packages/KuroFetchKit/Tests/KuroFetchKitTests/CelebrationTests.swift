import XCTest
import Shelfwake
@testable import KuroFetchKit

final class CelebrationTests: XCTestCase {
    func testParticleTrajectoriesAreDeterministicAcrossLifetime() {
        let duration = KuroCelebrationParticles.duration
        for kind in KuroCelebrationKind.allCases {
            let start = KuroCelebrationParticles.particles(kind: kind, elapsed: 0)
            XCTAssertEqual(start.count, KuroCelebrationParticles.count(for: kind))
            for p in start {
                XCTAssertEqual(p.x, KuroCelebrationParticles.origin.x, accuracy: 1e-9)
                XCTAssertEqual(p.y, KuroCelebrationParticles.origin.y, accuracy: 1e-9)
                XCTAssertEqual(p.opacity, 0, accuracy: 1e-9)
            }
            XCTAssertEqual(KuroCelebrationParticles.particles(kind: kind, elapsed: -1), start)

            let mid = KuroCelebrationParticles.particles(kind: kind, elapsed: duration / 2)
            XCTAssertEqual(mid, KuroCelebrationParticles.particles(kind: kind, elapsed: duration / 2))
            XCTAssertEqual(Set(mid.map(\.role)).count, KuroCelebrationRole.allCases.count)
            for p in mid {
                XCTAssertEqual(p.opacity, 1, accuracy: 1e-9, "fully visible mid-flight")
                XCTAssertEqual(p.scale, 1, accuracy: 1e-9)
                XCTAssertTrue((0 ... 1).contains(p.x), "particle \(p.index) left the canvas at x=\(p.x)")
            }
            XCTAssertLessThan(mid[mid.count / 2].y, KuroCelebrationParticles.origin.y, "center particle still rising")
            XCTAssertLessThan(mid.first!.x, KuroCelebrationParticles.origin.x)
            XCTAssertGreaterThan(mid.last!.x, KuroCelebrationParticles.origin.x)

            let late = KuroCelebrationParticles.particles(kind: kind, elapsed: duration * 0.99)
            XCTAssertTrue(late.allSatisfy { $0.opacity < 0.01 }, "burst fades out before the end")

            XCTAssertTrue(KuroCelebrationParticles.particles(kind: kind, elapsed: duration).isEmpty)
            XCTAssertTrue(KuroCelebrationParticles.particles(kind: kind, elapsed: duration + 5).isEmpty)
        }
    }

    func testReducedMotionAndHarnessSuppressAnimationAndFinishImmediately() {
        let event = KuroCelebrationEvent(kind: .todayComplete)
        typealias Overlay = KuroCelebrationOverlay
        XCTAssertTrue(Overlay.shouldAnimate(event: event, harnessMode: false, reduceMotion: false))
        XCTAssertFalse(Overlay.shouldAnimate(event: nil, harnessMode: false, reduceMotion: false))
        XCTAssertFalse(Overlay.shouldAnimate(event: event, harnessMode: true, reduceMotion: false))
        XCTAssertFalse(Overlay.shouldAnimate(event: event, harnessMode: false, reduceMotion: true))
        XCTAssertEqual(Overlay.finishDelay(animated: false), 0)
        XCTAssertEqual(Overlay.finishDelay(animated: true), KuroCelebrationParticles.duration)
    }

    func testFeedbackPlanIsSilentInHarnessAndGentleOtherwise() {
        for kind in KuroCelebrationKind.allCases {
            XCTAssertNil(KuroFeedbackPlayer.plan(kind: kind, soundEffectsEnabled: true, harnessMode: true))
            let muted = KuroFeedbackPlayer.plan(kind: kind, soundEffectsEnabled: false, harnessMode: false)
            XCTAssertEqual(muted?.haptic, true)
            XCTAssertNil(muted?.soundName)
            let audible = KuroFeedbackPlayer.plan(kind: kind, soundEffectsEnabled: true, harnessMode: false)
            XCTAssertLessThanOrEqual(audible?.volume ?? 1, 0.35)
        }
        XCTAssertEqual(KuroFeedbackPlayer.soundName(for: .todayComplete), "Pop")
        XCTAssertEqual(KuroFeedbackPlayer.soundName(for: .weekReviewed), "Glass")
        XCTAssertEqual(KuroFeedbackPlayer.soundName(for: .focusFinished), "Glass")
    }

    func testKuroSurfaceNamesFallbacksAndParsing() {
        XCTAssertEqual(KuroSurface.allCases.map(\.displayName), ["Slate", "Oceanic", "Linen", "Cedar"])
        XCTAssertEqual(KuroSurface.allCases.map(\.shelfwakeFallback), [.slate, .oceanic, .oceanic, .slate])
        for shelfwake in ShelfwakeSurface.allCases {
            XCTAssertEqual(KuroSurface(shelfwake: shelfwake).shelfwakeFallback, shelfwake)
        }
        XCTAssertEqual(KuroSurface.from("linen"), .linen)
        XCTAssertEqual(KuroSurface.from(" Cedar "), .cedar)
        XCTAssertEqual(KuroSurface.from("oceanic"), .oceanic)
        XCTAssertEqual(KuroSurface.from("unknown"), .slate)
        XCTAssertEqual(KuroSurface.from(nil), .slate)

        let legacy = KuroTheme(surface: .oceanic, colorScheme: .light)
        XCTAssertEqual(legacy.surface, .oceanic)
        XCTAssertTrue(legacy.usesCardShadow)
        XCTAssertTrue(KuroTheme(kuroSurface: .linen, colorScheme: .light).usesCardShadow)
        XCTAssertFalse(KuroTheme(kuroSurface: .cedar, colorScheme: .light).usesCardShadow)
        XCTAssertFalse(KuroTheme(kuroSurface: .linen, colorScheme: .dark).usesCardShadow)
    }
}
