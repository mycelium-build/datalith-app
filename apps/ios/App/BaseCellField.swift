import SwiftUI

struct BaseSelection: Equatable {
  let row: BaseRecord
  let column: Int

  static func == (lhs: Self, rhs: Self) -> Bool {
    lhs.row.path == rhs.row.path && lhs.column == rhs.column
  }
}

@MainActor @Observable
final class BaseCellEdit {
  let key: BaseSelection
  let scrollOffset: CGFloat
  let label: String
  private let request: BaseRequest
  private var expected: String?
  private(set) var failure: String?
  private(set) var text: String
  private(set) var saving = false
  private var original: String { key.row.cells[key.column].raw }
  var numeric: Bool { key.row.cells[key.column].valueType == .number }
  var ready: Bool { expected != nil && !saving }

  var issue: String? {
    failure ?? request.cellError(row: key.row.index, column: UInt32(key.column), text: text)
  }

  init(_ key: BaseSelection, in data: BaseSnapshot, scrollOffset: CGFloat) {
    self.scrollOffset = scrollOffset
    self.key = key
    request = data.request
    text = key.row.cells[key.column].raw
    let name = (key.row.path as NSString).lastPathComponent
    label = (name as NSString).deletingPathExtension + " · " + data.info.columns[key.column].label
  }

  func update(_ value: String) {
    guard !saving else { return }
    text = numeric ? value.replacingOccurrences(of: ",", with: ".") : value
    failure = nil
  }

  func load(_ vault: MobileVault) async {
    guard expected == nil else { return }
    do {
      expected = try await Task.detached { [path = key.row.path] in
        try vault.readText(path: path)
      }.value
    } catch { failure = "This file is unavailable." }
  }

  func finish(in folder: OpenFolder, opened: Set<String>, complete: @escaping (FileChange.Result?) -> Void) {
    guard !saving else { return }
    guard text != original else { complete(nil); return }
    guard let expected, issue == nil else { return }
    saving = true
    let change = BaseChange.cell(request, key, expected, text)
    Task {
      do {
        let result = try await Task.detached { try change.apply(folder, opened: opened) }.value
        complete(result)
      } catch {
        saving = false
        failure = (error as? VaultError)?.message ?? error.localizedDescription
      }
    }
  }
}

struct BaseCellField: View {
  let edit: BaseCellEdit
  let vault: MobileVault
  let submit: () -> Void
  @FocusState private var focused: Bool
  @State private var selection: TextSelection?

  var body: some View {
    TextField(edit.label, text: Binding(get: { edit.text }, set: edit.update), selection: $selection)
      .focused($focused)
      .keyboardType(edit.numeric ? .decimalPad : .default)
      .disabled(!edit.ready && !edit.saving)
      .autocorrectionDisabled().textInputAutocapitalization(.never)
      .submitLabel(.done).onSubmit(submit)
      .padding(.horizontal, Tokens.fib5)
      .frame(height: Tokens.rowIos)
      .background(Colors.surfaceControl)
      .overlay { Rectangle().strokeBorder(Colors.accent, lineWidth: Tokens.focusWidth) }
      .task { await edit.load(vault) }
      .onChange(of: edit.failure) { if edit.failure != nil { Feedback.reject() } }
      .onChange(of: edit.ready, initial: true) { _, ready in
        if ready { focused = true }
      }
      .onReceive(NotificationCenter.default.publisher(for: UITextField.textDidBeginEditingNotification)) { event in
        guard let field = event.object as? UITextField, field.isFirstResponder,
          field.text == edit.text, !edit.text.isEmpty else { return }
        selection = TextSelection(range: edit.text.startIndex..<edit.text.endIndex)
      }
  }
}

struct BaseCellActions: View {
  let edit: BaseCellEdit
  let cancel: () -> Void
  let submit: () -> Void

  var body: some View {
    GlassEffectContainer(spacing: Tokens.fib8) {
      HStack(spacing: Tokens.fib8) {
        HStack(spacing: Tokens.fib8) {
          Button(action: cancel) {
            PixelIcon(.close).frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(Rectangle())
          }
          .accessibilityLabel("Cancel")
          VStack(alignment: .leading) {
            Text(edit.label).textStyle(.caption)
            if let issue = edit.issue { Text(issue).textStyle(.caption).foregroundStyle(Colors.danger) }
          }
          Spacer(minLength: 0)
          if edit.numeric {
            Button {
              edit.update(edit.text.hasPrefix("-") ? String(edit.text.dropFirst()) : "-" + edit.text)
            } label: {
              Image(systemName: "plusminus").frame(width: Tokens.rowIos, height: Tokens.rowIos)
                .contentShape(Rectangle())
            }
            .accessibilityLabel("Change Sign")
            .disabled(!edit.ready)
          }
        }
        .buttonStyle(TouchStyle())
        .padding(.horizontal, Tokens.fib5)
        .glassEffect()
        Button(action: submit) { PixelIcon(.check) }
          .buttonStyle(RoundControl(.floating, prominent: true))
          .accessibilityLabel("Save Value").disabled(!edit.ready || edit.issue != nil)
      }
    }
    .padding(.horizontal, Tokens.marginIos)
    .padding(.vertical, Tokens.fib8)
    .disabled(edit.saving)
  }
}
