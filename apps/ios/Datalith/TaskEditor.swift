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

extension Vault {
  enum TaskAction {
    case update, child, delete
  }

  func changeTask(
    _ action: TaskAction, line: UInt64, original: String, input: String, success: @escaping () -> Void
  ) {
    guard !readOnly, !busy, current?.icon == "todo", taskDraft?.line == line else { return }
    let lines = source.components(separatedBy: "\n")
    guard line < lines.count,
      lines[Int(line)].trimmingCharacters(in: .whitespacesAndNewlines).utf8.elementsEqual(original.utf8),
      !input.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
      !input.contains(where: \.isNewline)
    else { error = text(key: .taskEditFailed); return }
    let edited = editTask(source: source, line: line, input: input)
    let deletion: TaskDeletion?
    let next: String?
    switch action {
    case .update:
      deletion = nil
      next = edited
    case .child:
      deletion = nil
      let today = Date.now.formatted(Date.ISO8601FormatStyle(timeZone: .current).year().month().day())
      next = addSubtask(source: edited, line: line, today: today, description: "")
    case .delete:
      guard input.utf8.elementsEqual(original.utf8) else { error = text(key: .taskEditFailed); return }
      deletion = deleteTask(source: source, line: line)
      next = deletion?.source
    }
    guard let next else { error = text(key: .taskEditFailed); return }
    save({ _ in next }) {
      self.taskDeletion = deletion
      success()
    }
  }

  func undoTask(_ deletion: TaskDeletion) {
    guard !readOnly, !busy, current?.icon == "todo", taskDeletion == deletion,
      let original = undoTaskDeletion(source: source, deletion: deletion)
    else { error = text(key: .taskEditFailed); return }
    save({ _ in original }) { self.taskDeletion = nil }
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
  @State private var deleting = false
  private var changed: Bool { !value.utf8.elementsEqual(original.utf8) }
  private var valid: Bool {
    !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !value.contains(where: \.isNewline)
  }
  private var row: TaskRow? {
    tasks(source: value, filter: .all, priority: "", sort: .fileOrder, reverse: false, query: "").rows.first
  }

  private func changeField(_ result: String?) {
    guard let result else { vault.error = text(key: .taskEditFailed); return }
    vault.taskText = result
  }

  private func apply(_ action: Vault.TaskAction) {
    vault.changeTask(action, line: line, original: original, input: value) { dismiss() }
  }

  @ViewBuilder private var discardActions: some View {
    Button(text(key: .keepEditing), role: .cancel) {}
    Button(text(key: .discard), role: .destructive) { dismiss() }
  }

  var body: some View {
    @Bindable var vault = vault
    NavigationStack {
      Form {
        Section {
          TextField(text(key: .description), text: $vault.taskText, axis: .vertical)
            .tint(Color(rgba: colors.accent))
        }
        Section {
          let row = row
          Picker(text(key: .priority), selection: Binding(
            get: { row?.priority ?? "" },
            set: { changeField(setTaskPriority(source: value, line: 0, priority: $0)) }
          )) {
            Text(text(key: .noPriority)).tag("")
            ForEach(["A", "B", "C", "D", "E"], id: \.self) { Text($0).tag($0) }
          }
          let format = Date.ISO8601FormatStyle(timeZone: .current).year().month().day()
          let created = row?.date ?? ""
          Toggle(text(key: .created), isOn: Binding(
            get: { !created.isEmpty },
            set: { changeField(setTaskDate(source: value, line: 0, date: $0 ? Date.now.formatted(format) : "")) }
          ))
          if let date = try? format.parse(created) {
            DatePicker(text(key: .date), selection: Binding(
              get: { date }, set: { changeField(setTaskDate(source: value, line: 0, date: $0.formatted(format))) }
            ), displayedComponents: .date)
          }
        }.disabled(!valid)
        Button { apply(.child) } label: { commandLabel(.addSubtask, "plus") }
          .disabled(!valid)
        Button(role: .destructive) { deleting = true } label: { commandLabel(.delete, "trash") }
          .disabled(changed)
          .confirmationDialog(text(key: .delete), isPresented: $deleting, titleVisibility: .visible) {
            Button(text(key: .delete), role: .destructive) { apply(.delete) }
            Button(text(key: .cancel), role: .cancel) {}
          } message: { Text(original) }
      }
      .navigationTitle(text(key: .editTask)).navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button {
            if changed { confirming = true } else { dismiss() }
          } label: {
            commandLabel(.close, "close")
          }.accessibilityLabel(text(key: .close))
        }
        ToolbarItem(placement: .confirmationAction) {
          Button {
            apply(.update)
          } label: {
            commandLabel(.save, "check")
          }.tint(Color(rgba: colors.accent)).disabled(!valid)
        }
      }
      .alert(text(key: .error), isPresented: Binding(
        get: { vault.error != nil }, set: { if !$0 { vault.error = nil } }
      )) {
        Button(text(key: .close), role: .cancel) {}
      } message: { Text(vault.error ?? "") }
      .alert(text(key: .discardChanges), isPresented: $confirming) { discardActions }
    }
    .background {
      if changed { ConfirmSwipe(confirming: $confirming) }
    }
    .disabled(vault.busy)
    .overlay { DownloadProgress() }
    .presentationDetents([.fraction(0.75), .large])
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
