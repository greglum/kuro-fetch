// Debug builds only, like the Notion and Linear connectors that use it.
#if os(macOS) && canImport(KuroFetchFFI) && DEBUG
import Foundation
import Security
import KuroFetchFFI

/// Keeps hosted-connector sign-ins (tokens, API keys, client registrations) as generic passwords
/// in the login Keychain. Rust reads and writes them only through this vault, never SQLite.
///
/// Items are explicitly not synchronizable, so they never go to iCloud Keychain. This uses the
/// file-based (login) keychain on purpose: on macOS the data protection keychain, and with it
/// `kSecAttrAccessible` values such as `AfterFirstUnlockThisDeviceOnly`, needs a
/// `keychain-access-groups` or application-identifier entitlement authorized by a provisioning
/// profile (Apple TN3137, TN3125). Kuro Fetch ships as a Developer ID app without one.
final class KeychainSecretVault: FfiSecretVault, Sendable {
    static let service = "com.greglum.kuro-fetch.connectors"

    private func baseQuery(_ account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Self.service,
            kSecAttrAccount as String: account,
            kSecAttrSynchronizable as String: kCFBooleanFalse as Any,
        ]
    }

    func read(account: String) -> String? {
        var query = baseQuery(account)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &out) == errSecSuccess,
              let data = out as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    func write(account: String, value: String) -> Bool {
        let data = Data(value.utf8)
        let update = [kSecValueData as String: data]
        let status = SecItemUpdate(baseQuery(account) as CFDictionary, update as CFDictionary)
        if status == errSecSuccess { return true }
        guard status == errSecItemNotFound else { return false }
        var add = baseQuery(account)
        add[kSecValueData as String] = data
        add[kSecAttrLabel as String] = "Kuro Fetch connected service"
        return SecItemAdd(add as CFDictionary, nil) == errSecSuccess
    }

    func delete(account: String) -> Bool {
        let status = SecItemDelete(baseQuery(account) as CFDictionary)
        return status == errSecSuccess || status == errSecItemNotFound
    }
}
#endif
