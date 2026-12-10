import Carbon
import Foundation

public struct HotkeySpec: Equatable, Sendable {
    public let keyCode: UInt32
    public let carbonModifiers: UInt32
    public let canonicalString: String

    private static let keyCodes: [String: UInt32] = [
        "a": UInt32(kVK_ANSI_A), "b": UInt32(kVK_ANSI_B), "c": UInt32(kVK_ANSI_C),
        "d": UInt32(kVK_ANSI_D), "e": UInt32(kVK_ANSI_E), "f": UInt32(kVK_ANSI_F),
        "g": UInt32(kVK_ANSI_G), "h": UInt32(kVK_ANSI_H), "i": UInt32(kVK_ANSI_I),
        "j": UInt32(kVK_ANSI_J), "k": UInt32(kVK_ANSI_K), "l": UInt32(kVK_ANSI_L),
        "m": UInt32(kVK_ANSI_M), "n": UInt32(kVK_ANSI_N), "o": UInt32(kVK_ANSI_O),
        "p": UInt32(kVK_ANSI_P), "q": UInt32(kVK_ANSI_Q), "r": UInt32(kVK_ANSI_R),
        "s": UInt32(kVK_ANSI_S), "t": UInt32(kVK_ANSI_T), "u": UInt32(kVK_ANSI_U),
        "v": UInt32(kVK_ANSI_V), "w": UInt32(kVK_ANSI_W), "x": UInt32(kVK_ANSI_X),
        "y": UInt32(kVK_ANSI_Y), "z": UInt32(kVK_ANSI_Z),
        "0": UInt32(kVK_ANSI_0), "1": UInt32(kVK_ANSI_1), "2": UInt32(kVK_ANSI_2),
        "3": UInt32(kVK_ANSI_3), "4": UInt32(kVK_ANSI_4), "5": UInt32(kVK_ANSI_5),
        "6": UInt32(kVK_ANSI_6), "7": UInt32(kVK_ANSI_7), "8": UInt32(kVK_ANSI_8),
        "9": UInt32(kVK_ANSI_9),
        "space": UInt32(kVK_Space), "return": UInt32(kVK_Return), "enter": UInt32(kVK_Return),
        "tab": UInt32(kVK_Tab), "escape": UInt32(kVK_Escape), "esc": UInt32(kVK_Escape),
        ",": UInt32(kVK_ANSI_Comma), "comma": UInt32(kVK_ANSI_Comma),
        ".": UInt32(kVK_ANSI_Period), "period": UInt32(kVK_ANSI_Period),
        "/": UInt32(kVK_ANSI_Slash), "slash": UInt32(kVK_ANSI_Slash),
    ]

    /// Keys macOS or every app already owns when pressed with Command alone.
    private static let reservedCommandKeys: Set<UInt32> = [
        UInt32(kVK_ANSI_Q), UInt32(kVK_ANSI_W), UInt32(kVK_Tab), UInt32(kVK_Space),
        UInt32(kVK_ANSI_H), UInt32(kVK_ANSI_M), UInt32(kVK_ANSI_Comma), UInt32(kVK_ANSI_Period),
    ]

    public static func parse(_ raw: String) -> HotkeySpec? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let parts = trimmed.split(separator: "+").map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
        guard !parts.isEmpty else { return nil }

        var mods: UInt32 = 0
        var keyToken: String?
        for token in parts {
            switch token.lowercased() {
            case "cmdorctrl", "cmd", "command", "super":
                mods |= UInt32(cmdKey)
            case "alt", "option", "opt":
                mods |= UInt32(optionKey)
            case "ctrl", "control":
                mods |= UInt32(controlKey)
            case "shift":
                mods |= UInt32(shiftKey)
            default:
                if keyToken != nil { return nil }
                keyToken = token.lowercased()
            }
        }
        guard mods != 0, let key = keyToken, let code = keyCodes[key] else {
            return nil
        }
        return HotkeySpec(keyCode: code, carbonModifiers: mods, canonicalString: trimmed)
    }

    /// True for Command-only system shortcuts (Cmd+Q, Cmd+W, Cmd+Tab, Cmd+Space, Cmd+H, Cmd+M,
    /// Cmd+comma, Cmd+period) and Force Quit (Cmd+Option+Escape). Extra modifiers on the other
    /// keys, such as Cmd+Option+H or Cmd+Option+W, stay allowed.
    public var isReservedSystemShortcut: Bool {
        let cmd = UInt32(cmdKey)
        if carbonModifiers == cmd, Self.reservedCommandKeys.contains(keyCode) { return true }
        return carbonModifiers == cmd | UInt32(optionKey) && keyCode == UInt32(kVK_Escape)
    }
}

public struct HotkeyRegistrationError: LocalizedError, Equatable, Sendable {
    public let shortcut: String
    public let reason: String

    public var errorDescription: String? { "unavailable (\(shortcut)): \(reason)" }
}

/// Owns the single Quick Capture hotkey. A rejected or failed change keeps the previous binding.
@MainActor
public final class GlobalHotkeyManager {
    public private(set) var activeSpec: HotkeySpec?
    public private(set) var isSuspended = false
    /// True while a Carbon hotkey is registered with the system.
    public private(set) var isLive = false
    public var activeShortcut: String? { activeSpec?.canonicalString }

