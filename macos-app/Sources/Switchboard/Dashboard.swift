import SwiftUI

struct Dashboard: View {
  @Bindable var model: AppViewModel
  var body: some View {
    HStack(spacing: 0) {
      Sidebar(model: model)
      Rectangle().fill(Color.keyline).frame(width: 1)
      VStack(alignment: .leading, spacing: 18) {
        Notice(model: model)
        switch model.panel {
        case .config: Editor(model: model)
        case .radar: Radar(model: model)
        case .overview: Overview(model: model)
        case .logs:
          if let s = model.service {
            ServiceDetail(model: model, s: s)
          } else {
            Overview(model: model)
          }
        }
      }.padding(.horizontal, 30).padding(.top, 42).padding(.bottom, 25)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading).background(
          Color.paper)
    }.frame(minWidth: 900, minHeight: 580).foregroundStyle(Color.ink).tint(.iris)
      .sheet(item: $model.editing) { edit in ServiceEditor(model: model, edit: edit) }
      .onChange(of: model.panel) { _, p in
        if p == .config && model.saved == model.draft { model.reload() }
        if p == .radar { model.run("scan") } else { model.discoveries = [] }
      }
  }
}

struct Sidebar: View {
  let model: AppViewModel
  @State private var folded: Set<String> = []
  func item(
    _ title: String, _ symbol: String, active: Bool, service: Service? = nil,
    action: @escaping () -> Void
  ) -> some View {
    Button(action: action) {
      HStack(spacing: 10) {
        Image(systemName: symbol).font(.system(size: 14, weight: .medium)).frame(width: 19)
          .foregroundStyle(active ? Color.iris : .muted)
        Text(title).font(.system(size: 13, weight: active ? .semibold : .regular)).lineLimit(1)
        Spacer(minLength: 0)
        if let service { Dot(s: service) }
      }.foregroundStyle(active ? Color.iris : .ink).padding(.horizontal, 11).frame(height: 34)
        .background(active ? Color.selectedRow : .clear, in: RoundedRectangle(cornerRadius: 8))
        .contentShape(Rectangle())
    }.buttonStyle(SidebarButtonStyle()).help(title)
  }
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      Brand().padding(.leading, 9).padding(.bottom, 18)
      VStack(spacing: 4) {
        item("Overview", "square.grid.2x2", active: model.panel == .overview) {
          model.panel = .overview
        }.keyboardShortcut("1")
        item("Port Radar", "dot.radiowaves.left.and.right", active: model.panel == .radar) {
          model.panel = .radar
        }.keyboardShortcut("2")
      }
      ScrollView {
        VStack(alignment: .leading, spacing: 10) {
          ForEach(model.data.groups) { group in
            VStack(alignment: .leading, spacing: 2) {
              let closed = folded.contains(group.id)
              Button {
                if closed { folded.remove(group.id) } else { folded.insert(group.id) }
              } label: {
                HStack {
                  Text(group.name).captionLabel().lineLimit(1)
                  Spacer()
                  Image(systemName: closed ? "chevron.right" : "chevron.down").font(
                    .system(size: 9, weight: .semibold)
                  ).foregroundStyle(Color.muted)
                }.padding(.horizontal, 11).frame(height: 26).contentShape(Rectangle())
              }.buttonStyle(.plain)
              if !closed {
                ForEach(model.data.services.filter { $0.group == group.id }) { s in
                  item(
                    s.name, ServiceGlyph(s: s).identity.0,
                    active: model.panel == .logs && model.selected == s.id, service: s
                  ) {
                    model.select(s.id)
                    model.panel = .logs
                  }
                }
              }
            }
          }
        }
      }.padding(.vertical, 12).scrollBounceBehavior(.basedOnSize)
      if model.panel != .overview || model.data.services.isEmpty {
        Button {
          model.showForm()
        } label: {
          HStack(spacing: 10) {
            Image(systemName: "plus").frame(width: 19)
            Text("Add service")
            Spacer()
          }
          .padding(.horizontal, 11).frame(height: 34).contentShape(Rectangle())
        }.buttonStyle(SidebarButtonStyle()).keyboardShortcut("n").foregroundStyle(Color.muted)
      }
      item("Configuration", "slider.horizontal.3", active: model.panel == .config) {
        model.panel = .config
      }.keyboardShortcut(",")
      Rule().padding(.vertical, 11).padding(.horizontal, 8)
      HStack(spacing: 8) {
        let on = model.data.proxy.enabled && model.data.warning.isEmpty
        Circle().fill(on ? Color.healthy : Color.muted).frame(width: 7, height: 7)
        Text(
          model.quitting
            ? "Shutting down…"
            : on ? "Local proxy" : model.data.proxy.enabled ? "Proxy unavailable" : "Proxy off")
        Spacer()
        if on { Text(":\(String(model.data.proxy.listenPort))").monospaced() }
      }.font(.system(size: 12, weight: .medium)).foregroundStyle(Color.muted).padding(
        .horizontal, 12)
    }.padding(.horizontal, 14).padding(.top, 44).padding(.bottom, 19).frame(width: 229).background(
      Color.rail)
  }
}
struct SidebarButtonStyle: ButtonStyle {
  @State private var hovered = false
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.background(
      hovered ? Color.muted.opacity(0.09) : .clear, in: RoundedRectangle(cornerRadius: 8)
    )
    .onHover { hovered = $0 }.opacity(configuration.isPressed ? 0.6 : 1)
  }
}

