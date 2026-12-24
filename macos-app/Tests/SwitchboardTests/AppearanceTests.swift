import SwiftUI
import XCTest

@testable import Switchboard

final class AppearanceTests: XCTestCase {
  @MainActor
  func testWorkspaceLayouts() async throws {
    guard let output = ProcessInfo.processInfo.environment["SWITCHBOARD_PREVIEWS"] else {
      throw XCTSkip("Set SWITCHBOARD_PREVIEWS to render the sample workspace")
    }
    _ = NSApplication.shared
    let folder = URL(fileURLWithPath: output)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let file = folder.appendingPathComponent("preview.toml")
    try "version=1\n[proxy]\nenabled=false\n".write(to: file, atomically: true, encoding: .utf8)
    setenv("SWITCHBOARD_CONFIG", file.path, 1)
    defer { unsetenv("SWITCHBOARD_CONFIG") }
    let model = AppViewModel()
    defer { _ = model.engine.command(action: "quit", id: "", value: "") }
    func render<V: View>(
      _ name: String, _ view: V, _ width: CGFloat = 1060, _ height: CGFloat = 710,
      dark: Bool = false
    ) throws {
      let rect = NSRect(x: 0, y: 0, width: width, height: height)
      let window = NSWindow(
        contentRect: rect, styleMask: [.borderless], backing: .buffered, defer: false)
      let hosting = NSHostingView(
        rootView: view.environment(\.colorScheme, dark ? .dark : .light).frame(
          width: width, height: height, alignment: .topLeading))
      window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
      window.contentView = hosting
      hosting.frame = rect
      hosting.layoutSubtreeIfNeeded()
      window.displayIfNeeded()
      let bitmap = try XCTUnwrap(hosting.bitmapImageRepForCachingDisplay(in: rect))
      hosting.cacheDisplay(in: rect, to: bitmap)
      try XCTUnwrap(bitmap.representation(using: .png, properties: [:])).write(
        to: folder.appendingPathComponent(name + ".png"))
    }
    try render("welcome", Dashboard(model: model))
    func service(
      _ name: String, _ port: UInt16?, _ route: String?, _ active: Bool = true,
      _ group: String = "studio"
    ) -> ServiceSnapshot {
      ServiceSnapshot(
        id: name, name: name, group: group, token: "", port: port,
        route: route.map { RouteSnapshot(subdomain: $0, wakeOnRequest: true) },
        view: StatusSnapshot(
          state: active ? .ready : .stopped, pid: active ? Int32(port ?? 3241) + 3120 : 0,
          owner: nil, message: "", action: ""),
        traffic: TrafficSnapshot(
          samples: (0..<60).map { UInt64(($0 * 23 % 41) + 3) }, errors: 0, ws: 2, p95: 21))
    }
    model.data = EngineSnapshot(
      groups: [
        GroupSnapshot(id: "studio", name: "Studio"),
        GroupSnapshot(id: "tools", name: "Background jobs"),
      ],
      services: [
        service("Web frontend", 3000, "studio"), service("Core API", 8080, "api"),
        service("PostgreSQL", 5432, nil), service("Redis", 6379, nil, false),
        service("Email worker", nil, nil, false, "tools"),
      ], proxy: Proxy(enabled: true, listenPort: 7070, idleTimeoutMins: 0), error: "", warning: "")
    model.selected = "Core API"
    try render("overview", Dashboard(model: model))
    try render("dark", Dashboard(model: model), dark: true)
    try render("menu", Popover(model: model), 388, 630)
    model.panel = .logs
    let strings = [
      "Starting Core API", "Loading environment from .env", "Connected to PostgreSQL",
      "Listening at http://localhost:8080", "GET /users    200    12 ms",
      "GET /projects    200    18 ms",
    ]
    for (i, value) in strings.enumerated() {
      let stamp: UInt64 = 1_786_200_000_000 + UInt64(i * 1000)
      model.lines.append(
        LogLine(seq: UInt64(i + 1), time: stamp, stream: i == 0 ? "system" : "stdout", text: value))
    }
    try render("console", Dashboard(model: model), 900, 580, dark: true)
    model.panel = .radar
    model.discoveries = [
      DiscoveredListener(
        port: 8787, owner: OwnerSnapshot(pid: 315, path: "/usr/bin/ruby", born: 123), managed: false
      )
    ]
    try render("radar", Dashboard(model: model), 900, 580)
    model.panel = .config
    model.draft = model.engine.example()
    try render("configuration", Dashboard(model: model))
    let config = try XCTUnwrap(model.engine.parseConfig(raw: model.draft))
    try render(
      "editor",
      ServiceEditor(
        model: model, edit: ServiceEdit(config: config, original: "preview", listener: nil)), 560,
      670)
  }
}
