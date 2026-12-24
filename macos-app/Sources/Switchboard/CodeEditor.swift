import SwiftUI

struct CodeEditor: NSViewRepresentable {
  @Binding var text: String
  final class Coordinator: NSObject, NSTextViewDelegate {
    var binding: Binding<String>
    init(_ binding: Binding<String>) { self.binding = binding }
    func textDidChange(_ notification: Notification) {
      if let view = notification.object as? NSTextView { binding.wrappedValue = view.string }
    }
  }
  func makeCoordinator() -> Coordinator { Coordinator($text) }
  func makeNSView(context: Context) -> NSScrollView {
    let scroll = NSTextView.scrollableTextView()
    let view = scroll.documentView as! NSTextView
    scroll.drawsBackground = false
    view.drawsBackground = false
    Self.configure(view)
    view.delegate = context.coordinator
    return scroll
  }
  static func configure(_ view: NSTextView) {
    view.isRichText = false
    view.isAutomaticQuoteSubstitutionEnabled = false
    view.isAutomaticDashSubstitutionEnabled = false
    view.isAutomaticTextReplacementEnabled = false
    view.isAutomaticSpellingCorrectionEnabled = false
    view.isContinuousSpellCheckingEnabled = false
    view.isAutomaticLinkDetectionEnabled = false
    view.allowsUndo = true
    let paragraph = NSMutableParagraphStyle()
    paragraph.lineSpacing = 4
    view.defaultParagraphStyle = paragraph
    view.textColor = NSColor(Color.ink)
    view.font = .monospacedSystemFont(ofSize: 13, weight: .regular)
  }
  func updateNSView(_ scroll: NSScrollView, context: Context) {
    context.coordinator.binding = $text
    if let view = scroll.documentView as? NSTextView, view.string != text {
      view.string = text
      view.undoManager?.removeAllActions()
    }
  }
}

// The window shares its field editor, so apply literal input settings on every edit.
struct PlainTextField: NSViewRepresentable {
  @Binding var text: String

  // AppKit measures long commands as wrapped text in a narrow SwiftUI form.
  final class SingleLineField: NSTextField {
    override var intrinsicContentSize: NSSize {
      NSSize(width: NSView.noIntrinsicMetric, height: 18)
    }
  }

  final class LiteralCell: NSTextFieldCell {
    override func setUpFieldEditorAttributes(_ textObj: NSText) -> NSText {
      let editor = super.setUpFieldEditorAttributes(textObj)
      if let view = editor as? NSTextView {
        view.isAutomaticQuoteSubstitutionEnabled = false
        view.isAutomaticDashSubstitutionEnabled = false
        view.isAutomaticTextReplacementEnabled = false
        view.isAutomaticSpellingCorrectionEnabled = false
      }
      return editor
    }
  }

  final class Coordinator: NSObject, NSTextFieldDelegate {
    var binding: Binding<String>
    init(_ binding: Binding<String>) { self.binding = binding }
    func controlTextDidChange(_ notification: Notification) {
      if let field = notification.object as? NSTextField {
        binding.wrappedValue = field.stringValue
      }
    }
  }

  func makeCoordinator() -> Coordinator { Coordinator($text) }

  func makeNSView(context: Context) -> NSTextField {
    let field = SingleLineField()
    field.cell = LiteralCell(textCell: "")
    field.isEditable = true
    field.isSelectable = true
    field.isBezeled = false
    field.drawsBackground = false
    field.cell?.wraps = false
    field.usesSingleLineMode = true
    field.maximumNumberOfLines = 1
    field.lineBreakMode = .byClipping
    field.cell?.isScrollable = true
    field.font = .monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
    field.setContentHuggingPriority(.defaultLow, for: .horizontal)
    field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    field.delegate = context.coordinator
    return field
  }

  func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSTextField, context: Context) -> CGSize?
  {
    CGSize(width: proposal.width ?? 240, height: 18)
  }
  func updateNSView(_ field: NSTextField, context: Context) {
    context.coordinator.binding = $text
    if field.stringValue != text { field.stringValue = text }
  }
}