struct Heading: View {
  let title: String
  var body: some View {
    Text(title).font(.system(size: 26, weight: .semibold)).tracking(-0.65).lineLimit(1)
  }
}

struct Overview: View {
  let model: AppViewModel
  var body: some View {
    HStack {
      Heading(title: "Overview")
      Spacer()
      if !model.data.services.isEmpty {
        Button {
          model.showForm()
        } label: {
          Label("Add service", systemImage: "plus")
        }.buttonStyle(ActionStyle(kind: .primary)).keyboardShortcut("n")
      }
    }
    ScrollView {
      VStack(alignment: .leading, spacing: 26) {
        WorkspaceHeader(snapshot: model.data)
        if model.data.services.isEmpty {
          Welcome(model: model)
        } else {
          ForEach(model.data.groups) { g in StackSection(model: model, g: g) }
        }
      }.padding(.bottom, 4)
    }.scrollBounceBehavior(.basedOnSize)
  }
}

struct Welcome: View {
  let model: AppViewModel
  func option(
    _ title: String, _ detail: String, _ symbol: String, _ color: Color,
    action: @escaping () -> Void
  ) -> some View {
    Button(action: action) {
      HStack(spacing: 14) {
        Image(systemName: symbol).font(.system(size: 17, weight: .medium))
          .foregroundStyle(color).frame(width: 36, height: 36).background(
            color.opacity(0.1), in: RoundedRectangle(cornerRadius: 10))
        VStack(alignment: .leading, spacing: 4) {
          Text(title).font(.system(size: 14, weight: .semibold))
          Text(detail).font(.system(size: 13)).foregroundStyle(Color.muted).fixedSize(
            horizontal: false, vertical: true)
        }
        Spacer()
        Image(systemName: "chevron.right").font(.system(size: 11, weight: .medium)).foregroundStyle(
          Color.muted)
      }.padding(.horizontal, 18).padding(.vertical, 15).contentShape(Rectangle())
    }.buttonStyle(SidebarButtonStyle())
  }
  var body: some View {
    VStack(alignment: .leading, spacing: 13) {
      Text("Set up your workspace").font(.system(size: 17, weight: .semibold))
      VStack(spacing: 0) {
        option(
          "Add a service", "Choose a command, working directory and dependencies.", "terminal",
          .iris
        ) { model.showForm() }
        Rule().padding(.leading, 68)
        option(
          "Import from Port Radar", "Find servers already running on this Mac.",
          "dot.radiowaves.left.and.right", .marine
        ) { model.panel = .radar }
        Rule().padding(.leading, 68)
        option(
          "Try the Studio example", "Preview a worker and a Ruby server on port 8787.",
          "square.stack.3d.up", .amber
        ) {
          model.draft = model.engine.example()
          model.panel = .config
        }.disabled(!model.data.error.isEmpty || model.saved != model.draft)
      }.panelSurface()
    }
  }
}

struct ServiceDetail: View {
  let model: AppViewModel, s: Service
  var body: some View {
    HStack(spacing: 14) {
      ServiceGlyph(s: s, size: 46)
      VStack(alignment: .leading, spacing: 6) {
        Heading(title: s.name)
        HStack(spacing: 12) {
          Badge(s: s)
          if s.view.pid > 0 {
            Text("PID \(String(s.view.pid))").font(.system(size: 12, design: .monospaced))
              .foregroundStyle(Color.muted)
          }
          RouteLink(model: model, s: s)
        }
      }
      Spacer(minLength: 4)
      Button("Edit") { model.showForm(id: s.id) }.buttonStyle(ActionStyle())
      Start(model: model, s: s, expanded: true)
    }
    if s.route != nil && model.data.proxy.enabled { Pulse(model: model, s: s) }
    Diagnostic(model: model, s: s)
    LogViewer(model: model)
  }
}

