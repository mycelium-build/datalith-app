import SwiftUI

struct TaskDraft: Codable, Equatable {
  var line: UInt64?
  var original = ""
  var value = ""
  var identity: String?
  var path: String?

  static func store(
    _ draft: TaskDraft?, at url: URL, identity: String? = nil, path: String? = nil
  ) throws {
    if var draft, !draft.value.utf8.elementsEqual(draft.original.utf8) {
      draft.identity = identity
      draft.path = path
      try JSONEncoder().encode(draft).write(to: url, options: .atomic)
    } else if FileManager.default.fileExists(atPath: url.path) {
      try FileManager.default.removeItem(at: url)
    }
  }

  static func read(at url: URL, source: String) throws -> TaskDraft? {
    guard FileManager.default.fileExists(atPath: url.path) else { return nil }
    let draft = try JSONDecoder().decode(Self.self, from: Data(contentsOf: url))
    return draft.reconciled(with: source)
  }

  func reconciled(with source: String) -> TaskDraft {
    if let line {
      let lines = source.components(separatedBy: "\n")
      guard line < lines.count,
        lines[Int(line)].trimmingCharacters(in: .whitespacesAndNewlines).utf8.elementsEqual(
          original.utf8)
      else { return TaskDraft(value: value) }
    }
    return self
  }
}

struct TaskEditor: View {
  @Environment(Vault.self) var vault
  @Environment(\.dismiss) var dismiss
  @Environment(\.colors) var colors
  let line: UInt64
  let original: String
  private var value: String { vault.taskText }
  @State private var confirming = false

  @ViewBuilder private var discardActions: some View {
    Button(text(key: .keepEditing), role: .cancel) {}
    Button(text(key: .discard), role: .destructive) { dismiss() }
  }

  var body: some View {
    @Bindable var vault = vault
    NavigationStack {
      TextField(text(key: .description), text: $vault.taskText, axis: .vertical).tint(
        Color(rgba: colors.accent)
      )
      .padding(Tokens.space4).frame(maxHeight: .infinity, alignment: .top)
      .navigationTitle(text(key: .editTask)).navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button {
            if value == original { dismiss() } else { confirming = true }
          } label: {
            commandLabel(.close, "close")
          }.accessibilityLabel(text(key: .close))
        }
        ToolbarItem(placement: .confirmationAction) {
          Button {
            let input = value
            vault.save({ editTask(source: $0, line: line, input: input) }) { dismiss() }
          } label: {
            commandLabel(.save, "check")
          }.tint(Color(rgba: colors.accent)).disabled(
            value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || value.contains("\n"))
        }
      }
      .alert(text(key: .discardChanges), isPresented: $confirming) { discardActions }
    }
    .background {
      if value != original { ConfirmSwipe(confirming: $confirming) }
    }
    .disabled(vault.busy)
    .overlay { DownloadProgress() }
    .presentationDetents([.medium, .large])
  }
}

private struct ConfirmSwipe: UIViewControllerRepresentable {
  @Binding var confirming: Bool

  func makeUIViewController(context: Context) -> Controller { Controller() }

  func updateUIViewController(_ controller: Controller, context: Context) {
    controller.confirm = { confirming = true }
  }

  static func dismantleUIViewController(_ controller: Controller, coordinator: ()) {
    if controller.sheet?.delegate === controller {
      controller.sheet?.delegate = controller.previous
    }
  }

  final class Controller: UIViewController, UIAdaptivePresentationControllerDelegate {
    var confirm: (() -> Void)?
    weak var previous: UIAdaptivePresentationControllerDelegate?
    weak var sheet: UIPresentationController?

    override func didMove(toParent parent: UIViewController?) {
      super.didMove(toParent: parent)
      guard let presentation = parent?.presentationController, presentation.delegate !== self else {
        return
      }
      sheet = presentation
      previous = presentation.delegate
      presentation.delegate = self
    }

    func presentationControllerShouldDismiss(_ controller: UIPresentationController) -> Bool {
      false
    }

    func presentationControllerDidAttemptToDismiss(_ controller: UIPresentationController) {
      confirm?()
    }
  }
}

struct SquareToggle: ToggleStyle {
  @Environment(\.colors) var colors
  func makeBody(configuration: Configuration) -> some View {
    Button {
      configuration.isOn.toggle()
    } label: {
      ZStack {
        Rectangle().strokeBorder(Color(rgba: colors.textMuted), lineWidth: Tokens.borderWidth)
        if configuration.isOn {
          Rectangle().fill(Color(rgba: colors.accent))
          Pixel("check", Tokens.iconSm).foregroundStyle(Color(rgba: colors.textOnAccent))
        }
      }.frame(width: Tokens.iconMd + Tokens.borderWidth, height: Tokens.iconMd + Tokens.borderWidth)
        .frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityAddTraits(configuration.isOn ? .isSelected : [])
  }
}
