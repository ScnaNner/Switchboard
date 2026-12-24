import SwiftUI

private func slug(_ input: String) -> String {
  input.folding(options: [.diacriticInsensitive, .widthInsensitive], locale: .current).lowercased()
    .split { !$0.isLetter && !$0.isNumber }.joined(separator: "-")
}
struct ServiceEdit: Identifiable {
  let id = UUID()
  let config: Config
  let original: String?
  let listener: DiscoveredListener?
}

struct ServiceEditor: View {
  let model: AppViewModel
  let edit: ServiceEdit
  private let importHint: String
  @Environment(\.dismiss) private var dismiss
  @State private var spec: ServiceSpec
  @State private var port: String
  @State private var kind: String
  @State private var seconds: String
  @State private var probePort: String
  @State private var pattern: String
  @State private var delay: String
  @State private var host: String
  @State private var wake: Bool
  @State private var newGroup = ""
  @State private var error = ""
  @State private var deleting = false
  @State private var autoId: Bool
  init(model: AppViewModel, edit: ServiceEdit) {
    self.model = model
    self.edit = edit
    let path = edit.listener?.owner.path ?? ""
    let name = (path as NSString).lastPathComponent
    let postgres = edit.listener.flatMap { postgresCommand(port: $0.port, owner: $0.owner) }
    if postgres != nil {
      importHint =
        "Matched the running Homebrew cluster. Start runs PostgreSQL directly under Switchboard."
    } else if name == "postgres" {
      importHint = "Add -D followed by this server’s data directory, or set PGDATA."
    } else {
      importHint = "Only the executable is known. Add any required arguments before starting."
    }
    let command = path.isEmpty ? "" : "'" + path.replacingOccurrences(of: "'", with: "'\\''") + "'"
    let row =
      edit.config.services.first { $0.id == edit.original }
      ?? ServiceSpec(
        id: slug(name), name: name, groupId: edit.config.groups.first?.id ?? "",
        command: postgres ?? command,
        port: edit.listener?.port, workingDir: nil, envFile: nil, env: [:], stopCommand: nil,
        stopSignal: postgres == nil ? nil : "SIGINT", stopTimeoutSecs: postgres == nil ? nil : 120,
        dependsOn: [], readiness: nil, proxy: nil,
        autoAdopt: false)
    _spec = State(initialValue: row)
    _autoId = State(initialValue: edit.original == nil)
    _port = State(initialValue: row.port.map(String.init) ?? "")
    _kind = State(initialValue: row.readiness?.kind ?? (row.port == nil ? "none" : "tcp_port"))
    _seconds = State(initialValue: String(row.readiness?.timeoutSecs ?? 30))
    _probePort = State(initialValue: row.readiness?.port.map(String.init) ?? "")
    _pattern = State(initialValue: row.readiness?.pattern ?? "")
    _delay = State(initialValue: String(row.readiness?.delayMs ?? 1000))
    _host = State(initialValue: row.proxy?.subdomain ?? "")
    _wake = State(initialValue: row.proxy?.wakeOnRequest ?? true)
  }
  private func pathField(
    _ title: String, _ key: WritableKeyPath<ServiceSpec, String?>, folder: Bool
  ) -> some View {
    HStack {
      TextField(
        title,
        text: Binding(
          get: { spec[keyPath: key] ?? "" }, set: { spec[keyPath: key] = $0.isEmpty ? nil : $0 }))
      Button {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = folder
        panel.canChooseFiles = !folder
        panel.showsHiddenFiles = !folder
        if panel.runModal() == .OK { spec[keyPath: key] = panel.url?.path }
      } label: {
        Image(systemName: "folder")
      }.help("Choose \(title)")
    }
  }
  private func apply(delete: Bool = false) {
    var row = spec
    var group: GroupSnapshot?
    if !delete {
      if row.groupId.isEmpty {
        row.groupId = slug(newGroup)
        group = GroupSnapshot(id: row.groupId, name: newGroup)
      }
      guard !row.name.trimmingCharacters(in: .whitespaces).isEmpty, !row.id.isEmpty,
        !row.groupId.isEmpty, !row.command.isEmpty
      else {
        error = "Enter a name, ID, group and command."
        return
      }
      row.port = UInt16(port)
      guard port.isEmpty || (row.port ?? 0) > 0 else {
        error = "Use a port from 1 to 65535."
        return
      }
      if kind == "none" {
        row.readiness = nil
      } else {
        guard let t = UInt64(seconds), t > 0 else {
          error = "Enter a positive timeout."
          return
        }
        if kind == "tcp_port" && !probePort.isEmpty && UInt16(probePort) == nil {
          error = "Check the readiness port."
          return
        }
        if kind == "delay" && UInt64(delay) == nil {
          error = "Enter a delay in milliseconds."
          return
        }
        if kind == "log_match" && pattern.isEmpty {
          error = "Enter a readiness pattern."
          return
        }
        row.readiness = Probe(
          kind: kind, timeoutSecs: t, port: kind == "tcp_port" ? UInt16(probePort) : nil,
          pattern: kind == "log_match" ? pattern : nil,
          delayMs: kind == "delay" ? UInt64(delay) : nil)
      }
      row.proxy =
        host.isEmpty ? nil : RouteSnapshot(subdomain: host.lowercased(), wakeOnRequest: wake)
    }
    let result = model.engine.editService(
      raw: model.draft, original: edit.original ?? "", service: delete ? nil : row, group: group)
    guard result.error.isEmpty else {
      error = result.error
      return
    }
    model.draft = result.raw
    model.panel = .config
    dismiss()
  }
  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      HStack {
        Mark(size: 32)
        Text(edit.original == nil ? "Add service" : "Edit service").font(
          .system(size: 19, weight: .semibold))
        Spacer()
        Text(spec.id).font(.callout.monospaced()).foregroundStyle(.secondary)
      }
      Rule()
      Form {
        Section("Identity") {
          TextField("Name", text: $spec.name).onChange(of: spec.name) { _, name in
            if autoId { spec.id = slug(name) }
          }
          TextField(
            "ID",
            text: Binding(
              get: { spec.id },
              set: {
                spec.id = $0
                autoId = false
              }))
          Picker("Group", selection: $spec.groupId) {
            ForEach(edit.config.groups) { g in Text(g.name).tag(g.id) }
            Text("＋ New group").tag("")
          }
          if spec.groupId.isEmpty { TextField("Group name", text: $newGroup) }
        }
        Section("Process") {
          if edit.listener != nil {
            Text(importHint).font(
              .caption
            ).foregroundStyle(.secondary)
          }
          LabeledContent("Command") {
            PlainTextField(text: $spec.command).frame(height: 18).clipped().accessibilityLabel(
              "Command")
          }
          pathField("Working directory", \.workingDir, folder: true)
          pathField("Environment file", \.envFile, folder: false)
          TextField("Port", text: $port, prompt: Text("Optional"))
          Toggle("Adopt a matching executable automatically", isOn: $spec.autoAdopt)
        }
        let peers = edit.config.services.filter { $0.id != edit.original }
        if !peers.isEmpty {
          Section("Depends on") {
            ForEach(peers, id: \.id) { peer in
              Toggle(
                peer.name,
                isOn: Binding(
                  get: { spec.dependsOn.contains(peer.id) },
                  set: { on in
                    spec.dependsOn.removeAll { $0 == peer.id }
                    if on { spec.dependsOn.append(peer.id) }
                  })
              ).toggleStyle(.checkbox)
            }
          }
        }
        Section("Readiness") {
          Picker("Probe", selection: $kind) {
            Text("None").tag("none")
            Text("TCP port").tag("tcp_port")
            Text("Log pattern").tag("log_match")
            Text("Delay").tag("delay")
          }
          if kind == "tcp_port" {
            TextField(
              "Probe port", text: $probePort, prompt: Text(port.isEmpty ? "Service port" : port))
          }
          if kind == "log_match" {
            LabeledContent("Regular expression") {
              PlainTextField(text: $pattern).frame(height: 18).clipped().accessibilityLabel(
                "Regular expression")
            }
          }
          if kind == "delay" { TextField("Delay (ms)", text: $delay) }
          if kind != "none" { TextField("Timeout (seconds)", text: $seconds) }
        }
        Section("Local route") {
          HStack {
            TextField("Subdomain", text: $host, prompt: Text("Optional"))
            Text(".localhost").foregroundStyle(.secondary)
          }
          Toggle("Wake on request", isOn: $wake).disabled(host.isEmpty)
        }
      }.formStyle(.grouped).scrollContentBackground(.hidden).autocorrectionDisabled().padding(
        .horizontal, -17)
      Rule()
      if !error.isEmpty { Text(error).foregroundStyle(.red).lineLimit(3) }
      Text("Review the TOML before saving. This replaces formatting and comments.")
        .font(.system(size: 12)).foregroundStyle(Color.muted)
      HStack {
        if edit.original != nil {
          Button("Delete", role: .destructive) { deleting = true }.buttonStyle(
            ActionStyle(kind: .destructive))
        }
        Spacer()
        Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction).buttonStyle(ActionStyle())
        Button("Review changes") { apply() }.buttonStyle(ActionStyle(kind: .primary))
          .keyboardShortcut(
            .defaultAction)
      }
    }.padding(22).background(Color.paper).foregroundStyle(Color.ink).tint(.iris).frame(
      width: 560, height: min(670, (NSScreen.main?.visibleFrame.height ?? 800) - 100)
    )
    .alert("Remove this service from the draft?", isPresented: $deleting) {
      Button("Remove", role: .destructive) { apply(delete: true) }
      Button("Cancel", role: .cancel) {}
    }
  }
}
extension DiscoveredListener: Identifiable {
  public var id: String { "\(port)-\(owner.pid)-\(owner.born)" }
}
struct Discovery: View {
  let model: AppViewModel
  @State private var target: DiscoveredListener?
  @State private var confirming = false
  var body: some View {
    HStack {
      Text("Discovered on this Mac").captionLabel()
      Spacer()
      if model.scanning {
        ProgressView().controlSize(.small)
      } else {
        Text(model.discoveries.count == 1 ? "1 listener" : "\(model.discoveries.count) listeners")
          .foregroundStyle(Color.muted)
      }
    }.padding(.top, 25).padding(.bottom, 10)
    ForEach(model.discoveries) { item in
      HStack(spacing: 12) {
        PortNumber(value: item.port)
        VStack(alignment: .leading, spacing: 3) {
          Text((item.owner.path as NSString).lastPathComponent).fontWeight(.medium)
          Text("PID \(String(item.owner.pid))  ·  \(item.owner.path)").font(.caption)
            .foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
        }.help(item.owner.path)
        Spacer()
        if item.managed {
          Text("Managed").foregroundStyle(Color.healthy)
        } else {
          Button("Import…") { model.showForm(listener: item) }.buttonStyle(
            ActionStyle(compact: true))
          Button("Kill", role: .destructive) {
            target = item
            confirming = true
          }.buttonStyle(ActionStyle(kind: .destructive, compact: true))
        }
      }.padding(.vertical, 13)
      Rule()
    }
    .alert("Terminate this external process?", isPresented: $confirming, presenting: target) {
      item in
      Button("Cancel", role: .cancel) {}
      Button("Terminate", role: .destructive) { model.terminate(item) }
    } message: { item in
      Text(
        "\(item.owner.path) · PID \(String(item.owner.pid)) on port \(String(item.port)) will be force quit if it ignores SIGTERM for five seconds."
      )
    }
  }
}
