import ObjectiveC
import UIKit

/// "New event" and the like, from touching and holding the icon. The type of each is its link.
///
/// Tauri does not pass these on, so its app delegate gets the method that iOS calls.
enum QuickAdd {
  private static var delegate: UIApplicationDelegate?

  static func listen() {
    NotificationCenter.default.addObserver(forName: UIApplication.didFinishLaunchingNotification, object: nil, queue: nil) { _ in add() }
  }

  private static func add() {
    let app = UIApplication.shared
    guard let its = app.delegate, let kind = object_getClass(its) else { return }
    let does: @convention(block) (AnyObject, UIApplication, UIApplicationShortcutItem, @escaping (Bool) -> Void) -> Void = { _, _, item, done in
      PhonePlugin.come(to: item.type)
      done(true)
    }
    let name = #selector(UIApplicationDelegate.application(_:performActionFor:completionHandler:))
    guard class_addMethod(kind, name, imp_implementationWithBlock(does), "v@:@@@?") else { return }
    // iOS asks a delegate what it can do when it gets it, and not again.
    delegate = its
    app.delegate = nil
    app.delegate = its
  }
}
