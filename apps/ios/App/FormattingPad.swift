import SwiftUI

struct FormattingPad: View {
  let controls: EditorControls
  let wide: Bool
  @Environment(\.verticalSizeClass) private var vertical

  private var size: CGFloat { vertical == .compact ? 32 : wide ? 44 : 41 }
  private var space: CGFloat { vertical == .compact ? 5 : 13 }
  private let levels: [NoteAction] = [.plain, .h1, .h2, .h3, .h4, .h5]

  var body: some View {
    Group {
      if wide {
        HStack(spacing: Tokens.fib21) {
          VStack(spacing: space) {
            if controls.selecting { cursor(.start) } else { lines }
            selection
          }
          VStack(spacing: space) {
            if controls.selecting { clipboard }
            else { headings; styles }
          }
          VStack(spacing: space) { cursor(controls.selecting ? .end : nil); typing }
        }
      } else {
        HStack(spacing: Tokens.fib21) {
          VStack(spacing: space) { headings; styles; selection }
          VStack(spacing: space) { lineKeys; cursor(); typing }
        }
      }
    }
    .frame(maxWidth: .infinity)
    .padding(.vertical, space)
    .buttonStyle(TouchStyle())
  }

  private var headings: some View {
    let index = levels.firstIndex(where: { controls.actions.contains($0) }) ?? 0
    return Menu {
      ForEach(levels.indices, id: \.self) { i in
        Button { controls.format(levels[i]) } label: {
          if i == 0 { Text("Body") } else { Text("H\(i)") }
          if i == index { PixelIcon(.check) }
        }
      }
    } label: {
      HStack {
        if index == 0 { Text("Body") } else { Text("H\(index)") }
        PixelIcon(.chevronDown, size: Tokens.iconSm)
      }
      .frame(width: 3 * size, height: size)
      .background(Colors.surface, in: .rect(cornerRadius: Tokens.fib8))
    }
    .textStyle(.ui)
  }

  @ViewBuilder private var styles: some View {
    group {
      format(.list, "Bullets", .bullet)
      format(.listOrdered, "Numbered List", .number)
      format(.todo, "Task", .task)
    }
    group {
      format(.strikethrough, "Strikethrough", .strike)
      format(.code, "Inline Code", .inlineCode)
      format(.quote, "Quote", .quote)
    }
    group {
      format(.braces, "Code Block", .codeBlock)
      key(.table, "Insert Table") { controls.insert("\n| A | B |\n|---|---|\n|   |   |\n") }
      Menu {
        Button("Web Link") { controls.insert("[](https://)") }
        Button("Divider") { controls.insert("\n\n---\n\n") }
      } label: {
        PixelIcon(.plus).frame(width: size, height: size)
      }.accessibilityLabel("Insert")
    }
  }

  @ViewBuilder private var clipboard: some View {
    Button(action: controls.selectAll) {
      Text("Select All").textStyle(.ui)
        .frame(width: 3 * size, height: size)
        .background(Colors.surface, in: .rect(cornerRadius: Tokens.fib8))
    }
    group {
      key(.cut, "Cut", enabled: controls.hasSelection, action: controls.cut)
      key(.copy, "Copy", enabled: controls.hasSelection, action: controls.copy)
      key(.paste, "Paste", action: controls.paste)
    }
  }

  private func cursor(_ edge: EditorControls.Edge? = nil) -> some View {
    let backward = edge != .end || controls.canShrink
    let forward = edge != .start || controls.canShrink
    return VStack(spacing: 0) {
      key(.chevronUp, "Up", enabled: backward) { controls.move(.up, edge: edge) }
      HStack(spacing: size) {
        key(.chevronLeft, "Left", enabled: backward) { controls.move(.left, edge: edge) }
        key(.chevronRight, "Right", enabled: forward) { controls.move(.right, edge: edge) }
      }
      key(.chevronDown, "Down", enabled: forward) { controls.move(.down, edge: edge) }
    }
    .overlay {
      if let edge {
        Text(edge == .start ? "Start" : "End")
          .textStyle(.caption).foregroundStyle(Colors.accent)
          .lineLimit(1).minimumScaleFactor(0.6).frame(width: size)
          .accessibilityHidden(true)
      }
    }
    .accessibilityElement(children: .contain)
    .accessibilityLabel(edge == .start ? "Start" : edge == .end ? "End" : "Cursor")
  }

  private var selection: some View {
    group {
      key(.trash, "Delete Line", action: controls.deleteLine)
      key(.select, "Select", active: controls.selecting, width: 2, action: controls.toggleSelection)
    }
  }

  private var typing: some View {
    group {
      key(.backspace, "Backspace", action: controls.backspace)
      key(.enter, "Return", width: 2, action: controls.enter)
    }
  }

