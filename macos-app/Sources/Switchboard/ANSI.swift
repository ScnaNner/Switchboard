import AppKit
import SwiftUI

enum ANSI {
  static let escape = try! NSRegularExpression(
    pattern: #"\x1b(?:\][\s\S]*?(?:\x07|\x1b\\|$)|\[[0-?]*[ -/]*[@-~]|[@-_])"#)
  static func strip(_ text: String) -> String {
    guard text.contains("\u{1b}") else { return text }
    return escape.stringByReplacingMatches(
      in: text, range: NSRange(text.startIndex..., in: text), withTemplate: "")
  }
  static let clock: DateFormatter = {
    let f = DateFormatter()
    f.dateFormat = "HH:mm:ss"
    return f
  }()
  static func rgb(_ r: Int, _ g: Int, _ b: Int) -> NSColor {
    NSColor(srgbRed: CGFloat(r) / 255, green: CGFloat(g) / 255, blue: CGFloat(b) / 255, alpha: 1)
  }
  static let palette: [NSColor] = (0..<256).map { i in
    if i < 16 {
      if i == 7 { return rgb(192, 192, 192) }
      if i == 8 { return rgb(128, 128, 128) }
      let v = i < 8 ? 160 : 255
      return rgb(i & 1 == 0 ? 0 : v, i & 2 == 0 ? 0 : v, i & 4 == 0 ? 0 : v)
    }
    if i >= 232 {
      let v = 8 + (i - 232) * 10
      return rgb(v, v, v)
    }
    let values = [0, 95, 135, 175, 215, 255]
    let n = i - 16
    return rgb(values[n / 36], values[n / 6 % 6], values[n % 6])
  }
  struct Style {
    var fg: NSColor?, bg: NSColor?
    var bold = false, dim = false, italic = false, underline = false
    mutating func apply(_ payload: String) {
      let codes = payload.components(separatedBy: ";").map { $0.isEmpty ? 0 : Int($0) ?? -1 }
      var i = 0
      while i < codes.count {
        let code = codes[i]
        i += 1
        switch code {
        case 0: self = Style()
        case 1: bold = true
        case 2: dim = true
        case 3: italic = true
        case 4: underline = true
        case 22:
          bold = false
          dim = false
        case 23: italic = false
        case 24: underline = false
        case 30...37: fg = palette[code - 30]
        case 40...47: bg = palette[code - 40]
        case 90...97: fg = palette[code - 90 + 8]
        case 100...107: bg = palette[code - 100 + 8]
        case 39: fg = nil
        case 49: bg = nil
        case 38, 48:
          guard i < codes.count else { return }
          let mode = codes[i]
          i += 1
          let size = mode == 2 ? 3 : mode == 5 ? 1 : 0
          guard size > 0, i + size <= codes.count else { return }
          let start = i
          i += size
          guard codes[start..<i].allSatisfy({ (0...255).contains($0) }) else { continue }
          let color =
            mode == 5
            ? palette[codes[start]] : rgb(codes[start], codes[start + 1], codes[start + 2])
          if code == 38 { fg = color } else { bg = color }
        default: break
        }
      }
    }
  }
  private static let lineStyle: NSParagraphStyle = {
    let paragraph = NSMutableParagraphStyle()
    paragraph.lineSpacing = 4
    return paragraph
  }()
  static func render(_ line: Line, _ stamps: Bool) -> NSAttributedString {
    let result = NSMutableAttributedString()
    var style = Style()
    func add(_ value: String, _ base: NSColor) {
      if value.isEmpty { return }
      let font = NSFont.monospacedSystemFont(ofSize: 12, weight: style.bold ? .bold : .regular)
      let color = style.fg ?? base
      var attrs: [NSAttributedString.Key: Any] = [
        .paragraphStyle: lineStyle,
        .font: style.italic
          ? NSFontManager.shared.convert(font, toHaveTrait: .italicFontMask) : font,
        .foregroundColor: style.dim ? color.withAlphaComponent(0.6) : color,
      ]
      if let bg = style.bg { attrs[.backgroundColor] = bg }
      if style.underline { attrs[.underlineStyle] = NSUnderlineStyle.single.rawValue }
      result.append(NSAttributedString(string: value, attributes: attrs))
    }
    if stamps {
      add(
        clock.string(from: Date(timeIntervalSince1970: Double(line.time) / 1000)) + "    ",
        NSColor(Color.muted))
    }
    let base: NSColor =
      switch line.stream {
      case "stderr", "proxy": .systemRed
      case "system": NSColor(Color.iris)
      default: NSColor(Color.ink)
      }
    let str = line.text as NSString
    var start = 0
    if line.text.contains("\u{1b}") {
      for match in escape.matches(in: line.text, range: NSRange(location: 0, length: str.length)) {
        add(
          str.substring(with: NSRange(location: start, length: match.range.location - start)), base)
        let seq = str.substring(with: match.range)
        if seq.hasPrefix("\u{1b}["), seq.hasSuffix("m") {
          style.apply(String(seq.dropFirst(2).dropLast()))
        }
        start = NSMaxRange(match.range)
      }
    }
    add(str.substring(from: start) + "\n", base)
    return result
  }
}
