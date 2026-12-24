import Observation
import SwiftUI
import UserNotifications

typealias Stack = GroupSnapshot
typealias Service = ServiceSnapshot
typealias Line = LogLine
extension GroupSnapshot: Identifiable {}
extension LogLine: Identifiable { public var id: UInt64 { seq } }
extension StatusSnapshot { var status: String { String(describing: state).capitalized } }
extension TrafficSnapshot { var rate: UInt64 { samples.last ?? 0 } }
extension ServiceSnapshot: Identifiable {
  var active: Bool { view.state == .ready || view.state == .adopted }
  var busy: Bool { !active && view.state != .stopped && view.state != .failed }
  var tint: Color {
    switch view.state {
    case .ready: .healthy
    case .failed: .danger
    case .adopted: .marine
    case .stopped: .muted
    default: .amber
    }
  }
}
extension EngineSnapshot {
  var running: Int { services.filter(\.active).count }
  var alert: Bool {
    !error.isEmpty || !warning.isEmpty
      || services.contains { $0.view.state == .failed || $0.traffic.errors > 0 }
  }
}
enum Panel: String, CaseIterable {
  case overview = "Overview"
  case logs = "Console"
  case radar = "Port Radar"
  case config = "Configuration"
}
final class Listener: EngineEventListener, @unchecked Sendable {
  weak var model: AppViewModel?
  func event(kind: EngineEvent, id: String) {
    DispatchQueue.main.async { [weak model] in
      guard let model else { return }
      if kind == .quit {
        NSApp.terminate(nil)
      } else if kind == .state {
        model.refresh()
      } else if model.selected == id && model.showLogs {
        model.read()
      }
    }
  }
}
@MainActor @Observable final class AppViewModel {
  static let shared = AppViewModel()
  let engine: SwitchboardEngine
  var data = EngineSnapshot(
    groups: [], services: [], proxy: Proxy(enabled: false, listenPort: 7070, idleTimeoutMins: 0),
    error: "", warning: "")
  var discoveries: [DiscoveredListener] = []
  var editing: ServiceEdit?
  var scanning = false
  var notificationsEnabled = false
  @ObservationIgnored private var previouslyReady = Set<String>()
  func discover() {
    guard !scanning else { return }
    scanning = true
    let api = engine
    Task {
      let items = await Task.detached(priority: .utility) { api.discover() }.value
      if panel == .radar { discoveries = items }
      scanning = false
    }
  }
  func terminate(_ item: DiscoveredListener) {
    let api = engine
    Task {
      notice = await Task.detached { api.terminateListener(port: item.port, owner: item.owner) }
        .value
      discover()
    }
  }
  func showForm(id: String? = nil, listener: DiscoveredListener? = nil) {
    if draft == saved { reload() }
    guard let config = engine.parseConfig(raw: draft) else {
      notice = "Fix the TOML errors before editing services."
      return
    }
    editing = ServiceEdit(config: config, original: id, listener: listener)
  }
  var selected = ""
  var panel = Panel.overview
  var notice = ""
  var draft = ""
  var saved = ""
  var stream = "All"
  var lines = [Line]()
  var showLogs = false
  var quitting = false
  @ObservationIgnored private var loading = false
  @ObservationIgnored private var pending = false
  @ObservationIgnored private var window: NSWindow?
  @ObservationIgnored private var closeToken: NSObjectProtocol?
  var service: Service? { data.services.first { $0.id == selected } }
  init() {
    let listener = Listener()
    engine = SwitchboardEngine(listener: listener)
    listener.model = self
    refresh()
    reload()
  }
  func refresh() {
    let result = engine.snapshot()
    if notificationsEnabled && !quitting && window?.isKeyWindow != true {
      for row in result.services where row.view.state == .failed && previouslyReady.contains(row.id)
      {
        let content = UNMutableNotificationContent()
        content.title = "\(row.name) stopped unexpectedly"
        content.body = row.view.message
        content.userInfo = ["service": row.id]
        UNUserNotificationCenter.current().add(
          UNNotificationRequest(identifier: row.id, content: content, trigger: nil))
      }
    }
    previouslyReady = Set(
      result.services.filter {
        $0.view.state == .ready || ($0.view.state == .exited && previouslyReady.contains($0.id))
      }.map(\.id))
    let removedLastService = !data.services.isEmpty && result.services.isEmpty
    data = result
    if service == nil {
      select(data.services.first?.id ?? "")
      if panel == .logs && removedLastService { panel = .overview }
    }
    if draft == saved && panel == .config && editing == nil && engine.config() != saved { reload() }
  }
  func reload() {
    saved = engine.config()
    draft = saved
  }
  func select(_ id: String) {
    selected = id
    lines = []
    stream = "All"
    if showLogs { read() }
  }
  func read() {
    guard showLogs, !selected.isEmpty else { return }
    if loading {
      pending = true
      return
    }
    loading = true
    let id = selected
    let after = lines.last?.seq ?? 0
    let api = engine
    Task {
      let batch = await Task.detached(priority: .utility) {
        api.logs(id: id, after: after)
      }.value
      if selected == id && showLogs && !batch.isEmpty && (lines.last?.seq ?? 0) == after {
        lines.appendBatch(batch)
      }
      loading = false
      if pending {
        pending = false
        read()
      }
    }
  }
  func run(_ action: String, _ id: String = "", _ value: String = "") {
    let api = engine
    if action == "scan" { discover() }
    notice = ""
    Task {
      let error = await Task.detached { api.command(action: action, id: id, value: value) }.value
      if !error.isEmpty && error != "Startup cancelled" {
        notice = error
      } else if action == "save" {
        reload()
        select(selected)
        refresh()
        panel = .overview
        return
      } else if action == "clear" && selected == id {
        lines = []
        read()
      }
      refresh()
    }
  }
  func open(_ tab: Panel = .overview, _ id: String? = nil) {
    panel = tab
    if let id { select(id) }
    if tab == .config && draft == saved { reload() }
    if window == nil {
      let w = NSWindow(contentViewController: NSHostingController(rootView: Dashboard(model: self)))
      w.title = "Switchboard"
      w.titlebarAppearsTransparent = true
      w.titleVisibility = .hidden
      w.styleMask.insert(.fullSizeContentView)
      w.isReleasedWhenClosed = false
      w.setContentSize(NSSize(width: 1060, height: 710))
      w.center()
      w.setFrameAutosaveName("Switchboard")
      window = w
      closeToken = NotificationCenter.default.addObserver(
        forName: NSWindow.willCloseNotification, object: w, queue: .main
      ) { [weak self] _ in
        Task { @MainActor in
          if let token = self?.closeToken { NotificationCenter.default.removeObserver(token) }
          self?.discoveries = []
          self?.window = nil
          self?.showLogs = false
          self?.lines = []
        }
      }
    }
    NSApp.activate(ignoringOtherApps: true)
    window?.makeKeyAndOrderFront(nil)
  }
}
@MainActor final class Delegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    let id = response.notification.request.content.userInfo["service"] as? String
    DispatchQueue.main.async {
      AppViewModel.shared.open(.logs, id)
      completionHandler()
    }
  }
  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    completionHandler([.banner, .list])
  }
  func applicationDidFinishLaunching(_ notification: Notification) {
    let model = AppViewModel.shared
    if Bundle.main.bundleURL.pathExtension == "app"
      && ProcessInfo.processInfo.environment["SWITCHBOARD_SMOKE"] == nil
    {
      let center = UNUserNotificationCenter.current()
      center.delegate = self
      center.requestAuthorization(options: [.alert]) { allowed, _ in
        DispatchQueue.main.async { model.notificationsEnabled = allowed }
      }
    }
    if ProcessInfo.processInfo.arguments.contains("--dashboard") {
      model.open(ProcessInfo.processInfo.arguments.contains("--console") ? .logs : .overview)
    }
  }
  func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
    let m = AppViewModel.shared
    if !m.quitting {
      m.quitting = true
      let api = m.engine
      // AppKit waits in a nested modal run loop during deferred termination.
      DispatchQueue.global(qos: .userInitiated).async {
        _ = api.command(action: "quit", id: "", value: "")
        RunLoop.main.perform(inModes: [.modalPanel, .default, .common]) {
          MainActor.assumeIsolated { NSApp.reply(toApplicationShouldTerminate: true) }
        }
      }
    }
    return .terminateLater
  }
}
@main struct SwitchboardApp: App {
  @NSApplicationDelegateAdaptor(Delegate.self) var delegate
  @State private var model = AppViewModel.shared
  var body: some Scene {
    MenuBarExtra {
      Popover(model: model)
    } label: {
      let data = model.data
      Label(
        "\(data.running)",
        systemImage: data.alert
          ? "exclamationmark.circle.fill"
          : data.services.contains { $0.traffic.rate > 0 } ? "waveform.path.ecg" : "switch.2")
    }.menuBarExtraStyle(.window)
  }
}

extension Array where Element == LogLine {
  mutating func appendBatch(_ batch: [Line]) {
    let after = last?.seq ?? 0
    if let first = batch.first, first.seq > after + 1, !isEmpty {
      append(
        Line(
          seq: first.seq - 1, time: first.time, stream: "system",
          text: "… skipped \(first.seq-after-1) lines during burst …"))
    }
    append(contentsOf: batch)
    // Bound TextKit storage even for huge lines and verbose ANSI output.
    var bytes = 0
    var keep = 0
    for line in reversed().prefix(1000) {
      bytes += line.text.utf8.count
      if bytes > 512 * 1024 { break }
      keep += 1
    }
    if keep < count { removeFirst(count - keep) }
  }
}
