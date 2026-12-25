import SwiftRs
import Tauri
import UIKit
import UserNotifications
import WebKit

/// A color for when it is light, and one for when it is dark, as `#0e0e0f`.
struct Pair: Codable {
  let light: String
  let dark: String

  private static func read(_ text: String) -> UIColor {
    let number = UInt32(text.dropFirst(), radix: 16) ?? 0
    let part = { (shift: UInt32) in CGFloat((number >> shift) & 255) / 255 }
    return UIColor(red: part(16), green: part(8), blue: part(0), alpha: 1)
  }

  var color: UIColor {
    let (light, dark) = (Pair.read(light), Pair.read(dark))
    return UIColor { $0.userInterfaceStyle == .dark ? dark : light }
  }
}

/// The colors that the page has on. They are kept, so that they are on before there is a page.
struct LookArgs: Codable {
  let dark: Bool?
  let edge: Pair
  let sheet: Pair

  /// From `packages/ui`.
  static let plain = LookArgs(dark: nil, edge: Pair(light: "#fbfbfa", dark: "#0e0e0f"), sheet: Pair(light: "#ffffff", dark: "#1a1a1c"))
  static var kept: LookArgs {
    get { UserDefaults.standard.data(forKey: "nbk-look").flatMap { try? JSONDecoder().decode(LookArgs.self, from: $0) } ?? plain }
    set { UserDefaults.standard.set(try? JSONEncoder().encode(newValue), forKey: "nbk-look") }
  }
}
struct ShareArgs: Decodable {
  let text: String?
  let url: String?
  let files: [String]?
}

struct BadgeArgs: Decodable { let count: Int }
struct LeaveArgs: Decodable { let link: String }
struct CoverArgs: Decodable { let on: Bool }
struct CopySecretArgs: Decodable {
  let text: String
  let seconds: Double
}

/// The phone, for the pages and for Rust. Reminders and background work have files of their own.
class PhonePlugin: Plugin {
  private weak var web: WKWebView?
  // Only the top corners of a docked keyboard show through to this view, on the color of a sheet.
  private let behindKeys = UIView()
  private static weak var one: PhonePlugin?
  /// Something is open that must not be in the picture that iOS takes for the app switcher.
  private var covers = false
  private var cover: UIView?

  override init() {
    super.init()
    PhonePlugin.one = self
  }

