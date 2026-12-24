// swift-tools-version: 5.10
import Foundation
import PackageDescription

let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
  .path
let package = Package(
  name: "Switchboard", platforms: [.macOS(.v14)],
  targets: [
    .systemLibrary(name: "rust_coreFFI", path: "Sources/CoreFFI"),
    .executableTarget(
      name: "Switchboard", dependencies: ["rust_coreFFI"],
      linkerSettings: [
        .unsafeFlags(["-L", root + "/rust-core/target/release", "-lrust_core"]),
        .linkedFramework("CoreServices"),
      ]),
    .testTarget(name: "SwitchboardTests", dependencies: ["Switchboard"]),
  ])
