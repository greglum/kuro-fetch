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
}

@MainActor
public final class GlobalHotkeyManager {
    private var hotKeyRef: EventHotKeyRef?
    private var eventHandlerRef: EventHandlerRef?
    private var triggerHandler: (() -> Void)?

    public init() {}

    public func register(shortcut: String, onTrigger: @escaping () -> Void) -> String {
        unregister()
        triggerHandler = onTrigger

        guard let spec = HotkeySpec.parse(shortcut) else {
            return "unavailable (\(shortcut)): unsupported shortcut syntax"
        }

        if eventHandlerRef == nil {
            var eventType = EventTypeSpec(
                eventClass: OSType(kEventClassKeyboard),
                eventKind: UInt32(kEventHotKeyPressed)
            )
            let selfPtr = Unmanaged.passUnretained(self).toOpaque()
            let installStatus = InstallEventHandler(
                GetApplicationEventTarget(),
                { _, _, userData in
                    guard let userData else { return noErr }
                    let manager = Unmanaged<GlobalHotkeyManager>.fromOpaque(userData).takeUnretainedValue()
                    MainActor.assumeIsolated {
                        manager.triggerHandler?()
                    }
                    return noErr
                },
                1,
                &eventType,
                selfPtr,
                &eventHandlerRef
            )
            if installStatus != noErr {
                return "unavailable (\(shortcut)): handler error \(installStatus)"
            }
        }

        let hotKeyID = EventHotKeyID(signature: 0x4B46484B, id: 1) // 'KFHK'
        let regStatus = RegisterEventHotKey(
            spec.keyCode,
            spec.carbonModifiers,
            hotKeyID,
            GetApplicationEventTarget(),
            0,
            &hotKeyRef
        )
        if regStatus != noErr {
            hotKeyRef = nil
            return "unavailable (\(shortcut)): status \(regStatus)"
        }
        return "active (\(shortcut))"
    }

    public func unregister() {
        if let ref = hotKeyRef {
            UnregisterEventHotKey(ref)
            hotKeyRef = nil
        }
    }
}
