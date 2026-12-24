import AppKit
import SwiftUI
import XCTest

@testable import Switchboard

final class NativeTests: XCTestCase {
  func testConsoleSearchUsesVisibleText() {
    let line = LogLine(
      seq: 1, time: 0, stream: "stderr", text: "Could \u{1b}[31mnot\u{1b}[0m connect")
    XCTAssertFalse(line.matches(query: "31m", stream: "All"))
    XCTAssertTrue(line.matches(query: "could NOT connect", stream: "stderr"))
    XCTAssertFalse(line.matches(query: "not", stream: "stdout"))
    XCTAssertTrue(
      LogLine(seq: 2, time: 1, stream: "stdout", text: "31m").matches(query: "31m", stream: "All"))
  }

  @MainActor func testLiteralCommandAndPattern() async throws {
    _ = NSApplication.shared
    let editor = NSTextView()
    editor.isFieldEditor = true
    let cell = PlainTextField.LiteralCell(textCell: "")
    for literal in [#"echo "hello" --flag"#, #"^"ready"--\d+$"#] {
      editor.isAutomaticQuoteSubstitutionEnabled = true
      editor.isAutomaticDashSubstitutionEnabled = true
      let field = try XCTUnwrap(cell.setUpFieldEditorAttributes(editor) as? NSTextView)
      XCTAssertFalse(field.isAutomaticQuoteSubstitutionEnabled)
      XCTAssertFalse(field.isAutomaticDashSubstitutionEnabled)
      field.string = ""
      for char in literal {
        field.insertText(
          String(char), replacementRange: NSRange(location: field.string.utf16.count, length: 0))
      }
      XCTAssertEqual(field.string, literal)
    }
  }

  func testBurst() {
    var lines = [LogLine(seq: 1, time: 0, stream: "stdout", text: "before")]
    let batch = (502...1001).map {
      LogLine(seq: UInt64($0), time: 1, stream: "stdout", text: "after")
    }
    lines.appendBatch(batch)
    XCTAssertEqual(lines.first?.text, "before")
    XCTAssertEqual(lines[1].seq, 501)
    XCTAssertTrue(lines[1].text.contains("skipped 500 lines"))
    XCTAssertEqual(lines.last?.seq, 1001)
    lines.appendBatch([
      LogLine(seq: 1002, time: 2, stream: "stderr", text: String(repeating: "a", count: 512 * 1024))
    ])
    XCTAssertEqual(lines.count, 1)
  }
  @MainActor func testEditor() async {
    _ = NSApplication.shared
    let view = NSTextView()
    CodeEditor.configure(view)
    XCTAssertFalse(view.isAutomaticQuoteSubstitutionEnabled)
    XCTAssertFalse(view.isAutomaticDashSubstitutionEnabled)
    XCTAssertFalse(view.isAutomaticTextReplacementEnabled)
    XCTAssertFalse(view.isAutomaticSpellingCorrectionEnabled)
    XCTAssertFalse(view.isRichText)
    XCTAssertTrue(view.allowsUndo)
    let toml = "command = \"npm run dev -- --port 1234\""
    view.insertText(toml, replacementRange: NSRange(location: 0, length: 0))
    XCTAssertEqual(view.string, toml)
  }
  @MainActor func testColorsAndCopy() async throws {
    let raw = "\u{1b}]0;Title\u{7}\u{1b}[2K\u{1b}[38;5;196;48;2;1;2;3;4mRED\u{1b}[0m plain"
    XCTAssertEqual(ANSI.strip(raw), "RED plain")
    let rendered = ANSI.render(LogLine(seq: 1, time: 0, stream: "stdout", text: raw), false)
    XCTAssertEqual(rendered.string, "RED plain\n")
    let fg = try XCTUnwrap(
      rendered.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? NSColor)
    let bg = try XCTUnwrap(
      rendered.attribute(.backgroundColor, at: 0, effectiveRange: nil) as? NSColor)
    XCTAssertEqual(fg.redComponent, 1, accuracy: 0.001)
    XCTAssertEqual(fg.greenComponent, 0, accuracy: 0.001)
    XCTAssertEqual(bg.blueComponent, 3 / 255.0, accuracy: 0.001)
    XCTAssertNotNil(rendered.attribute(.underlineStyle, at: 1, effectiveRange: nil))
    XCTAssertNil(rendered.attribute(.backgroundColor, at: 5, effectiveRange: nil))
  }
  @MainActor func testFollow() async {
    let cache = Console.Cache()
    cache.lastY = 100
    XCTAssertEqual(cache.followChange(y: 40, distance: 60, following: true), false)
    XCTAssertEqual(cache.followChange(y: 76, distance: 24, following: false), true)
    cache.scrolling = true
    XCTAssertNil(cache.followChange(y: 0, distance: 100, following: true))
  }

  @MainActor func testFilteredPrefixEviction() async {
    let scroll = NSTextView.scrollableTextView()
    let cache = Console.Cache()
    let lines = (1...3).map {
      LogLine(seq: UInt64($0), time: 1, stream: "stdout", text: String($0))
    }
    for rows in [lines, Array(lines.dropFirst())] {
      Console(rows: rows, timestamps: false, follow: .constant(false), key: "filter").update(
        scroll, cache: cache)
    }
    XCTAssertEqual((scroll.documentView as? NSTextView)?.string, "2\n3\n")
    XCTAssertEqual(cache.lengths.count, 2)
  }
  @MainActor func testTypedBridgeAndImport() async throws {
    let temp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: temp, withIntermediateDirectories: true)
    let file = temp.appendingPathComponent("config.toml")
    try "version=1\n[proxy]\nenabled=false\n".write(to: file, atomically: true, encoding: .utf8)
    setenv("SWITCHBOARD_CONFIG", file.path, 1)
    defer {
      unsetenv("SWITCHBOARD_CONFIG")
      try? FileManager.default.removeItem(at: temp)
    }
    let model = AppViewModel()
    let sample = DiscoveredListener(
      port: 9000, owner: OwnerSnapshot(pid: 123, path: "/tmp/my server", born: 1234), managed: false
    )
    model.showForm(listener: sample)
    let edit = try XCTUnwrap(model.editing)
    let form = ServiceEditor(model: model, edit: edit)
    let view = NSHostingView(rootView: form)
    XCTAssertGreaterThan(view.fittingSize.width, 300)
    XCTAssertEqual(edit.listener?.port, 9000)
    let api = model.engine
    let raw = api.example().replacingOccurrences(of: "enabled = true", with: "enabled = false")
    XCTAssertEqual(api.command(action: "save", id: "", value: raw), "")
    XCTAssertEqual(api.snapshot().services.first?.view.state, .stopped)
    XCTAssertEqual(api.command(action: "start", id: "worker", value: ""), "")
    XCTAssertTrue(api.logs(id: "worker", after: 0).contains { $0.text == "Worker online" })
    XCTAssertEqual(api.command(action: "quit", id: "", value: ""), "")
  }
}
