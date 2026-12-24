import SwiftUI

extension Color {
  init(rgb: Int) {
    self.init(
      .sRGB, red: Double(rgb >> 16 & 255) / 255, green: Double(rgb >> 8 & 255) / 255,
      blue: Double(rgb & 255) / 255, opacity: 1)
  }
}

struct Mark: View {
  var size: CGFloat = 34
  var body: some View {
    let shape = RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
    ZStack {
      shape.fill(
        LinearGradient(
          colors: [Color(rgb: 0xA193FF), Color(rgb: 0x7358D7), Color(rgb: 0x483190)],
          startPoint: .topLeading, endPoint: .bottomTrailing))
      shape.strokeBorder(.white.opacity(0.32), lineWidth: size * 0.024)
      VStack(spacing: size * 0.094) {
        ForEach(0..<2, id: \.self) { row in
          Capsule().fill(.white.opacity(row == 0 ? 0.95 : 0.45))
            .frame(width: size * 0.62, height: size * 0.195)
            .overlay(alignment: row == 0 ? .trailing : .leading) {
              Circle().fill(row == 0 ? Color(rgb: 0x745BD1) : .white).frame(width: size * 0.14)
                .padding(size * 0.028)
            }
        }
      }.rotationEffect(.degrees(-12))
    }.frame(width: size, height: size)
  }
}
