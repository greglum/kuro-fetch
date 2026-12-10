import Foundation

#if canImport(AppKit) && !targetEnvironment(macCatalyst)
import AppKit
#endif

/// What a celebration should play. Pure so tests can check it without making sound.
public struct KuroFeedbackPlan: Sendable, Equatable {
    public let haptic: Bool
    public let soundName: String?
    public let volume: Float
}

/// Gentle sound and haptic cues for celebrations. macOS only; a no-op elsewhere.
public enum KuroFeedbackPlayer {
    public static let volume: Float = 0.3

    public static func soundName(for kind: KuroCelebrationKind) -> String {
        switch kind {
        case .todayComplete: "Pop"
        case .weekReviewed, .focusFinished: "Glass"
        }
    }

    /// Nil in harness mode. Otherwise the haptic always fires and sound follows the user setting.
    public static func plan(kind: KuroCelebrationKind, soundEffectsEnabled: Bool, harnessMode: Bool) -> KuroFeedbackPlan? {
        guard !harnessMode else { return nil }
        return KuroFeedbackPlan(
            haptic: true,
            soundName: soundEffectsEnabled ? soundName(for: kind) : nil,
            volume: volume
        )
    }

    @MainActor
    public static func play(kind: KuroCelebrationKind, soundEffectsEnabled: Bool, harnessMode: Bool) {
        guard let plan = plan(kind: kind, soundEffectsEnabled: soundEffectsEnabled, harnessMode: harnessMode) else {
            return
        }
        #if canImport(AppKit) && !targetEnvironment(macCatalyst)
        if plan.haptic {
            NSHapticFeedbackManager.defaultPerformer.perform(.levelChange, performanceTime: .default)
        }
        if let name = plan.soundName,
           let shared = NSSound(named: NSSound.Name(name)),
           let sound = shared.copy() as? NSSound {
            // Play a copy so the shared system sound keeps its default volume.
            sound.volume = plan.volume
            current?.stop()
            current = sound
            sound.play()
        }
        #endif
    }

    #if canImport(AppKit) && !targetEnvironment(macCatalyst)
    @MainActor private static var current: NSSound?
    #endif
}
