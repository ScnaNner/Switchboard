import SwiftUI

struct Diagnostic: View {
  let model: AppViewModel, s: Service
  @State private var pending = ""
  @State private var confirming = false
  var body: some View {
    if !s.view.message.isEmpty {
      VStack(alignment: .leading, spacing: 9) {
        Label(
          s.view.message,
          systemImage: s.view.action == "occupied" ? "info.circle" : "exclamationmark.triangle.fill"
        ).font(.callout)
          .textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
        HStack {
          switch s.view.action {
          case "conflict", "occupied":
            Button("Adopt") { model.run("adopt", s.id, s.token) }
            Button(
              s.view.action == "occupied" ? "Kill & start" : "Kill & retry", role: .destructive
            ) {
              pending = s.token
              confirming = true
            }
          case "docker":
            Button("Launch Docker or OrbStack & retry") { model.run("docker", s.id, s.token) }
          case "copy": Button("Copy .env.example & retry") { model.run("copy", s.id, s.token) }
          case "unlock":
            Button("Remove stale lock & retry") {
              pending = s.token
              confirming = true
            }
          default: Button("Retry") { model.run("start", s.id) }
          }
          Button("Edit config") { model.open(.config) }
        }.buttonStyle(ActionStyle(compact: true))
      }.padding(10).frame(maxWidth: .infinity, alignment: .leading).background(
        (s.view.action == "occupied" ? Color.marine : Color.amber).opacity(0.08),
        in: RoundedRectangle(cornerRadius: 10)
      )
      .alert(
        s.view.action == "unlock" ? "Remove stale lock?" : "Terminate external process?",
        isPresented: $confirming
      ) {
        Button("Cancel", role: .cancel) {}
        Button("Confirm & retry", role: .destructive) {
          model.run(s.view.action == "unlock" ? "unlock" : "kill", s.id, pending)
        }
      } message: {
        Text(
          s.view.action == "unlock"
            ? s.view.message
            : s.view.message
              + "\nThe process will be force quit if it ignores SIGTERM for five seconds.")
      }
    }
  }
}
struct Notice: View {
  let model: AppViewModel
  var body: some View {
    let msg = [model.data.error, model.data.warning, model.notice].first { !$0.isEmpty } ?? ""
    if !msg.isEmpty {
      HStack {
        Image(systemName: "exclamationmark.circle.fill").foregroundStyle(.orange)
        Text(msg).font(.callout).lineLimit(5).textSelection(.enabled)
        Spacer()
        if !model.notice.isEmpty {
          Button {
            model.notice = ""
          } label: {
            Image(systemName: "xmark")
          }.buttonStyle(.plain)
        }
      }.padding(10).background(.orange.opacity(0.1), in: RoundedRectangle(cornerRadius: 10))
    }
  }
}
