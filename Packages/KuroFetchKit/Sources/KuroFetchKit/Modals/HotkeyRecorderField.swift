import Shelfwake
import SwiftUI
#if canImport(AppKit) && !targetEnvironment(macCatalyst)
import AppKit
import Carbon.HIToolbox
#endif

/// Rules for a recorded global shortcut. Platform-free so they can be tested anywhere. Output uses
/// the tokens the host's `HotkeySpec.parse` accepts (`Cmd`, `Ctrl`, `Alt`, `Shift`, and keys
/// a-z, 0-9, Space, Return, Tab, Comma, Period, Slash).
enum HotkeyCaptureRules {
    enum Outcome: Equatable {
        case cancel
        case reject(String)
        case accept(String)
    }

    static let supportedKeys: Set<String> = Set("abcdefghijklmnopqrstuvwxyz0123456789".map(String.init))
        .union(["space", "return", "tab", "comma", "period", "slash"])

    /// Cmd-only combos macOS owns. Matches the host's `HotkeySpec.isReservedSystemShortcut`.
    static let reservedCommandKeys: Set<String> = ["q", "w", "tab", "space", "h", "m", "comma", "period"]

    /// `key` is a lowercase token (`"w"`, `"space"`, `"escape"`), or nil for keys with no token.
    static func evaluate(key: String?, command: Bool, option: Bool, control: Bool, shift: Bool) -> Outcome {
        let anyModifier = command || option || control || shift
        if key == "escape" {
            return anyModifier ? .reject("Escape can't be part of the shortcut.") : .cancel
        }
        guard let key, supportedKeys.contains(key) else {
            return .reject("Use a letter, a number, Space, Return, Tab, comma, period, or slash.")
        }
        guard command || option || control else {
            return .reject("Add Cmd, Option, or Control so the shortcut doesn't fire while typing.")
        }
        if command && !option && !control && !shift && reservedCommandKeys.contains(key) {
            return .reject("\(format(key: key, command: command, option: option, control: control, shift: shift)) is reserved by macOS.")
        }
        return .accept(format(key: key, command: command, option: option, control: control, shift: shift))
    }

    static func format(key: String, command: Bool, option: Bool, control: Bool, shift: Bool) -> String {
        var parts: [String] = []
        if command { parts.append("Cmd") }
        if control { parts.append("Ctrl") }
        if option { parts.append("Alt") }
        if shift { parts.append("Shift") }
        parts.append(key.count == 1 ? key.uppercased() : key.prefix(1).uppercased() + key.dropFirst())
        return parts.joined(separator: "+")
    }
}

/// Settings control that records the Quick Capture hotkey from a real key press on the Mac and
/// shows the current shortcut read-only elsewhere.
struct HotkeyRecorderField: View {
    @Environment(\.kuroTheme) private var theme
    let model: AppModel
    let current: String

    @State private var message: String?
    @State private var saving = false
    #if canImport(AppKit) && !targetEnvironment(macCatalyst)
    @State private var session = HotkeyRecorderSession()
    #endif

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: ShelfwakeSpacing.xs) {
                Text(isRecording ? "Press keys…" : current)
                    .font(.system(size: 12.5, weight: .medium, design: .monospaced))
                    .foregroundStyle(isRecording ? theme.primary : theme.foreground)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 5)
                    .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .overlay(
                        RoundedRectangle(cornerRadius: ShelfwakeRadius.sm)
                            .stroke(isRecording ? theme.ring : theme.border, lineWidth: isRecording ? 1.5 : 1)
                    )
                    .accessibilityLabel(isRecording ? "Recording shortcut" : "Quick capture shortcut \(current)")
                controls
            }
            if let message {
                Text(message)
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
            }
        }
        .onDisappear { stopOnDisappear() }
    }

    #if canImport(AppKit) && !targetEnvironment(macCatalyst)
    private var isRecording: Bool { session.isRecording }

    @ViewBuilder
    private var controls: some View {
        if isRecording {
            KuroSecondaryActionButton("Cancel") { finish(message: "Kept \(current).") }
                .accessibilityLabel("Cancel shortcut recording")
        } else {
            KuroSecondaryActionButton(saving ? "Saving…" : "Record Shortcut", disabled: saving) { startRecording() }
                .accessibilityLabel("Record a new quick capture shortcut")
        }
    }

    /// Never leave the monitor installed or the hotkey suspended when Settings closes.
    private func stopOnDisappear() {
        finish(message: nil)
    }

    private func startRecording() {
        guard !session.isRecording, !saving else { return }
        model.onSuspendHotkey?(true)
        message = "Press the new shortcut. Esc cancels."
        session.begin { event in handle(event) }
    }

    private func handle(_ event: HotkeyKeyEvent) {
        switch HotkeyCaptureRules.evaluate(
            key: event.keyToken, command: event.command, option: event.option, control: event.control, shift: event.shift
        ) {
        case .cancel:
            finish(message: "Kept \(current).")
        case .reject(let reason):
            message = reason
        case .accept(let shortcut):
            finish(message: nil)
            commit(shortcut)
        }
    }

    /// Stops listening and resumes the old hotkey. Safe to call more than once.
    private func finish(message next: String?) {
        let wasRecording = session.isRecording
        session.end()
        if wasRecording { model.onSuspendHotkey?(false) }
        if let next { message = next } else if wasRecording { message = nil }
    }

    private func commit(_ shortcut: String) {
        guard shortcut != current else {
            message = "\(shortcut) is already the shortcut."
            return
        }
        saving = true
        Task { @MainActor in
            let result = await model.updateCaptureShortcut(shortcut)
            saving = false
            switch result {
            case .success(let saved): message = "Saved \(saved)."
            case .failure(let error): message = "Couldn't use \(shortcut): \(error.localizedDescription)"
            }
        }
    }
    #else
    private var isRecording: Bool { false }

    private var controls: some View {
        Text("Change it in Kuro Fetch on the Mac.")
            .font(.system(size: 11))
            .foregroundStyle(theme.mutedForeground)
    }

    private func stopOnDisappear() {}
    #endif
}

