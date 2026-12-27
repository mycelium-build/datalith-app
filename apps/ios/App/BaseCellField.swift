import SwiftUI

struct BaseCellField: View {
  let data: BaseSnapshot
  let key: BaseSelection
  let vault: MobileVault
  let cancel: () -> Void
  let save: (BaseChange) -> Void
  @State private var expected: String?
  @State private var text = ""
  @State private var failure: String?
  @FocusState private var focused: Bool
  @State private var selection: TextSelection?

  private var label: String {
    let name = (key.row.path as NSString).lastPathComponent
    return (name as NSString).deletingPathExtension + " · " + data.info.columns[key.column].label
  }

  private var issue: String? {
    failure ?? data.request.cellError(row: key.row.index, column: UInt32(key.column), text: text)
  }

  var body: some View {
    VStack(alignment: .leading, spacing: Tokens.fib5) {
      Text(label).textStyle(.caption)
      if let issue { Text(issue).textStyle(.caption).foregroundStyle(Colors.danger) }
      HStack {
        Button(action: cancel) { PixelIcon(.close) }.accessibilityLabel("Cancel")
        TextField(label, text: $text, selection: $selection)
          .focused($focused)
          .autocorrectionDisabled().textInputAutocapitalization(.never)
          .submitLabel(.done).onSubmit(submit)
          .padding(Tokens.fib13).glassEffect()
        Button(action: submit) { PixelIcon(.check) }
          .buttonStyle(.glassProminent).tint(Colors.accent)
          .accessibilityLabel("Save Value").disabled(expected == nil || issue != nil)
      }
    }
    .padding(Tokens.fib13)
    .background(.regularMaterial)
    .task {
      text = key.row.cells[key.column].raw
      do {
        expected = try await Task.detached { [vault, path = key.row.path] in
          try vault.readText(path: path)
        }.value
        if !Task.isCancelled {
          focused = true
          await Task.yield()
          selection = TextSelection(range: text.startIndex..<text.endIndex)
        }
      } catch { failure = "This file is unavailable." }
    }
  }

  private func submit() {
    guard let expected, issue == nil else { return }
    save(.cell(data.request, key, expected, text))
  }
}
