import SwiftUI

/// A still landscape for the workspace header. All coordinates scale with the banner.
struct Horizon: View {
  var body: some View {
    Canvas { ctx, size in
      let w = size.width
      let h = size.height
      let rect = CGRect(origin: .zero, size: size)
      func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: w * x, y: h * y) }
      let sun = pt(0.762, 0.475)
      ctx.fill(
        Path(rect),
        with: .linearGradient(
          Gradient(colors: [Color(rgb: 0x6460B7), Color(rgb: 0xC7A6E9), Color(rgb: 0xFFE0B0)]),
          startPoint: pt(0.6, 0), endPoint: pt(0.62, 0.82)))
      ctx.fill(
        Path(rect),
        with: .radialGradient(
          Gradient(colors: [Color(rgb: 0xFFDBA2), Color(rgb: 0xFCB8A3).opacity(0.75), .clear]),
          center: sun, startRadius: 0, endRadius: h * 1.24))
      func random(_ index: Int) -> CGFloat {
        let raw = sin(Double(index) * 76.321 + 38.233) * 43758.54
        return CGFloat(raw - floor(raw))
      }
      for i in 0..<54 {
        let radius = 0.35 + random(i + 180) * 0.75
        let center = pt(random(i), random(i + 90) * 0.44)
        ctx.fill(
          Path(ellipseIn: CGRect(x: center.x, y: center.y, width: radius * 2, height: radius * 2)),
          with: .color(.white.opacity(0.3 + random(i + 60) * 0.58)))
      }
      let radius = min(h * 0.18, w * 0.065)
      ctx.fill(
        Path(
          ellipseIn: CGRect(
            x: sun.x - radius, y: sun.y - radius, width: radius * 2, height: radius * 2)),
        with: .color(Color(rgb: 0xFFF3D5)))
      for (x, y, length) in [
        (0.68, 0.48, 0.094), (0.73, 0.51, 0.105), (0.81, 0.435, 0.082), (0.56, 0.39, 0.055),
        (0.885, 0.29, 0.057),
      ] {
        var cloud = Path()
        cloud.move(to: pt(x, y))
        cloud.addQuadCurve(to: pt(x + length, y), control: pt(x + length * 0.58, y - 0.028))
        ctx.fill(cloud, with: .color(.white.opacity(0.4)))
      }
      // Irregular ridgelines and clustered fir silhouettes are combined into a few paths.
      func ridge(_ profile: [CGFloat], _ top: Int, _ base: Int, trees: CGFloat = 0) {
        let last = profile.count - 1
        func elevation(_ x: CGFloat) -> CGFloat {
          let f = x * CGFloat(last)
          let i = min(last - 1, Int(f))
          return profile[i] + (profile[i + 1] - profile[i]) * (f - CGFloat(i)) + 0.009
            * sin(x * 133) + 0.005 * sin(x * 272)
        }
        var mountain = Path()
        mountain.move(to: pt(0, 1))
        for i in 0...260 {
          let x = CGFloat(i) / 260
          mountain.addLine(to: pt(x, elevation(x) + random(i + last) * 0.012))
        }
        mountain.addLine(to: pt(1, 1))
        mountain.closeSubpath()
        let fill = GraphicsContext.Shading.linearGradient(
          Gradient(colors: [Color(rgb: top), Color(rgb: base)]), startPoint: pt(0, 0.32),
          endPoint: pt(0, 1))
        ctx.fill(mountain, with: fill)
        if trees > 0 {
          var forest = Path()
          for i in 0...200 {
            let x = CGFloat(i) / 200
            let y = elevation(x)
            let t =
              trees * (0.16 + 0.84 * random(i + last))
              * (0.22 + min(1, pow(abs(x - 0.72) * 3.4, 2)))
            let point = pt(x, y + 0.035)
            let height = h * t
            for level in 0..<3 {
              let d = CGFloat(level)
              let spread = height * (0.12 + d * 0.041)
              let peak = point.y - height * (1 - d * 0.29)
              forest.move(to: CGPoint(x: point.x, y: peak))
              forest.addLine(to: CGPoint(x: point.x - spread, y: peak + height * 0.45))
              forest.addLine(to: CGPoint(x: point.x + spread, y: peak + height * 0.45))
              forest.closeSubpath()
            }
          }
          ctx.fill(forest, with: fill)
        }
      }
      ridge(
        [
          0.44, 0.38, 0.32, 0.52, 0.37, 0.45, 0.46, 0.58, 0.44, 0.51, 0.3, 0.47, 0.57, 0.63, 0.54,
          0.47, 0.57, 0.33, 0.48,
        ], 0xA48ACB, 0xE1B1C4)
      ridge(
        [
          0.42, 0.47, 0.45, 0.62, 0.49, 0.35, 0.46, 0.57, 0.45, 0.52, 0.63, 0.72, 0.65, 0.56, 0.31,
          0.42,
        ], 0x7667B3, 0xC49DC6)
      ridge(
        [0.62, 0.32, 0.46, 0.6, 0.51, 0.64, 0.6, 0.77, 0.82, 0.66, 0.52, 0.45], 0x504D99, 0x957AC0)
      ridge(
        [0.48, 0.61, 0.43, 0.57, 0.73, 0.63, 0.71, 0.79, 0.87, 0.94, 0.8, 0.72, 0.6], 0x3D397D,
        0x605799, trees: 0.105)
      ridge(
        [0.76, 0.65, 0.76, 0.7, 0.78, 0.81, 0.88, 0.93, 1.04, 0.98, 0.89, 0.8], 0x22224F, 0x393466,
        trees: 0.28)
      ctx.fill(
        Path(rect),
        with: .linearGradient(
          Gradient(stops: [
            .init(color: Color(rgb: 0x282645), location: 0),
            .init(color: Color(rgb: 0x35305E).opacity(0.94), location: 0.28),
            .init(color: Color(rgb: 0x463A79).opacity(0.57), location: 0.49),
            .init(color: .clear, location: 0.7),
          ]), startPoint: .zero, endPoint: pt(1, 0)))
    }.accessibilityHidden(true)
  }
}