#if canImport(AppKit) && !targetEnvironment(macCatalyst)
/// Key press copied out of an `NSEvent` so it can cross into main-actor code.
struct HotkeyKeyEvent: Sendable {
    let keyToken: String?
    let command: Bool
    let option: Bool
    let control: Bool
    let shift: Bool

    private static let tokens: [Int: String] = {
        var map: [Int: String] = [
            kVK_Space: "space", kVK_Return: "return", kVK_Tab: "tab", kVK_Escape: "escape",
            kVK_ANSI_Comma: "comma", kVK_ANSI_Period: "period", kVK_ANSI_Slash: "slash",
        ]
        let letters: [(Int, String)] = [
            (kVK_ANSI_A, "a"), (kVK_ANSI_B, "b"), (kVK_ANSI_C, "c"), (kVK_ANSI_D, "d"), (kVK_ANSI_E, "e"),
            (kVK_ANSI_F, "f"), (kVK_ANSI_G, "g"), (kVK_ANSI_H, "h"), (kVK_ANSI_I, "i"), (kVK_ANSI_J, "j"),
            (kVK_ANSI_K, "k"), (kVK_ANSI_L, "l"), (kVK_ANSI_M, "m"), (kVK_ANSI_N, "n"), (kVK_ANSI_O, "o"),
            (kVK_ANSI_P, "p"), (kVK_ANSI_Q, "q"), (kVK_ANSI_R, "r"), (kVK_ANSI_S, "s"), (kVK_ANSI_T, "t"),
            (kVK_ANSI_U, "u"), (kVK_ANSI_V, "v"), (kVK_ANSI_W, "w"), (kVK_ANSI_X, "x"), (kVK_ANSI_Y, "y"),
            (kVK_ANSI_Z, "z"),
            (kVK_ANSI_0, "0"), (kVK_ANSI_1, "1"), (kVK_ANSI_2, "2"), (kVK_ANSI_3, "3"), (kVK_ANSI_4, "4"),
            (kVK_ANSI_5, "5"), (kVK_ANSI_6, "6"), (kVK_ANSI_7, "7"), (kVK_ANSI_8, "8"), (kVK_ANSI_9, "9"),
        ]
        for (code, token) in letters { map[code] = token }
        return map
    }()

    init(keyCode: UInt16, flags: NSEvent.ModifierFlags) {
        keyToken = Self.tokens[Int(keyCode)]
        let mods = flags.intersection(.deviceIndependentFlagsMask)
        command = mods.contains(.command)
        option = mods.contains(.option)
        control = mods.contains(.control)
        shift = mods.contains(.shift)
    }
}

/// Owns the local key monitor for one recording. Swallows key presses while recording so they
/// don't reach the window.
@MainActor
@Observable
final class HotkeyRecorderSession {
    private var monitor: Any?
    @ObservationIgnored private var onEvent: (@MainActor (HotkeyKeyEvent) -> Void)?

    var isRecording: Bool { monitor != nil }

    func begin(_ handler: @escaping @MainActor (HotkeyKeyEvent) -> Void) {
        end()
        onEvent = handler
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            let captured = HotkeyKeyEvent(keyCode: event.keyCode, flags: event.modifierFlags)
            MainActor.assumeIsolated { self?.onEvent?(captured) }
            return nil
        }
    }

    func end() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        onEvent = nil
    }
}
#endif
