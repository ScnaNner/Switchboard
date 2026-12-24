import SwiftUI

struct Console: NSViewRepresentable {
  let rows: [Line], timestamps: Bool
  @Binding var follow: Bool
  let key: String
  final class Cache {
    func followChange(y: CGFloat, distance: CGFloat, following: Bool) -> Bool? {
      guard !scrolling, y != lastY else { return nil }
      lastY = y
      let bottom = distance <= 24
      return bottom != following ? bottom : nil
    }
    var lastY: CGFloat = 0
    var scrolling = false
    var wasFollowing = false
    var observer: NSObjectProtocol?
    deinit { if let observer { NotificationCenter.default.removeObserver(observer) } }
    var key = ""
    var first: UInt64 = 0
    var last: UInt64 = 0
    var lengths = [Int]()
  }
  func makeCoordinator() -> Cache { Cache() }
  func makeNSView(context: Context) -> NSScrollView {
    let scroll = NSTextView.scrollableTextView()
    let text = scroll.documentView as! NSTextView
    text.isEditable = false
    text.drawsBackground = false
    text.textContainerInset = NSSize(width: 15, height: 16)
    scroll.drawsBackground = false
    scroll.hasVerticalScroller = true
    scroll.contentView.postsBoundsChangedNotifications = true
    let cache = context.coordinator
    cache.observer = NotificationCenter.default.addObserver(
      forName: NSView.boundsDidChangeNotification, object: scroll.contentView, queue: .main
    ) { [weak cache, weak scroll, binding = $follow] _ in
      guard let cache, !cache.scrolling, let scroll, let doc = scroll.documentView else { return }
      let y = scroll.contentView.bounds.origin.y
      if let next = cache.followChange(
        y: y, distance: doc.bounds.maxY - scroll.documentVisibleRect.maxY,
        following: binding.wrappedValue)
      {
        binding.wrappedValue = next
      }
    }
    return scroll
  }
  func updateNSView(_ scroll: NSScrollView, context: Context) {
    update(scroll, cache: context.coordinator)
  }
  func update(_ scroll: NSScrollView, cache c: Cache) {
    guard let text = scroll.documentView as? NSTextView, let storage = text.textStorage else {
      return
    }
    c.scrolling = true
    defer {
      c.lastY = scroll.contentView.bounds.origin.y
      c.scrolling = false
      c.wasFollowing = follow
    }
    if follow && !c.wasFollowing { text.scrollToEndOfDocument(nil) }
    let last = rows.last?.id ?? 0
    let first = rows.first?.id ?? 0
    if c.key == key && c.first == first && c.last == last && c.lengths.count == rows.count {
      return
    }
    c.first = first
    storage.beginEditing()
    let keep = c.key == key ? rows.lastIndex(where: { $0.seq == c.last }).map { $0 + 1 } ?? 0 : 0
    let remove = max(0, c.lengths.count - keep)
    if remove > 0 {
      storage.deleteCharacters(
        in: NSRange(location: 0, length: c.lengths.prefix(remove).reduce(0, +)))
      c.lengths.removeFirst(remove)
    }
    for line in rows.dropFirst(keep) {
      let run = ANSI.render(line, timestamps)
      storage.append(run)
      c.lengths.append(run.length)
    }
    storage.endEditing()
    c.last = last
    c.key = key
    if follow { text.scrollToEndOfDocument(nil) }
  }
}
extension LogLine {
  func matches(query: String, stream selected: String) -> Bool {
    (selected == "All" || stream == selected)
      && (query.isEmpty || ANSI.strip(text).localizedCaseInsensitiveContains(query))
  }
}

struct LogViewer: View {
  @Bindable var model: AppViewModel
  @State private var query = ""
  @State private var stamps = true
  @State private var follow = true
  @FocusState private var focus: Bool
  var body: some View {
    let rows = model.lines.filter { $0.matches(query: query, stream: model.stream) }
    VStack(spacing: 0) {
      HStack(spacing: 9) {
        HStack(spacing: 7) {
          Button {
            focus = true
          } label: {
            Image(systemName: "magnifyingglass").foregroundStyle(Color.muted)
          }.buttonStyle(.plain).keyboardShortcut("f")
          TextField("Filter output", text: $query).textFieldStyle(.plain).focused($focus)
          if !query.isEmpty {
            Button {
              query = ""
            } label: {
              Image(systemName: "xmark.circle.fill").foregroundStyle(Color.muted)
            }.buttonStyle(.plain)
          }
        }.padding(.horizontal, 10).frame(maxWidth: 260).frame(height: 30).background(
          Color.subtle, in: RoundedRectangle(cornerRadius: 8))
        Spacer(minLength: 0)
        Picker("Stream", selection: $model.stream) {
          Text("All streams").tag("All")
          ForEach(["stdout", "stderr", "system", "proxy"], id: \.self) { Text($0) }
        }.labelsHidden().frame(width: 115)
        Rectangle().fill(Color.keyline).frame(width: 1, height: 20)
        IconButton(symbol: "clock", title: "Timestamps", selected: stamps) { stamps.toggle() }
        IconButton(symbol: "doc.on.doc", title: "Copy filtered output") {
          let pb = NSPasteboard.general
          pb.clearContents()
          pb.setString(rows.map { ANSI.strip($0.text) }.joined(separator: "\n"), forType: .string)
        }.disabled(rows.isEmpty)
        IconButton(symbol: "trash", title: "Clear logs") { model.run("clear", model.selected) }
          .disabled(model.lines.isEmpty)
      }.padding(.horizontal, 14).frame(height: 56)
      Rule()
      ZStack {
        Console(
          rows: rows, timestamps: stamps, follow: $follow,
          key: "\(model.selected)-\(query)-\(stamps)-\(model.stream)")
        if rows.isEmpty {
          VStack(spacing: 12) {
            Image(systemName: model.lines.isEmpty ? "terminal" : "magnifyingglass").font(
              .system(size: 22))
            Text(model.lines.isEmpty ? "Waiting for output" : "No matching lines").font(
              .system(size: 14, weight: .medium))
          }.foregroundStyle(Color.muted).allowsHitTesting(false)
        }
      }
      Rule()
      HStack(spacing: 8) {
        Image(systemName: "terminal").foregroundStyle(Color.muted)
        Text("Console").fontWeight(.medium)
        Text("\(rows.count) lines").foregroundStyle(Color.muted)
        Spacer()
        Button {
          follow.toggle()
        } label: {
          HStack(spacing: 6) {
            Image(systemName: "arrow.down.to.line")
            Text(follow ? "Following" : "Resume follow")
          }
        }.buttonStyle(ActionStyle(kind: follow ? .selected : .quiet, compact: true))
      }.font(.system(size: 12)).padding(.horizontal, 15).frame(height: 43).background(Color.rail)
    }.clipShape(RoundedRectangle(cornerRadius: 13)).panelSurface()
      .onAppear {
        model.showLogs = true
        model.read()
      }.onDisappear {
        model.showLogs = false
        model.lines = []
      }
  }
}
