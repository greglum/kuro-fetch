import Foundation
import SwiftUI

public enum KuroCelebrationKind: String, Sendable, Equatable, CaseIterable {
    case todayComplete
    case weekReviewed
    case focusFinished
}

public struct KuroCelebrationEvent: Identifiable, Sendable, Equatable {
    public let id: UUID
    public let kind: KuroCelebrationKind
    public let createdAt: Date

    public init(id: UUID = UUID(), kind: KuroCelebrationKind, createdAt: Date = Date()) {
        self.id = id
        self.kind = kind
        self.createdAt = createdAt
    }
}

/// Theme role a particle is tinted with. The overlay maps roles to `KuroTheme` colors.
public enum KuroCelebrationRole: Int, Sendable, CaseIterable {
    case primary
    case accent
    case success
    case warning
}

/// One particle sample. `x` and `y` are in unit canvas space (0...1, y grows downward).
public struct KuroCelebrationParticle: Sendable, Equatable {
    public let index: Int
    public let role: KuroCelebrationRole
    public let x: Double
    public let y: Double
    public let opacity: Double
    public let scale: Double
    public let rotation: Double
}

/// Deterministic burst model: the same kind and elapsed time always yield the same particles.
public enum KuroCelebrationParticles {
    public static let duration: TimeInterval = 1.4
    public static let origin: (x: Double, y: Double) = (0.5, 0.62)

    static let gravity = 0.55
    static let spread = Double.pi * 0.8

    public static func count(for kind: KuroCelebrationKind) -> Int {
        switch kind {
        case .todayComplete: 16
        case .weekReviewed: 22
        case .focusFinished: 12
        }
    }

    /// Particles at `elapsed` seconds. Empty once `elapsed >= duration`; negative time clamps to 0.
    public static func particles(kind: KuroCelebrationKind, elapsed: TimeInterval) -> [KuroCelebrationParticle] {
        guard elapsed < duration else { return [] }
        let t = max(elapsed, 0)
        let progress = t / duration
        let n = count(for: kind)
        let seed = seed(for: kind)
        let roles = KuroCelebrationRole.allCases
        return (0 ..< n).map { i in
            let jitter = noise(i, seed)
            let lane = n > 1 ? Double(i) / Double(n - 1) - 0.5 : 0
            let angle = -Double.pi / 2 + spread * lane + (jitter - 0.5) * 0.25
            let speed = 0.30 + 0.20 * noise(i, seed + 7.31)
            let x = origin.x + cos(angle) * speed * t
            let y = origin.y + sin(angle) * speed * t + 0.5 * gravity * t * t
            return KuroCelebrationParticle(
                index: i,
                role: roles[i % roles.count],
                x: x,
                y: y,
                opacity: opacity(progress: progress),
                scale: 0.55 + 0.45 * sin(Double.pi * progress),
                rotation: (jitter - 0.5) * 4 * Double.pi * progress
            )
        }
    }

    /// Quick fade in over the first 8%, hold, then ease out over the last 45%.
    static func opacity(progress p: Double) -> Double {
        let fadeIn = min(1, p / 0.08)
        let tail = max(0, (p - 0.55) / 0.45)
        let fadeOut = 1 - tail * tail * (3 - 2 * tail)
        return max(0, min(1, fadeIn * fadeOut))
    }

    static func seed(for kind: KuroCelebrationKind) -> Double {
        switch kind {
        case .todayComplete: 1.7
        case .weekReviewed: 3.1
        case .focusFinished: 5.3
        }
    }

    /// Stable pseudo-random value in 0..<1. Avoids `hashValue`, which is randomized per process.
    static func noise(_ i: Int, _ seed: Double) -> Double {
        let v = sin(Double(i) * 12.9898 + seed * 78.233) * 43758.5453
        return v - v.rounded(.down)
    }
}

public struct KuroCelebrationOverlay: View {
    public let event: KuroCelebrationEvent?
    public let harnessMode: Bool
    public let onFinished: @MainActor (UUID) -> Void

    @Environment(\.kuroTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var startedAt: Date?

    public init(
        event: KuroCelebrationEvent?,
        harnessMode: Bool,
        onFinished: @escaping @MainActor (UUID) -> Void
    ) {
        self.event = event
        self.harnessMode = harnessMode
        self.onFinished = onFinished
    }

    /// Whether a burst should be drawn. Harness runs and Reduce Motion never animate.
    nonisolated public static func shouldAnimate(event: KuroCelebrationEvent?, harnessMode: Bool, reduceMotion: Bool) -> Bool {
        event != nil && !harnessMode && !reduceMotion
    }

    /// How long to wait before reporting the event finished.
    nonisolated public static func finishDelay(animated: Bool) -> TimeInterval {
        animated ? KuroCelebrationParticles.duration : 0
    }

    public var body: some View {
        let animate = Self.shouldAnimate(event: event, harnessMode: harnessMode, reduceMotion: reduceMotion)
        ZStack {
            if animate, let event, let startedAt {
                TimelineView(.animation) { context in
                    let elapsed = context.date.timeIntervalSince(startedAt)
                    Canvas { gc, size in
                        draw(KuroCelebrationParticles.particles(kind: event.kind, elapsed: elapsed), in: &gc, size: size)
                    }
                }
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .task(id: event?.id) {
            guard let event else { return }
            startedAt = Date()
            let delay = Self.finishDelay(animated: animate)
            if delay > 0 {
                try? await Task.sleep(for: .seconds(delay))
            }
            guard !Task.isCancelled else { return }
            startedAt = nil // stops the TimelineView even if the caller keeps the event
            onFinished(event.id)
        }
    }

    private func draw(_ particles: [KuroCelebrationParticle], in gc: inout GraphicsContext, size: CGSize) {
        let base = max(4, min(size.width, size.height) * 0.018)
        for p in particles where p.opacity > 0 {
            let side = base * p.scale
            let center = CGPoint(x: p.x * size.width, y: p.y * size.height)
            var copy = gc
            copy.opacity = p.opacity
            copy.translateBy(x: center.x, y: center.y)
            copy.rotate(by: .radians(p.rotation))
            let rect = CGRect(x: -side / 2, y: -side * 0.3, width: side, height: side * 0.6)
            copy.fill(Path(roundedRect: rect, cornerRadius: side * 0.18), with: .color(color(for: p.role)))
        }
    }

    private func color(for role: KuroCelebrationRole) -> Color {
        switch role {
        case .primary: theme.primary
        case .accent: theme.accent
        case .success: theme.success
        case .warning: theme.warning
        }
    }
}