struct WorkspaceHeader: View {
  let snapshot: EngineSnapshot
  var compact = false
  var body: some View {
    let count = snapshot.services.count
    let running = snapshot.running
    let failures = snapshot.services.filter { $0.view.state == .failed }.count
    VStack(alignment: .leading, spacing: compact ? 6 : 10) {
      if count == 0 {
        Text("Welcome to\nSwitchboard").font(.system(size: compact ? 23 : 35, weight: .semibold))
          .tracking(-0.9)
      } else {
        Text("Services running").font(.system(size: compact ? 12 : 14, weight: .medium))
          .foregroundStyle(.white.opacity(0.86))
        HStack(alignment: .firstTextBaseline, spacing: 9) {
          Text("\(running)").font(.system(size: compact ? 28 : 44, weight: .medium)).tracking(-1)
          Text("/  \(count)").font(.system(size: compact ? 18 : 24, weight: .regular))
            .foregroundStyle(.white.opacity(0.7))
        }.monospacedDigit()
        if !compact {
          let busy = snapshot.services.filter { $0.busy }.count
          let stopped = max(0, count - running - failures - busy)
          HStack(spacing: 14) {
            if running == count { Label("All services running", systemImage: "checkmark.circle") }
            if stopped > 0 { Text("\(stopped) stopped") }
            if busy > 0 { Text("\(busy) in progress") }
            if failures > 0 { Label("\(failures) failed", systemImage: "exclamationmark.circle") }
          }.font(.system(size: 13, weight: .medium)).foregroundStyle(.white.opacity(0.9))
        }
      }
    }.foregroundStyle(.white).padding(.horizontal, compact ? 18 : 27)
      .frame(maxWidth: .infinity, alignment: .leading).frame(
        height: compact ? 92 : count == 0 ? 184 : 158
      )
      .background(Horizon()).clipShape(
        RoundedRectangle(cornerRadius: compact ? 13 : 17, style: .continuous))
  }
}
