import SwiftUI

struct Dot: View {
  let s: Service
  var body: some View {
    Circle().fill(s.tint.opacity(s.view.state == .stopped ? 0.55 : 1)).frame(width: 7, height: 7)
      .accessibilityLabel(s.view.status)
  }
}
struct Badge: View {
  let s: Service
  var body: some View {
    HStack(spacing: 6) {
      Dot(s: s)
      Text(s.view.action == "occupied" ? "Port in use" : s.view.status).font(
        .system(size: 12, weight: .medium)
      ).lineLimit(1)
    }.foregroundStyle(s.tint).fixedSize()
  }
}

struct Start: View {
  let model: AppViewModel, s: Service
  var expanded = false
  @State private var pending: Service?
  @State private var confirming = false
  var body: some View {
    let active = s.active || s.busy
    let name = active ? "Stop" : "Start"
    HStack(spacing: 5) {
      if s.view.state == .ready {
        IconButton(symbol: "arrow.clockwise", title: "Restart \(s.name)") {
          model.run("restart", s.id)
        }
      }
      if s.view.state == .adopted {
        IconButton(symbol: "minus", title: "Detach from \(s.name) and leave it running") {
          model.run("stop", s.id)
        }
      }
      Button {
        if s.view.state == .adopted {
          pending = s
          confirming = true
        } else {
          model.run(active ? "stop" : "start", s.id)
        }
      } label: {
        HStack(spacing: 7) {
          Image(systemName: active ? "stop.fill" : "play.fill")
            .font(.system(size: 10, weight: .semibold))
          if expanded { Text(name) }
        }
      }.buttonStyle(
        ActionStyle(kind: active ? .standard : expanded ? .primary : .selected, compact: !expanded)
      )
      .disabled(s.view.state == .stopping).help("\(name) \(s.name)").accessibilityLabel(
        "\(name) \(s.name)")
    }.disabled(model.quitting)
      .alert("Stop \(pending?.name ?? "service")?", isPresented: $confirming, presenting: pending) {
        target in
        Button("Stop", role: .destructive) { model.run("stopAdopted", target.id, target.token) }
        Button("Cancel", role: .cancel) {}
      } message: { target in
        let pg = target.view.owner?.path.hasSuffix("/postgres") == true
        Text(
          "Stopping PID \(target.view.pid) disconnects clients. "
            + (pg
              ? "If Homebrew manages this server, stopping it also disables startup at login. "
              : "") + "Use Detach to leave it running.")
      }
  }
}

struct RouteLink: View {
  let model: AppViewModel, s: Service
  var compact = false
  var body: some View {
    if let r = s.route, model.data.proxy.enabled {
      let address = "\(r.subdomain).localhost:\(model.data.proxy.listenPort)"
      if let url = URL(string: "http://" + address) {
        Link(destination: url) {
          HStack(spacing: 4) {
            Text(address).lineLimit(1).truncationMode(.middle)
            Image(systemName: "arrow.up.right").font(.system(size: 9, weight: .semibold))
          }.font(.system(size: compact ? 11 : 12)).foregroundStyle(Color.iris)
        }.help(r.wakeOnRequest ? "Open and wake dependencies" : "Open route")
      }
    } else if let port = s.port {
      Text(":\(String(port))").font(.system(size: 12, design: .monospaced)).foregroundStyle(
        Color.muted)
    }
  }
}

struct Spark: View {
  let values: [UInt64]
  var body: some View {
    Canvas { ctx, size in
      let peak = CGFloat(max(values.max() ?? 1, 1))
      var line = Path()
      line.move(to: CGPoint(x: 0, y: size.height - 1))
      for (i, v) in values.enumerated() {
        line.addLine(
          to: CGPoint(
            x: CGFloat(60 - values.count + i) * size.width / 59,
            y: size.height - 1 - CGFloat(v) / peak * (size.height - 3)))
      }
      if values.isEmpty { line.addLine(to: CGPoint(x: size.width, y: size.height - 1)) }
      ctx.stroke(line, with: .color(.iris), style: StrokeStyle(lineWidth: 1.5, lineJoin: .round))
      line.addLine(to: CGPoint(x: size.width, y: size.height))
      line.addLine(to: CGPoint(x: 0, y: size.height))
      ctx.fill(
        line,
        with: .linearGradient(
          Gradient(colors: [.iris.opacity(0.26), .clear]), startPoint: .zero,
          endPoint: CGPoint(x: 0, y: size.height)))
    }.accessibilityHidden(true)
  }
}

struct Errors: View {
  let model: AppViewModel, s: Service
  var body: some View {
    Button("\(s.traffic.errors) 5xx") {
      model.open(.logs, s.id)
      model.stream = "proxy"
    }.font(.system(size: 12, weight: .semibold)).buttonStyle(.plain).foregroundStyle(Color.danger)
      .help("Show server errors")
  }
}

struct Pulse: View {
  let model: AppViewModel, s: Service
  func stat(_ title: String, _ value: String) -> some View {
    VStack(alignment: .leading, spacing: 5) {
      Text(title).font(.system(size: 12)).foregroundStyle(Color.muted)
      Text(value).font(.system(size: 18, weight: .medium)).monospacedDigit()
    }.fixedSize()
  }
  var body: some View {
    let t = s.traffic
    HStack(spacing: 22) {
      stat("Requests", "\(t.rate) /s")
      Spark(values: t.samples).frame(maxWidth: .infinity).frame(height: 39)
      stat("p95 latency", "\(t.p95) ms")
      stat("WebSockets", String(t.ws))
      Button {
        model.open(.logs, s.id)
        model.stream = "proxy"
      } label: {
        stat("5xx errors", String(t.errors)).foregroundStyle(t.errors > 0 ? Color.danger : .ink)
      }.buttonStyle(.plain).help("Show proxy logs")
    }.padding(.horizontal, 20).padding(.vertical, 16).panelSurface()
  }
}

