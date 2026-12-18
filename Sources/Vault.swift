import Foundation
import Security

protocol CredentialStore: Sendable {
    func save(_ credential: Credential, for channel: Channel) throws
    func read(_ channel: Channel) throws -> Credential
    func remove(_ channel: Channel) throws
}

struct Vault: CredentialStore {
    private func query(_ channel: Channel) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "app.socialpost.desktop",
         kSecAttrAccount as String: channel.key]
    }

    private func check(_ status: OSStatus) throws {
        guard status == errSecSuccess else {
            let detail = SecCopyErrorMessageString(status, nil) as String? ?? "Error \(status)"
            throw Problem("Keychain · \(detail)")
        }
    }

    func save(_ credential: Credential, for channel: Channel) throws {
        let data = try JSONEncoder().encode(credential)
        let key = query(channel)
        let payload = [kSecValueData as String: data]
        let status = SecItemUpdate(key as CFDictionary, payload as CFDictionary)
        if status == errSecItemNotFound {
            var entry = key.merging(payload) { $1 }
            entry[kSecAttrLabel as String] = "Post Them all · \(channel.key)"
            try check(SecItemAdd(entry as CFDictionary, nil))
        } else {
            try check(status)
        }
    }

    func read(_ channel: Channel) throws -> Credential {
        var key = query(channel)
        key[kSecReturnData as String] = true
        var result: CFTypeRef?
        try check(SecItemCopyMatching(key as CFDictionary, &result))
        guard let data = result as? Data else { throw Problem("Reconnect this account.") }
        return try JSONDecoder().decode(Credential.self, from: data)
    }

    func remove(_ channel: Channel) throws {
        let status = SecItemDelete(query(channel) as CFDictionary)
        if status != errSecItemNotFound { try check(status) }
    }
}
