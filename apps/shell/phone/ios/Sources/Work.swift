import BackgroundTasks
import UIKit

// In the shell, `src/work.rs`. The first returns when there is nothing left to do, or after it was
// asked to stop. It never runs on the main thread.
@_silgen_name("nbk_work") private func nbkWork(_ why: Int32, _ seconds: Double, _ told: UnsafePointer<CChar>)
@_silgen_name("nbk_work_stop") private func nbkWorkStop()

/// Work while no page is open: a moment after somebody leaves the app, and now and then.
class Work {
  static let shared = Work()
  private let queue = DispatchQueue(label: "black.node.work", qos: .utility)
  private var name: String { "\(Bundle.main.bundleIdentifier ?? "").work" }

  func register() {
    // iOS ends the app if this name is not in its Info.plist, so an app without it does without.
    let allowed = Bundle.main.object(forInfoDictionaryKey: "BGTaskSchedulerPermittedIdentifiers") as? [String] ?? []
    if allowed.contains(name) {
      BGTaskScheduler.shared.register(forTaskWithIdentifier: name, using: nil) { task in self.regular(task) }
    }
    let center = NotificationCenter.default
    center.addObserver(self, selector: #selector(left), name: UIApplication.didEnterBackgroundNotification, object: nil)
    center.addObserver(self, selector: #selector(back), name: UIApplication.willEnterForegroundNotification, object: nil)
  }

  /// Finishes what is moving. The time is given back the moment there is nothing left, because iOS
  /// ends an app that keeps it for too long.
  @objc private func left() {
    ask()
    var grace = UIBackgroundTaskIdentifier.invalid
    let end = {
      if grace != .invalid { UIApplication.shared.endBackgroundTask(grace) }
      grace = .invalid
    }
    grace = UIApplication.shared.beginBackgroundTask(withName: "work") {
      nbkWorkStop()
      end()
    }
    queue.async {
      self.work(0)
      DispatchQueue.main.async(execute: end)
    }
  }

  /// Lets the Rust half work, and shows the notices it found.
  private func work(_ why: Int32) {
    let me = (Bundle.main.bundleIdentifier ?? "").split(separator: ".").last.map(String.init) ?? "main"
    // iOS only answers about links that are named in the Info.plist.
    let all = Bundle.main.object(forInfoDictionaryKey: "LSApplicationQueriesSchemes") as? [String] ?? []
    let others = DispatchQueue.main.sync { all.filter { $0 != "nbk-\(me)" && URL(string: "\($0):").map(UIApplication.shared.canOpenURL) == true } }
    var told: [String: Any] = ["app": me, "others": others.map { $0.replacingOccurrences(of: "nbk-", with: "") }, "tell": Notices.found.path]
    if let key = Secrets.get("server").1 { told["key"] = key }
    let text = (try? JSONSerialization.data(withJSONObject: told)).flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
    nbkWork(why, 25, text)
    Notices.shared.tellFound()
  }

  @objc private func back() {
    nbkWorkStop()
    Notices.shared.plan()
  }

  private func ask() {
    let request = BGAppRefreshTaskRequest(identifier: name)
    request.earliestBeginDate = Date(timeIntervalSinceNow: 15 * 60)
    // A simulator always refuses.
    try? BGTaskScheduler.shared.submit(request)
  }

  private func regular(_ task: BGTask) {
    ask()
    task.expirationHandler = { nbkWorkStop() }
    queue.async {
      self.work(1)
      Notices.shared.plan()
      task.setTaskCompleted(success: true)
    }
  }
}