struct StackSection: View {
  let model: AppViewModel, g: Stack
  var compact = false
  var body: some View {
    let rows = model.data.services.filter { $0.group == g.id }
    let active = rows.contains { $0.active || $0.busy }
    VStack(alignment: .leading, spacing: compact ? 3 : 10) {
      HStack(spacing: 8) {
        if !compact { Image(systemName: "square.stack.3d.up").foregroundStyle(Color.muted) }
        Text(g.name).font(.system(size: compact ? 13 : 16, weight: .semibold)).lineLimit(1)
        Spacer()
        Button {
          model.run(active ? "stopGroup" : "startGroup", g.id)
        } label: {
          HStack(spacing: 6) {
            Image(systemName: active ? "stop.fill" : "play.fill").font(.system(size: 9))
            Text(active ? "Stop stack" : "Start stack")
          }
        }.buttonStyle(ActionStyle(kind: compact ? .quiet : .standard, compact: true))
          .disabled(rows.isEmpty || model.quitting || rows.contains { $0.view.state == .stopping })
      }
      VStack(spacing: 0) {
        if rows.isEmpty {
          Text("No services in this stack").foregroundStyle(Color.muted).padding(16).frame(
            maxWidth: .infinity, alignment: .leading)
        }
        ForEach(rows) { s in
          if s.id != rows.first?.id { Rule().padding(.leading, compact ? 0 : 16) }
          ServiceRow(model: model, s: s, compact: compact)
        }
      }.background { if !compact { Color.clear.panelSurface() } }
    }
  }
}

struct ServiceRow: View {
  let model: AppViewModel, s: Service
  let compact: Bool
  @State private var hovered = false
  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack(spacing: compact ? 8 : 14) {
        Button {
          model.open(.logs, s.id)
        } label: {
          HStack(spacing: compact ? 10 : 12) {
            ServiceGlyph(s: s, size: compact ? 28 : 34)
            VStack(alignment: .leading, spacing: 3) {
              Text(s.name).font(.system(size: compact ? 13 : 14, weight: .medium)).lineLimit(1)
              if !compact && s.view.pid > 0 {
                Text("PID \(String(s.view.pid))").font(.system(size: 11, design: .monospaced))
                  .foregroundStyle(Color.muted)
              }
            }
            Spacer(minLength: 0)
          }.contentShape(Rectangle())
        }.buttonStyle(.plain).help("Open \(s.name) console")
        if !compact {
          HStack(spacing: 6) {
            RouteLink(model: model, s: s)
            if s.traffic.errors > 0 { Errors(model: model, s: s) }
          }.frame(maxWidth: 200, alignment: .leading)
          Badge(s: s).frame(width: 92, alignment: .leading)
        } else {
          Badge(s: s)
        }
        Start(model: model, s: s).frame(width: compact ? 62 : 70, alignment: .trailing)
      }
      if compact && s.route != nil && model.data.proxy.enabled {
        HStack {
          RouteLink(model: model, s: s, compact: true)
          Spacer(minLength: 3)
          if s.traffic.errors > 0 {
            Errors(model: model, s: s)
          } else if s.traffic.rate > 0 {
            Spark(values: s.traffic.samples).frame(width: 46, height: 15)
            Text("\(s.traffic.rate)/s · \(s.traffic.p95) ms").font(.caption).foregroundStyle(
              Color.muted)
          }
        }.padding(.leading, 38)
      }
      Diagnostic(model: model, s: s)
    }.padding(.horizontal, compact ? 0 : 16).padding(.vertical, compact ? 9 : 13)
      .background(
        hovered && !compact ? Color.muted.opacity(0.045) : .clear,
        in: RoundedRectangle(cornerRadius: 12)
      )
      .onHover { hovered = $0 }
      .contextMenu {
        Button("Open Console") { model.open(.logs, s.id) }
        Button("Edit Service…") {
          model.open(.config)
          model.showForm(id: s.id)
        }
      }
  }
}

struct Popover: View {
  let model: AppViewModel
  var body: some View {
    VStack(spacing: 0) {
      HStack {
        Brand()
        Spacer()
        IconButton(symbol: "gearshape", title: "Configuration") { model.open(.config) }
      }.padding(.horizontal, 18).padding(.vertical, 15)
      VStack(spacing: 12) {
        WorkspaceHeader(snapshot: model.data, compact: true)
        Notice(model: model)
        if model.data.services.isEmpty {
          Button {
            model.open()
          } label: {
            Text("Set up your workspace").frame(maxWidth: .infinity)
          }.buttonStyle(ActionStyle(kind: .primary))
        } else {
          ScrollView {
            VStack(spacing: 16) {
              ForEach(model.data.groups) { g in StackSection(model: model, g: g, compact: true) }
            }
          }.scrollBounceBehavior(.basedOnSize).frame(maxHeight: 394).fixedSize(
            horizontal: false, vertical: true)
        }
      }.padding(.horizontal, 18).padding(.bottom, 14)
      Rule()
      HStack {
        Button {
          model.open()
        } label: {
          Label("Open dashboard", systemImage: "rectangle.split.2x1")
        }.keyboardShortcut("d")
        Spacer()
        Button("Quit") { NSApp.terminate(nil) }.keyboardShortcut("q")
      }.buttonStyle(ActionStyle(kind: .quiet, compact: true)).padding(.horizontal, 10).padding(
        .vertical, 9
      ).background(Color.rail)
    }.frame(width: 388).foregroundStyle(Color.ink).tint(.iris).background(Color.paper)
  }
}
