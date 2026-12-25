import ObjectiveC
import UIKit

/// The shell calls this before the app itself begins.
///
/// iOS wants to know early what may run in the background and who hears of a tapped notice, and it
/// says only once what started the app. Tauri and its plugins begin after all of that.
@_cdecl("nbk_early") public func early() {
  Notices.shared.listen()
  Work.shared.register()
  Doors.listen()
}

/// What can start the app: a link, or an entry of the icon's menu such as "New event". The type of
/// each entry is its link.
///
/// Tauri passes on a link only while the app is running, and an entry never. So the classes it made to
/// hear from iOS hear a bit more here.
private enum Doors {
  private static var delegate: UIApplicationDelegate?

  static func listen() {
    // Now its classes are there, and no window is yet.
    NotificationCenter.default.addObserver(forName: UIApplication.didFinishLaunchingNotification, object: nil, queue: nil) { _ in
      scenes()
      app()
    }
  }

  /// Built for iOS 27, an app hears through its scene. Seen on 26 and 27.
  private static func scenes() {
    guard let kind = NSClassFromString("TaoSceneDelegate") else { return }
    let pressed: @convention(block) (AnyObject, UIWindowScene, UIApplicationShortcutItem, @escaping (Bool) -> Void) -> Void = { _, _, item, done in
      PhonePlugin.come(to: item.type)
      done(true)
    }
    class_addMethod(kind, #selector(UIWindowSceneDelegate.windowScene(_:performActionFor:completionHandler:)), imp_implementationWithBlock(pressed), "v@:@@@?")

    typealias Connect = @convention(c) (AnyObject, Selector, UIScene, UISceneSession, UIScene.ConnectionOptions) -> Void
    let name = #selector(UISceneDelegate.scene(_:willConnectTo:options:))
    guard let method = class_getInstanceMethod(kind, name) else { return }
    let its = unsafeBitCast(method_getImplementation(method), to: Connect.self)
    let started: @convention(block) (AnyObject, UIScene, UISceneSession, UIScene.ConnectionOptions) -> Void = { me, scene, session, options in
      if let link = options.shortcutItem?.type ?? options.urlContexts.first?.url.absoluteString { PhonePlugin.come(to: link) }
      its(me, name, scene, session, options)
    }
    method_setImplementation(method, imp_implementationWithBlock(started))
  }

  /// An older iOS may still ask the app itself. Links work there.
  private static func app() {
    let app = UIApplication.shared
    guard let its = app.delegate, let kind = object_getClass(its) else { return }
    let pressed: @convention(block) (AnyObject, UIApplication, UIApplicationShortcutItem, @escaping (Bool) -> Void) -> Void = { _, _, item, done in
      PhonePlugin.come(to: item.type)
      done(true)
    }
    let name = #selector(UIApplicationDelegate.application(_:performActionFor:completionHandler:))
    guard class_addMethod(kind, name, imp_implementationWithBlock(pressed), "v@:@@@?") else { return }
    // iOS asks a delegate what it can do when it gets it, and not again.
    delegate = its
    app.delegate = nil
    app.delegate = its
  }
}
