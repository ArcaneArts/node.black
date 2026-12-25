import Foundation
import Network
import UIKit

/// Connects to a computer in the same network the way iOS wants it. The first time iOS asks whether
/// the app may, and only a connection of its own kind waits for the answer. One from Rust fails at
/// once, and sometimes nobody is asked at all.
///
/// Returns 0 if somebody is there, 1 if iOS does not let this app into the network, and 2 if nobody
/// answers. Takes a while, so never call it where the page is drawn.
@_cdecl("nbk_near") public func near(_ host: UnsafePointer<CChar>, _ port: UInt16) -> Int32 {
  guard let port = NWEndpoint.Port(rawValue: port) else { return 2 }
  let line = NWConnection(host: NWEndpoint.Host(String(cString: host)), port: port, using: .tcp)
  line.start(queue: DispatchQueue(label: "black.node.near"))
  defer { line.cancel() }

  let began = Date()
  var closed: Date?
  while true {
    switch line.state {
    case .ready: return 0
    case .failed, .cancelled: return 2
    case .waiting(let why):
      if line.currentPath?.unsatisfiedReason == .localNetworkDenied {
        // It says the same while the question is on the screen, and then the app is not in front.
        let asks = DispatchQueue.main.sync { UIApplication.shared.applicationState != .active }
        closed = asks ? nil : closed ?? Date()
        if let since = closed, Date().timeIntervalSince(since) > 3 { return 1 }
        if asks { usleep(100_000); continue }
      } else if case .posix(.ECONNREFUSED) = why {
        return 2
      }
    default: break
    }
    if closed == nil, Date().timeIntervalSince(began) > 60 { return 2 }
    if closed == nil, case .preparing = line.state, Date().timeIntervalSince(began) > 10 { return 2 }
    usleep(100_000)
  }
}
