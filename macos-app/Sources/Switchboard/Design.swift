import SwiftUI

extension Color {
  static func adaptive(_ light: Int, _ dark: Int) -> Color {
    Color(
      nsColor: NSColor(name: nil) { appearance in
        let rgb = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light
        return NSColor(
          srgbRed: CGFloat(rgb >> 16 & 255) / 255, green: CGFloat(rgb >> 8 & 255) / 255,
          blue: CGFloat(rgb & 255) / 255, alpha: 1)
      })
  }
  static let paper = adaptive(0xFCFCFE, 0x1C1C22)
  static let rail = adaptive(0xF3F3F8, 0x16161C)
  static let surface = adaptive(0xFFFFFF, 0x24242C)
  static let subtle = adaptive(0xF3F4F8, 0x2B2B35)
  static let ink = adaptive(0x222232, 0xECECF3)
  static let muted = adaptive(0x646679, 0xADAEBF)
  static let keyline = adaptive(0xE3E4ED, 0x373741)
  static let iris = adaptive(0x5D4AC6, 0xB6AAFF)
  static let selectedRow = adaptive(0xE6E3FA, 0x323049)
  static let healthy = adaptive(0x177956, 0x72D8AE)
  static let danger = adaptive(0xB03946, 0xFF929A)
  static let amber = adaptive(0x9F570C, 0xF1BC7F)
  static let marine = adaptive(0x3268A6, 0x8DC3FB)
}

extension View {
  func panelSurface(radius: CGFloat = 13) -> some View {
    self.background(Color.surface, in: RoundedRectangle(cornerRadius: radius, style: .continuous))
      .overlay(
        RoundedRectangle(cornerRadius: radius, style: .continuous).strokeBorder(Color.keyline))
  }
  func captionLabel() -> some View {
    self.font(.system(size: 11, weight: .semibold)).tracking(0.75).textCase(.uppercase)
      .foregroundStyle(Color.muted)
  }
}

struct Rule: View {
  var body: some View { Rectangle().fill(Color.keyline).frame(height: 1) }
}

struct ActionStyle: ButtonStyle {
  enum Kind { case primary, standard, quiet, selected, destructive }
  var kind: Kind = .standard
  var compact = false
  @Environment(\.isEnabled) private var enabled
  @State private var hover = false
  func makeBody(configuration: Configuration) -> some View {
    let color: Color =
      switch kind {
      case .primary: .white
      case .standard: .ink
      case .selected: .iris
      case .quiet: hover ? .ink : .muted
      case .destructive: .danger
      }
    let background: Color =
      switch kind {
      case .primary: Color(rgb: hover ? 0x5846BF : 0x6955CF)
      case .standard: hover ? .subtle : .surface
      case .selected: .selectedRow
      case .quiet, .destructive: hover ? Color.muted.opacity(0.1) : .clear
      }
    let shape = RoundedRectangle(cornerRadius: compact ? 7 : 9, style: .continuous)
    return configuration.label.font(.system(size: compact ? 12 : 13, weight: .medium)).lineLimit(1)
      .foregroundStyle(color).padding(.horizontal, compact ? 8 : 12)
      .frame(minWidth: compact ? 27 : 33, minHeight: compact ? 27 : 33)
      .background(background, in: shape)
      .overlay(shape.strokeBorder(kind == .standard ? Color.keyline : .clear))
      .contentShape(shape).opacity(!enabled ? 0.45 : configuration.isPressed ? 0.68 : 1)
      .onHover { hover = $0 }
  }
}

struct IconButton: View {
  let symbol: String, title: String
  var selected = false
  let action: () -> Void
  var body: some View {
    Button(action: action) { Image(systemName: symbol).font(.system(size: 13, weight: .medium)) }
      .buttonStyle(ActionStyle(kind: selected ? .selected : .quiet, compact: true)).help(title)
      .accessibilityLabel(title)
  }
}

struct Brand: View {
  var body: some View {
    HStack(spacing: 10) {
      Mark(size: 30)
      Text("Switchboard").font(.system(size: 17, weight: .semibold)).tracking(-0.45)
    }
  }
}

struct ServiceGlyph: View {
  let s: Service
  var size: CGFloat = 34
  var identity: (String, Color) {
    let key = (s.id + " " + s.name).lowercased()
    if key.contains("redis") || key.contains("cache") { return ("square.3.layers.3d", .danger) }
    if ["sql", "postgres", "mongo", "database", "db"].contains(where: key.contains) {
      return ("cylinder.split.1x2", .marine)
    }
    if key.contains("worker") || key.contains("queue") { return ("gearshape.2", .amber) }
    if key.contains("api") || key.contains("backend") {
      return ("chevron.left.forwardslash.chevron.right", .iris)
    }
    if s.route != nil || key.contains("web") { return ("globe", .healthy) }
    return ("terminal", .iris)
  }
  var body: some View {
    let (symbol, tint) = identity
    Image(systemName: symbol).font(.system(size: size * 0.46, weight: .medium))
      .foregroundStyle(tint).frame(width: size, height: size)
      .background(
        tint.opacity(0.1), in: RoundedRectangle(cornerRadius: size * 0.27, style: .continuous))
  }
}
