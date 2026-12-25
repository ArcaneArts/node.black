import Tauri
import UIKit
import UserNotifications

struct Notice: Codable {
  let id: String
  let at: Double?
  let title: String
  let body: String?
  let link: String?
}
struct AllNotices: Decodable { let all: [Notice] }

/// Notices, now and at a time.
class Notices: NSObject, UNUserNotificationCenterDelegate {
  static let shared = Notices()
  private let center = UNUserNotificationCenter.current()
  /// iOS keeps 64 for an app and drops the rest without a word. The others wait here, and come
  /// along whenever the app runs.
  private static let most = 60
  private var file: URL {
    FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("reminders.json")
  }

  func listen() { center.delegate = self }

  func all() -> [Notice] {
    let now = Date().timeIntervalSince1970 * 1000
    let kept = (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([Notice].self, from: $0) } ?? []
    return kept.filter { ($0.at ?? 0) > now }.sorted { ($0.at ?? 0) < ($1.at ?? 0) }
  }

  /// Replaces all reminders. Notices that are on the screen already stay there.
  func remind(_ all: [Notice]) throws {
    try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
    try JSONEncoder().encode(all).write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    plan()
  }

  func plan() {
    let soonest = all().prefix(Self.most)
    center.removeAllPendingNotificationRequests()
    for one in soonest {
      // A moment, and not a time on a clock: it stays right when somebody travels.
      let wait = max(1, (one.at ?? 0) / 1000 - Date().timeIntervalSince1970)
      center.add(request(one, UNTimeIntervalNotificationTrigger(timeInterval: wait, repeats: false)))
    }
  }

  func tell(_ one: Notice, _ done: @escaping (Error?) -> Void) { center.add(request(one, nil), withCompletionHandler: done) }

  private func request(_ one: Notice, _ trigger: UNNotificationTrigger?) -> UNNotificationRequest {
    let content = UNMutableNotificationContent()
    content.title = one.title
    content.body = one.body ?? ""
    content.sound = .default
    content.userInfo = ["link": one.link ?? ""]
    return UNNotificationRequest(identifier: one.id, content: content, trigger: trigger)
  }

  // Also show them while the app is open.
  func userNotificationCenter(_: UNUserNotificationCenter, willPresent _: UNNotification, withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
    done([.banner, .list, .sound])
  }

  // A tap opens the link the way any other link of ours opens.
  func userNotificationCenter(_: UNUserNotificationCenter, didReceive answer: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void) {
    let link = answer.notification.request.content.userInfo["link"] as? String ?? ""
    let types = Bundle.main.object(forInfoDictionaryKey: "CFBundleURLTypes") as? [[String: Any]]
    if !link.isEmpty, let scheme = (types?.first?["CFBundleURLSchemes"] as? [String])?.first, let url = URL(string: "\(scheme):/\(link)") {
      UIApplication.shared.open(url)
    }
    done()
  }
}
