// swift-tools-version:5.5

import PackageDescription

let package = Package(
  name: "tauri-plugin-nbk-phone",
  platforms: [.macOS(.v10_13), .iOS(.v15)],
  products: [.library(name: "tauri-plugin-nbk-phone", type: .static, targets: ["tauri-plugin-nbk-phone"])],
  dependencies: [.package(name: "Tauri", path: "../.tauri/tauri-api")],
  targets: [.target(name: "tauri-plugin-nbk-phone", dependencies: [.byName(name: "Tauri")], path: "Sources")]
)
