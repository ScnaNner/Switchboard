import SwiftUI

@main struct AppIcon {
  @MainActor static func main() throws {
    for size in [16, 32, 128, 256, 512] {
      for scale in [1, 2] {
        let width = CGFloat(size)
        let icon = Mark(size: width * 0.81)
          .shadow(color: .black.opacity(0.22), radius: width * 0.021, y: width * 0.019)
          .frame(width: width, height: width)
        let renderer = ImageRenderer(content: icon)
        renderer.scale = CGFloat(scale)
        guard let image = renderer.cgImage,
          let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
        else { throw CocoaError(.fileWriteUnknown) }
        let suffix = scale == 1 ? "" : "@2x"
        try data.write(
          to: URL(fileURLWithPath: "build/Switchboard.iconset/icon_\(size)x\(size)\(suffix).png"))
      }
    }
  }
}