struct Editor: View {
  @Bindable var model: AppViewModel
  @State private var confirm = false
  var body: some View {
    HStack {
      Heading(title: "Configuration")
      Spacer()
      Button("Reload") { model.reload() }.buttonStyle(ActionStyle())
      Button("Save changes") {
        if model.engine.config() != model.saved {
          confirm = true
        } else {
          model.run("save", "", model.draft)
        }
      }.keyboardShortcut("s").buttonStyle(ActionStyle(kind: .primary))
    }
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 8) {
        Image(systemName: "doc.text").foregroundStyle(Color.iris)
        Text("config.toml").font(.system(size: 13, weight: .medium, design: .monospaced))
        if model.draft != model.saved {
          Circle().fill(Color.amber).frame(width: 6, height: 6).help("Unsaved changes")
        }
        Spacer()
        Menu("Edit service") {
          ForEach(model.data.services) { s in Button(s.name) { model.showForm(id: s.id) } }
        }.frame(width: 141).disabled(model.data.services.isEmpty)
      }.padding(.horizontal, 16).frame(height: 48).background(Color.rail)
      Rule()
      CodeEditor(text: $model.draft).padding(16)
    }.clipShape(RoundedRectangle(cornerRadius: 13)).panelSurface()
    HStack(alignment: .top, spacing: 20) {
      Text("Stop a service before editing its definition. Only save commands you trust.")
        .foregroundStyle(Color.muted).fixedSize(horizontal: false, vertical: true)
      Spacer()
      DisclosureGroup("Port 80 setup") {
        Text(
          "For port-free URLs, configure a loopback-only pf redirect from 127.0.0.1:80 to the port set by listen_port. Switchboard leaves firewall rules unchanged."
        ).foregroundStyle(Color.muted).fixedSize(horizontal: false, vertical: true)
      }.frame(maxWidth: 218, alignment: .leading)
    }.font(.system(size: 12))
      .alert("Replace external changes?", isPresented: $confirm) {
        Button("Cancel", role: .cancel) {}
        Button("Overwrite", role: .destructive) { model.run("save", "", model.draft) }
      }
  }
}

struct Radar: View {
  let model: AppViewModel
  var body: some View {
    HStack {
      Heading(title: "Port Radar")
      Spacer()
      Button {
        model.run("scan")
      } label: {
        Label("Rescan", systemImage: "arrow.clockwise")
      }.keyboardShortcut("r").buttonStyle(ActionStyle()).disabled(model.scanning)
    }
    ScrollView {
      LazyVStack(alignment: .leading, spacing: 0) {
        let configured = model.data.services.filter { $0.port != nil }
        if !configured.isEmpty {
          Text("Configured ports").captionLabel().padding(.bottom, 10)
          ForEach(configured) { s in
            VStack(alignment: .leading, spacing: 8) {
              HStack(spacing: 12) {
                PortNumber(value: s.port ?? 0)
                VStack(alignment: .leading, spacing: 4) {
                  Text(s.name).fontWeight(.medium)
                  if let owner = s.view.owner {
                    Text("PID \(String(owner.pid))  ·  \(owner.path)").font(.system(size: 12))
                      .foregroundStyle(Color.muted).truncationMode(.middle).lineLimit(1)
                      .textSelection(.enabled).help(owner.path)
                  } else {
                    Text("No visible listener").font(.system(size: 12)).foregroundStyle(Color.muted)
                  }
                }
                Spacer()
                Badge(s: s)
                Start(model: model, s: s).frame(width: 68, alignment: .trailing)
              }
              Diagnostic(model: model, s: s)
            }.padding(.vertical, 13)
            Rule()
          }
        }
        Discovery(model: model)
      }
    }.scrollBounceBehavior(.basedOnSize)
  }
}

struct PortNumber: View {
  let value: UInt16
  var body: some View {
    Text(":\(String(value))").font(.system(size: 13, weight: .medium, design: .monospaced))
      .foregroundStyle(Color.iris).frame(width: 68, height: 29).background(
        Color.iris.opacity(0.085), in: RoundedRectangle(cornerRadius: 7))
  }
}
