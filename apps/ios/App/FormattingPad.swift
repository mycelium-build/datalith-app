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
          VStack(spacing: space) { lines; selection }
          VStack(spacing: space) { headings; styles }
          VStack(spacing: space) { cursor; typing }
        }
      } else {
        HStack(spacing: Tokens.fib21) {
          VStack(spacing: space) { headings; styles; selection }
          VStack(spacing: space) { lineKeys; cursor; typing }
        }
      }
    }
    .frame(maxWidth: .infinity)
    .padding(.vertical, space)
    .buttonStyle(.plain)
    .background {
      UnevenRoundedRectangle(topLeadingRadius: 24, topTrailingRadius: 24)
        .fill(Color(uiColor: .systemGray4))
        .ignoresSafeArea(.container, edges: [.horizontal, .bottom])
    }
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

  private var cursor: some View {
    VStack(spacing: 0) {
      key(.chevronUp, "Up") { controls.move(.up) }
      HStack(spacing: size) {
        key(.chevronLeft, "Left") { controls.move(.left) }
        key(.chevronRight, "Right") { controls.move(.right) }
      }
      key(.chevronDown, "Down") { controls.move(.down) }
    }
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
    width: CGFloat = 1, action: @escaping () -> Void) -> some View {
    Button(action: action) {
      PixelIcon(icon)
        .frame(width: size * width, height: size)
        .background(active ? Colors.tintSoft : Colors.surface, in: .rect(cornerRadius: Tokens.fib8))
        .foregroundStyle(active ? Colors.accent : Colors.text)
        .contentShape(Rectangle())
    }
    .accessibilityLabel(label)
    .accessibilityAddTraits(active ? .isSelected : [])
  }
}