  private var lines: some View {
    VStack(spacing: 0) {
      up
      HStack(spacing: size) { outdent; indent }
      down
    }
  }

  private var lineKeys: some View {
    HStack(spacing: Tokens.fib8) {
      group { outdent; indent }
      group { up; down }
    }
  }

  private var up: some View { format(.arrowUpFromLine, "Move Line Up", .moveUp) }
  private var down: some View { format(.arrowDownFromLine, "Move Line Down", .moveDown) }
  private var outdent: some View {
    key(.outdent, "Outdent") { controls.indent(outdent: true) }.disabled(!controls.indentation.canOutdent)
  }
  private var indent: some View {
    key(.indent, "Indent") { controls.indent(outdent: false) }.disabled(!controls.indentation.canIndent)
  }

  private func group(@ViewBuilder keys: () -> some View) -> some View {
    HStack(spacing: 0) { keys() }
      .background(Colors.surface, in: .rect(cornerRadius: Tokens.fib8))
  }

  private func format(_ icon: Icon, _ label: LocalizedStringKey, _ action: NoteAction) -> some View {
    key(icon, label, active: controls.actions.contains(action)) { controls.format(action) }
  }

  private func key(_ icon: Icon, _ label: LocalizedStringKey, active: Bool = false,
    width: CGFloat = 1, enabled: Bool = true, action: @escaping () -> Void) -> some View {
    let repeats = icon == .chevronUp || icon == .chevronDown || icon == .chevronLeft
      || icon == .chevronRight || icon == .backspace
    return Button {
      Feedback.select()
      action()
    } label: {
      PixelIcon(icon)
        .frame(width: size * width, height: size)
        .background(active ? Colors.tintSoft : Colors.surface, in: .rect(cornerRadius: Tokens.fib8))
        .foregroundStyle(active ? Colors.accent : Colors.text)
        .contentShape(Rectangle())
    }
    .disabled(!enabled)
    .opacity(enabled ? 1 : Tokens.opacityDisabled)
    .buttonRepeatBehavior(repeats ? .enabled : .disabled)
    .accessibilityLabel(label)
    .accessibilityAddTraits(active ? .isSelected : [])
  }
}

@MainActor
struct FormattingKeyboard {
  private var shortcuts: ([UIBarButtonItemGroup], [UIBarButtonItemGroup])?
  private var keyboardHeight: CGFloat = 0

  mutating func measure(_ notification: Notification, in editor: UITextView) {
    guard editor.isFirstResponder, let window = editor.window,
      let frame = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
    let overlap = window.bounds.intersection(window.convert(frame, from: window.screen.coordinateSpace))
    if overlap.height > 100 { keyboardHeight = overlap.height }
  }

  mutating func show(_ pad: Bool, in editor: UITextView, controls: EditorControls) {
    let assistant = editor.inputAssistantItem
    if pad {
      shortcuts = (assistant.leadingBarButtonGroups, assistant.trailingBarButtonGroups)
      assistant.leadingBarButtonGroups = []
      assistant.trailingBarButtonGroups = []
    } else if let shortcuts {
      (assistant.leadingBarButtonGroups, assistant.trailingBarButtonGroups) = shortcuts
      self.shortcuts = nil
    }
    editor.autocorrectionType = pad ? .no : .default
    editor.inlinePredictionType = pad ? .no : .default
    let width = editor.window?.bounds.width ?? editor.bounds.width
    let wide = width >= 500
    // Pasting a selected fragment back inside a word must not insert spaces.
    editor.smartInsertDeleteType = pad && wide ? .no : .default
    editor.inputView = pad ? input(width: width, wide: wide, controls: controls) : nil
  }

  private func input(width: CGFloat, wide: Bool, controls: EditorControls) -> UIView {
    let content = UIHostingConfiguration {
      FormattingPad(controls: controls, wide: wide)
    }.margins(.all, 0).makeContentView()
    let height = keyboardHeight
    let frame = CGRect(x: 0, y: 0, width: width, height: height > 100 ? height : 300)
    let input = UIInputView(frame: frame, inputViewStyle: .keyboard)
    content.translatesAutoresizingMaskIntoConstraints = false
    input.addSubview(content)
    NSLayoutConstraint.activate([
      content.leadingAnchor.constraint(equalTo: input.leadingAnchor),
      content.trailingAnchor.constraint(equalTo: input.trailingAnchor),
      content.topAnchor.constraint(equalTo: input.topAnchor),
      content.bottomAnchor.constraint(equalTo: input.safeAreaLayoutGuide.bottomAnchor)
    ])
    return input
  }
}