    private var activeTrigger: (@MainActor () -> Void)?
    private var hotKeyRef: EventHotKeyRef?
    private var eventHandlerRef: EventHandlerRef?
    private let registerOverride: (@MainActor (HotkeySpec) -> OSStatus)?
    private let unregisterOverride: (@MainActor () -> Void)?

    public init() {
        registerOverride = nil
        unregisterOverride = nil
    }

    /// Test seam: replaces the Carbon calls so state transitions run without binding a real key.
    init(
        register: @escaping @MainActor (HotkeySpec) -> OSStatus,
        unregister: @escaping @MainActor () -> Void
    ) {
        registerOverride = register
        unregisterOverride = unregister
    }

    /// Status-string wrapper over `registerChecked` for callers that only show a label.
    public func register(shortcut: String, onTrigger: @escaping @MainActor () -> Void) -> String {
        switch registerChecked(shortcut: shortcut, onTrigger: onTrigger) {
        case .success(let status): return status
        case .failure(let error): return error.localizedDescription
        }
    }

    public func registerChecked(shortcut: String, onTrigger: @escaping @MainActor () -> Void) -> Result<String, Error> {
        guard let spec = HotkeySpec.parse(shortcut) else {
            return .failure(HotkeyRegistrationError(shortcut: shortcut, reason: "unsupported shortcut syntax"))
        }
        guard !spec.isReservedSystemShortcut else {
            return .failure(HotkeyRegistrationError(shortcut: shortcut, reason: "reserved by macOS"))
        }
        let handlerStatus = installEventHandlerIfNeeded()
        guard handlerStatus == noErr else {
            return .failure(HotkeyRegistrationError(shortcut: shortcut, reason: "handler error \(handlerStatus)"))
        }

        let previousSpec = activeSpec
        let previousTrigger = activeTrigger
        let previousWasLive = isLive
        releaseCarbonHotkey()

        let status = armCarbonHotkey(spec)
        guard status == noErr else {
            activeSpec = previousSpec
            activeTrigger = previousTrigger
            if let previousSpec, previousWasLive {
                _ = armCarbonHotkey(previousSpec)
            }
            return .failure(HotkeyRegistrationError(shortcut: shortcut, reason: "status \(status)"))
        }
        activeSpec = spec
        activeTrigger = onTrigger
        // A recorder may change the shortcut while suspended; keep it quiet until `resume()`.
        if isSuspended { releaseCarbonHotkey() }
        return .success("active (\(spec.canonicalString))")
    }

    /// Releases the system hotkey but keeps the binding, so a shortcut recorder can capture
    /// keystrokes without firing Quick Capture.
    public func suspend() {
        guard !isSuspended else { return }
        isSuspended = true
        releaseCarbonHotkey()
    }

    /// Re-arms the kept binding after `suspend()`. Returns false if the system refused it.
    @discardableResult
    public func resume() -> Bool {
        if let status = resumeStatus() {
            return status.hasPrefix("active (")
        }
        return isLive || activeSpec == nil
    }

    /// Re-arms the kept binding after `suspend()`, returning an updated status label if re-arming ran.
    public func resumeStatus() -> String? {
        guard isSuspended else { return nil }
        isSuspended = false
        guard let spec = activeSpec, !isLive else { return nil }
        let status = armCarbonHotkey(spec)
        if status == noErr {
            return "active (\(spec.canonicalString))"
        }
        return "unavailable (\(spec.canonicalString)): status \(status)"
    }

    public func unregister() {
        releaseCarbonHotkey()
        activeSpec = nil
        activeTrigger = nil
        isSuspended = false
    }

    fileprivate func fireTrigger() {
        guard !isSuspended, isLive else { return }
        activeTrigger?()
    }

    private func armCarbonHotkey(_ spec: HotkeySpec) -> OSStatus {
        let status: OSStatus
        if let registerOverride {
            status = registerOverride(spec)
        } else {
            let hotKeyID = EventHotKeyID(signature: 0x4B46484B, id: 1) // 'KFHK'
            var ref: EventHotKeyRef?
            status = RegisterEventHotKey(
                spec.keyCode, spec.carbonModifiers, hotKeyID, GetApplicationEventTarget(), 0, &ref
            )
            hotKeyRef = status == noErr ? ref : nil
        }
        isLive = status == noErr
        return status
    }

    private func releaseCarbonHotkey() {
        guard isLive else { return }
        if let unregisterOverride {
            unregisterOverride()
        } else if let ref = hotKeyRef {
            UnregisterEventHotKey(ref)
        }
        hotKeyRef = nil
        isLive = false
    }

    private func installEventHandlerIfNeeded() -> OSStatus {
        guard registerOverride == nil, eventHandlerRef == nil else { return noErr }
        var eventType = EventTypeSpec(
            eventClass: OSType(kEventClassKeyboard),
            eventKind: UInt32(kEventHotKeyPressed)
        )
        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        return InstallEventHandler(
            GetApplicationEventTarget(),
            { _, _, userData in
                guard let userData else { return noErr }
                let manager = Unmanaged<GlobalHotkeyManager>.fromOpaque(userData).takeUnretainedValue()
                MainActor.assumeIsolated {
                    manager.fireTrigger()
                }
                return noErr
            },
            1,
            &eventType,
            selfPtr,
            &eventHandlerRef
        )
    }
}
