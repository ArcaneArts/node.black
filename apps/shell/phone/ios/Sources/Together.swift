import Foundation
import Security

/// Who is signed in, for our other apps on this phone. It is in a part of the keychain that only apps
/// signed by the same team, and built for it, can open. Without that part there is nothing to read
/// and nothing is kept, and each app asks by itself.
private enum Together {
  static let name = "black.node.shared"

  /// What the system calls that part. It begins with the team, which nobody else can tell us.
  static let group: String? = {
    let probe: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: name, kSecAttrAccount: "probe"]
    SecItemDelete(probe as CFDictionary)
    defer { SecItemDelete(probe as CFDictionary) }
    var found: CFTypeRef?
    // The first part an app may use is where new things go.
    let new = probe.merging([kSecValueData: Data(), kSecReturnAttributes: true]) { $1 }
    guard SecItemAdd(new as CFDictionary, &found) == errSecSuccess else { return nil }
    let group = (found as? [CFString: Any])?[kSecAttrAccessGroup] as? String
    return group.flatMap { $0 == name || $0.hasSuffix(".\(name)") ? $0 : nil }
  }()

  static func place(_ group: String) -> [CFString: Any] {
    [kSecClass: kSecClassGenericPassword, kSecAttrAccessGroup: group, kSecAttrService: name, kSecAttrAccount: "server"]
  }
}

/// Keeps it, or forgets it if there is nothing.
@_cdecl("nbk_together_keep") public func togetherKeep(_ value: UnsafePointer<CChar>?) {
  guard let group = Together.group else { return }
  SecItemDelete(Together.place(group) as CFDictionary)
  guard let value = value else { return }
  let new = Together.place(group).merging([kSecValueData: Data(String(cString: value).utf8), kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]) { $1 }
  SecItemAdd(new as CFDictionary, nil)
}

/// What is there. Whoever asks has to `free` it.
@_cdecl("nbk_together") public func together() -> UnsafeMutablePointer<CChar>? {
  guard let group = Together.group else { return nil }
  var found: CFTypeRef?
  let ask = Together.place(group).merging([kSecReturnData: true]) { $1 }
  guard SecItemCopyMatching(ask as CFDictionary, &found) == errSecSuccess, let data = found as? Data, let text = String(data: data, encoding: .utf8) else { return nil }
  return strdup(text)
}
