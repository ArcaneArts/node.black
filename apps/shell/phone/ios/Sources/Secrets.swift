import Foundation
import Security
import Tauri

struct KeepSecretArgs: Decodable {
  let name: String
  let value: String?
}
struct SecretArgs: Decodable { let name: String }

/// The keychain. What is in here never leaves this phone, not even in a backup. Work in the
/// background can read it once the phone was unlocked after a restart.
enum Secrets {
  private static func place(_ name: String) -> [CFString: Any] {
    [kSecClass: kSecClassGenericPassword, kSecAttrService: Bundle.main.bundleIdentifier ?? "black.node", kSecAttrAccount: name]
  }

  static func keep(_ name: String, _ value: String?) -> OSStatus {
    let gone = SecItemDelete(place(name) as CFDictionary)
    guard let value = value else { return gone == errSecItemNotFound ? errSecSuccess : gone }
    let new = place(name).merging([kSecValueData: Data(value.utf8), kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]) { $1 }
    return SecItemAdd(new as CFDictionary, nil)
  }

  static func get(_ name: String) -> (OSStatus, String?) {
    var found: CFTypeRef?
    let status = SecItemCopyMatching(place(name).merging([kSecReturnData: true]) { $1 } as CFDictionary, &found)
    if status == errSecItemNotFound { return (errSecSuccess, nil) }
    return (status, (found as? Data).flatMap { String(data: $0, encoding: .utf8) })
  }
}
