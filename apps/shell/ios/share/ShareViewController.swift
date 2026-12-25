import UIKit
import UniformTypeIdentifiers

/// The app in the share sheet of an iPhone. It leaves what was shared in a folder that the app can
/// open too, and then opens the app. Everything else happens there.
class ShareViewController: UIViewController {
  private let work = DispatchGroup()
  private var texts: [String] = []
  private var files: [[String: Any]] = []
  private let folder: URL? = {
    let group = Bundle.main.object(forInfoDictionaryKey: "NBKGroup") as? String ?? ""
    return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?.appendingPathComponent("shared", isDirectory: true)
  }()

  override func viewDidLoad() {
    super.viewDidLoad()
    let items = (extensionContext?.inputItems as? [NSExtensionItem]) ?? []
    guard let folder = folder else { return close() }
    let mine = folder.appendingPathComponent(UUID().uuidString.lowercased(), isDirectory: true)
    try? FileManager.default.createDirectory(at: mine, withIntermediateDirectories: true)
    for one in items.flatMap({ $0.attachments ?? [] }) { take(one, into: mine) }
    work.notify(queue: .main) {
      let title = items.first?.attributedTitle?.string ?? ""
      let all: [String: Any] = ["text": self.texts.joined(separator: "\n"), "title": title, "files": self.files]
      // The name sorts by time. It is written last, so the app never finds half of it.
      let name = String(format: "%013.0f.json", Date().timeIntervalSince1970 * 1000)
      if let data = try? JSONSerialization.data(withJSONObject: all) { try? data.write(to: folder.appendingPathComponent(name), options: .atomic) }
      self.kept = true
      self.finish()
    }
  }

  // Only what is on the screen can open an app.
  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    appeared = true
    finish()
  }

  private var kept = false
  private var appeared = false
  private func finish() {
    guard kept, appeared else { return }
    openApp()
  }

  private func take(_ one: NSItemProvider, into mine: URL) {
    let words = [UTType.url, .plainText].first { one.hasItemConformingToTypeIdentifier($0.identifier) }
    if let words = words, !one.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
      work.enter()
      one.loadItem(forTypeIdentifier: words.identifier, options: nil) { value, _ in
        DispatchQueue.main.async {
          if let url = value as? URL { self.texts.append(url.absoluteString) } else if let text = value as? String { self.texts.append(text) }
          self.work.leave()
        }
      }
      return
    }
    guard let type = one.registeredTypeIdentifiers.first(where: { UTType($0)?.conforms(to: .data) ?? false }) ?? one.registeredTypeIdentifiers.first else { return }
    work.enter()
    one.loadFileRepresentation(forTypeIdentifier: type) { file, _ in
      // The file is gone when this returns.
      var kept: [String: Any]?
      if let file = file {
        let copy = mine.appendingPathComponent(file.lastPathComponent)
        if (try? FileManager.default.copyItem(at: file, to: copy)) != nil {
          let size = (try? copy.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
          kept = ["path": copy.path, "name": one.suggestedName.map { $0.contains(".") ? $0 : "\($0).\(file.pathExtension)" } ?? file.lastPathComponent, "type": UTType(type)?.preferredMIMEType ?? "", "size": size]
        }
      }
      DispatchQueue.main.async {
        if let kept = kept { self.files.append(kept) }
        self.work.leave()
      }
    }
  }

  /// An extension has no direct way to do this. If it ever stops working, the app finds what was
  /// shared the next time somebody opens it.
  private func openApp() {
    guard let scheme = Bundle.main.object(forInfoDictionaryKey: "NBKScheme") as? String, let url = URL(string: "\(scheme):/arrived") else { return close() }
    var next: UIResponder? = self
    while let one = next, !(one is UIApplication) { next = one.next }
    guard let app = next as? UIApplication else { return close() }
    // Closing at once would take the question back.
    app.open(url, options: [:]) { _ in self.close() }
    DispatchQueue.main.asyncAfter(deadline: .now() + 2) { self.close() }
  }

  private var closed = false
  private func close() {
    guard !closed else { return }
    closed = true
    extensionContext?.completeRequest(returningItems: nil)
  }
}
