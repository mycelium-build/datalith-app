import SwiftUI

struct TextMatches: Equatable {
  var ranges: [NSRange] = []
  var current = 0

  init(_ query: String = "", in source: String = "", options: NSString.CompareOptions = .caseInsensitive) {
    guard !query.isEmpty else { return }
    let text = source as NSString
    var next = 0
    while next < text.length {
      let range = text.range(of: query, options: options,
        range: NSRange(location: next, length: text.length - next))
      guard range.location != NSNotFound, range.length > 0 else { break }
      ranges.append(range)
      next = NSMaxRange(range)
    }
  }

  var selected: NSRange? { ranges.indices.contains(current) ? ranges[current] : nil }

  mutating func move(_ step: Int) {
    guard !ranges.isEmpty else { return }
    current = (current + ranges.count + step) % ranges.count
  }
}

struct EditorFind: View {
  let draft: NoteDraft
  let controls: EditorControls
  @Binding var matches: TextMatches
  let close: () -> Void
  @State private var query = ""
  @State private var replacement = ""
  @FocusState private var focused: Bool
  @Environment(\.fileCommands) private var commands

  var body: some View {
    VStack(spacing: Tokens.fib8) {
      HStack(spacing: Tokens.fib8) {
        HStack(spacing: 0) {
          TextField("Find", text: $query, prompt: Text("Find").foregroundStyle(Colors.textMuted))
            .focused($focused)
            .submitLabel(.search)
            .onSubmit { move(1); focused = true }
            .padding(.leading, Tokens.fib13)
          if !query.isEmpty {
            Text(matches.ranges.isEmpty ? "0/0" : "\(matches.current + 1)/\(matches.ranges.count)")
              .textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
          }
          key(.chevronUp, "Previous Match") { move(-1) }
          key(.chevronDown, "Next Match") { move(1) }
        }.glassEffect()
        key(.close, "Close", enabled: true, action: close).buttonStyle(RoundControl(.inner))
      }
      HStack(spacing: Tokens.fib8) {
        TextField("Replace with", text: $replacement, prompt: Text("Replace with").foregroundStyle(Colors.textMuted))
          .padding(.horizontal, Tokens.fib13)
          .frame(height: Tokens.rowIos)
          .glassEffect()
        key(.replace, "Replace") { replace() }.buttonStyle(RoundControl(.inner))
        key(.replaceAll, "Replace All") { replaceAll() }.buttonStyle(RoundControl(.inner))
      }
    }
    .textStyle(.ui)
    .autocorrectionDisabled()
    .textInputAutocapitalization(.never)
    .onAppear { focused = true }
    .onChange(of: query) { update() }
    .onChange(of: draft.source) { update(from: matches.selected?.location ?? 0) }
  }

  private func key(_ icon: Icon, _ label: LocalizedStringKey, enabled: Bool? = nil,
    action: @escaping () -> Void) -> some View {
    Button(action: action) {
      PixelIcon(icon).frame(width: Tokens.rowIos, height: Tokens.rowIos)
    }
    .accessibilityLabel(label)
    .disabled(!(enabled ?? !matches.ranges.isEmpty))
  }

  private func move(_ step: Int) {
    matches.move(step)
    if let range = matches.selected { controls.highlight(range) }
  }

  private func update(from offset: Int = 0) {
    matches = TextMatches(query, in: draft.source)
    matches.current = matches.ranges.firstIndex { $0.location >= offset } ?? 0
    move(0)
  }

  private func replace() {
    guard let range = matches.selected else { return }
    controls.replaceAll([range], with: replacement)
    update(from: range.location + replacement.utf16.count)
  }

  private func replaceAll() {
    let count = matches.ranges.count
    controls.replaceAll(matches.ranges, with: replacement)
    commands?.perform(.notice(count == 1 ? "1 replacement" : "\(count) replacements"))
    update()
  }
}