  @objc public override func load(webview: WKWebView) {
    web = webview
    // The page draws up to the edges and knows them. Before iOS 27 the web view took them off as well,
    // and left an empty strip at the bottom.
    webview.scrollView.contentInsetAdjustmentBehavior = .never
    // Otherwise it is white until the page has drawn something.
    webview.isOpaque = false
    wear(LookArgs.kept)
    // There is no window yet, and it is the window that is dark or light.
    DispatchQueue.main.async { self.wear(LookArgs.kept) }
    let center = NotificationCenter.default
    center.addObserver(self, selector: #selector(keyboard(_:)), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
    center.addObserver(self, selector: #selector(keyboard(_:)), name: UIResponder.keyboardWillHideNotification, object: nil)
    center.addObserver(self, selector: #selector(back), name: UIApplication.didBecomeActiveNotification, object: nil)
    center.addObserver(self, selector: #selector(leaves), name: UIApplication.willResignActiveNotification, object: nil)
  }

  /// The page ends where the keyboard begins, and moves together with it. So whatever a screen has
  /// at the bottom stays in sight, and no screen has to know about keyboards.
  @objc private func keyboard(_ note: Notification) {
    guard let web = web, let holder = web.superview, let info = note.userInfo, let end = info[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
    let keys = holder.convert(end, from: nil)
    // On an iPad it may float somewhere, and then it covers nothing that matters.
    let hides = note.name == UIResponder.keyboardWillHideNotification || keys.maxY < holder.bounds.maxY - 1
    let covered = hides ? 0 : max(0, holder.bounds.maxY - keys.minY)
    if covered > 0 && behindKeys.superview !== holder {
      behindKeys.isUserInteractionEnabled = false
      behindKeys.frame = CGRect(x: 0, y: holder.bounds.height, width: holder.bounds.width, height: 0)
      holder.insertSubview(behindKeys, belowSubview: web)
    }
    let time = info[UIResponder.keyboardAnimationDurationUserInfoKey] as? Double ?? 0.25
    let curve = info[UIResponder.keyboardAnimationCurveUserInfoKey] as? UInt ?? 7
    UIView.animate(withDuration: time, delay: 0, options: [UIView.AnimationOptions(rawValue: curve << 16), .beginFromCurrentState]) {
      web.frame = CGRect(x: 0, y: 0, width: holder.bounds.width, height: holder.bounds.height - covered)
      self.behindKeys.frame = CGRect(x: 0, y: web.frame.maxY, width: holder.bounds.width, height: covered)
    }
  }

  private func wear(_ look: LookArgs) {
    let window = web?.window ?? manager.viewController?.view.window
    window?.overrideUserInterfaceStyle = look.dark.map { $0 ? .dark : .light } ?? .unspecified
    let behind: [UIView?] = [window, web?.superview, web, web?.scrollView]
    for view in behind { view?.backgroundColor = look.edge.color }
    web?.underPageBackgroundColor = look.edge.color
    behindKeys.backgroundColor = look.sheet.color
  }

  @objc public func look(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(LookArgs.self)
    LookArgs.kept = args
    DispatchQueue.main.async {
      self.wear(args)
      invoke.resolve()
    }
  }

  // Sharing.

  @objc public func share(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(ShareArgs.self)
    var items: [Any] = []
    if let text = args.text, !text.isEmpty { items.append(text) }
    if let url = args.url.flatMap(URL.init(string:)) { items.append(url) }
    items += (args.files ?? []).map { URL(fileURLWithPath: $0) }
    DispatchQueue.main.async {
      guard let screen = self.manager.viewController else { return invoke.reject("there is no screen to share from") }
      let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
      // An iPad wants to know where the sheet comes out of.
      sheet.popoverPresentationController?.sourceView = screen.view
      sheet.popoverPresentationController?.sourceRect = CGRect(x: screen.view.bounds.midX, y: screen.view.bounds.midY, width: 0, height: 0)
      sheet.popoverPresentationController?.permittedArrowDirections = []
      sheet.completionWithItemsHandler = { _, done, _, _ in invoke.resolve(["done": done]) }
      screen.present(sheet, animated: true)
    }
  }

  /// What other apps left for us, once. The share target puts each thing in a folder of its own.
  @objc public func arrived(_ invoke: Invoke) {
    var out: JSObject = ["shared": Inbox.take()]
    if let link = Inbox.link { out["link"] = link }
    Inbox.link = nil
    invoke.resolve(out)
  }

  /// Somebody tapped a notice or an entry of the icon's menu. The page asks where to go, now or as
  /// soon as there is one.
  static func come(to link: String) {
    Inbox.link = link
    one?.trigger("arrived", data: [:])
  }

  // The commands are all here, and not beside what they use. A linker leaves out a file that only adds
  // to a class, and then the command does not exist.

  // Notices.

  @objc public func mayTell(_ invoke: Invoke) {
    UNUserNotificationCenter.current().getNotificationSettings { now in
      invoke.resolve(["may": now.authorizationStatus == .notDetermined ? "ask" : now.authorizationStatus == .denied ? "no" : "yes"])
    }
  }

  @objc public func askToTell(_ invoke: Invoke) {
    UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .badge, .sound]) { yes, _ in
      // What was set before is only taken from here on.
      if yes {
        Notices.shared.plan()
        Notices.shared.badge(Notices.shared.count)
      }
      invoke.resolve(["may": yes ? "yes" : "no"])
    }
  }

  @objc public func tell(_ invoke: Invoke) throws {
    Notices.shared.tell(try invoke.parseArgs(Notice.self)) { error in
      if let error = error { invoke.reject(error.localizedDescription) } else { invoke.resolve() }
    }
  }

  @objc public func remind(_ invoke: Invoke) throws {
    try Notices.shared.remind(try invoke.parseArgs(AllNotices.self).all)
    invoke.resolve()
  }

  /// The number on the icon. iOS leaves it out until somebody allowed notices.
  @objc public func badge(_ invoke: Invoke) throws {
    Notices.shared.badge(try invoke.parseArgs(BadgeArgs.self).count)
    invoke.resolve()
  }

  /// Opens a link that another app of ours takes. iOS says no if there is none.
  @objc public func leave(_ invoke: Invoke) throws {
    guard let link = URL(string: try invoke.parseArgs(LeaveArgs.self).link) else { return invoke.reject("this is not a link") }
    DispatchQueue.main.async {
      UIApplication.shared.open(link, options: [:]) { went in invoke.resolve(["went": went]) }
    }
  }

  /// What is really waiting in the phone, and not what we meant to set.
  @objc public func reminders(_ invoke: Invoke) {
    UNUserNotificationCenter.current().getPendingNotificationRequests { all in
      let waiting: [JSObject] = all.map { one in
        let next = (one.trigger as? UNTimeIntervalNotificationTrigger)?.nextTriggerDate()
        return ["id": one.identifier, "title": one.content.title, "at": (next?.timeIntervalSince1970 ?? 0) * 1000]
      }
      invoke.resolve(["waiting": waiting, "all": Notices.shared.all().count])
    }
  }

  // Secrets. Only Rust asks for these.

  private func why(_ status: OSStatus) -> String { SecCopyErrorMessageString(status, nil) as String? ?? "the keychain said \(status)" }

  @objc public func keepSecret(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(KeepSecretArgs.self)
    let status = Secrets.keep(args.name, args.value)
    if status == errSecSuccess { invoke.resolve() } else { invoke.reject(why(status)) }
  }

  @objc public func secret(_ invoke: Invoke) throws {
    let (status, value) = Secrets.get(try invoke.parseArgs(SecretArgs.self).name)
    if status != errSecSuccess { return invoke.reject(why(status)) }
    invoke.resolve(value.map { ["value": $0] } ?? [:])
  }

  // What must not be seen or lie around.

  /// Until this is off again, the app is blank whenever somebody looks at it from outside. The page
  /// covers itself as well, but iOS does not wait for it.
  @objc public func cover(_ invoke: Invoke) throws {
    let on = try invoke.parseArgs(CoverArgs.self).on
    DispatchQueue.main.async {
      self.covers = on
      invoke.resolve()
    }
  }

  @objc private func leaves() {
    guard covers, cover == nil, let window = manager.viewController?.view.window else { return }
    let blank = UIView(frame: window.bounds)
    blank.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    blank.backgroundColor = .systemBackground
    let lock = UIImageView(image: UIImage(systemName: "lock"))
    lock.tintColor = .secondaryLabel
    lock.preferredSymbolConfiguration = UIImage.SymbolConfiguration(pointSize: 34, weight: .light)
    lock.sizeToFit()
    lock.center = blank.center
    lock.autoresizingMask = [.flexibleTopMargin, .flexibleBottomMargin, .flexibleLeftMargin, .flexibleRightMargin]
    blank.addSubview(lock)
    window.addSubview(blank)
    cover = blank
  }

  /// Copies something that is gone from the clipboard after so long, and that other devices of the
  /// same person never get.
  @objc public func copySecret(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(CopySecretArgs.self)
    UIPasteboard.general.setItems([["public.utf8-plain-text": args.text]], options: [.expirationDate: Date().addingTimeInterval(args.seconds), .localOnly: true])
    invoke.resolve()
  }

  @objc private func back() {
    cover?.removeFromSuperview()
    cover = nil
    if Inbox.waits() { trigger("arrived", data: [:]) }
  }
}

/// The folder that the share target and the app can both open.
enum Inbox {
  static var link: String?

  static var folder: URL? {
    let group = Bundle.main.object(forInfoDictionaryKey: "NBKGroup") as? String ?? ""
    return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?.appendingPathComponent("shared", isDirectory: true)
  }

  private static func all() -> [URL] {
    guard let folder = folder else { return [] }
    let found = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
    return (found ?? []).filter { $0.pathExtension == "json" }.sorted { $0.lastPathComponent < $1.lastPathComponent }
  }

  static func waits() -> Bool { !all().isEmpty }

  static func take() -> [JSObject] {
    all().compactMap { file in
      defer { try? FileManager.default.removeItem(at: file) }
      guard let data = try? Data(contentsOf: file), let one = try? JSONSerialization.jsonObject(with: data) as? [AnyHashable: Any] else { return nil }
      return JSTypes.coerceDictionaryToJSObject(one)
    }
  }
}

@_cdecl("init_plugin_nbk_phone")
func initPlugin() -> Plugin { PhonePlugin() }
