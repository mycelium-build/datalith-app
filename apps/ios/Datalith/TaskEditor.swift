import CryptoKit
import SwiftUI

struct TaskDraft: Codable, Equatable {
  var line: UInt64?
  var original = ""
  var value = ""
  var identity: String?
  var path: String?
  var template: String?
  var queued: [String]?
  var writing: Append?

  // Only the first queued line can be in flight. A later append by another
  // writer must not make us replay a write whose acknowledgement was lost.
  struct Append: Codable, Equatable {
    let length: Int
    let digest: Data

    init(_ result: String) {
      length = result.utf8.count
      digest = Data(SHA256.hash(data: Data(result.utf8)))
    }

    func matches(_ source: String) -> Bool {
      source.utf8.count >= length && Data(SHA256.hash(data: Data(source.utf8.prefix(length)))) == digest
    }
  }

  var hasInput: Bool { queued?.first != nil || !value.isEmpty }

  mutating func submit() {
    let input = value.trimmingCharacters(in: .whitespacesAndNewlines)
    if !input.isEmpty { queued = (queued ?? []) + [input] }
    value = ""
  }

  mutating func acknowledge() {
    queued?.removeFirst()
    writing = nil
  }

  static func store(
    _ draft: TaskDraft?, at url: URL, identity: String? = nil, path: String? = nil
  ) throws {
    if var draft, draft.queued?.first != nil || !draft.value.utf8.elementsEqual(draft.original.utf8) {
      draft.identity = identity
      draft.path = path
      try PrivateFiles.write(draft, to: url)
    } else if FileManager.default.fileExists(atPath: url.path) {
      try FileManager.default.removeItem(at: url)
    }
  }

  static func read(at url: URL, source: String) throws -> TaskDraft? {
    guard FileManager.default.fileExists(atPath: url.path) else { return nil }
    var draft = try JSONDecoder().decode(Self.self, from: Data(contentsOf: url))
    // Earlier versions stored submitted lines and the unfinished field together.
    if draft.line == nil, draft.queued == nil, draft.value.contains("\n") {
      let lines = draft.value.components(separatedBy: "\n")
      draft.queued = lines.dropLast().filter { !$0.isEmpty }
      draft.value = lines.last ?? ""
    }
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

  func beginTask(_ draft: TaskDraft) {
    guard let line = draft.line else { return }
    // A pre-autosave journal contains a whole edited line.
    let restored = !draft.value.utf8.elementsEqual(draft.original.utf8)
    let template = restored ? editTask(source: source, line: line, input: draft.value) : source
    guard let description = taskDescription(source: template, line: line) else {
      error = text(key: .taskEditFailed)
      return
    }
    startEditing(near: nil, missing: false)
    guard let writer = autosave else { return }
    taskDraft = TaskDraft(line: line, original: draft.original, value: description, template: template)
    if restored { writer.edit(template) }
  }

  func editDescription(_ input: String, in template: String) {
    let value = String(input.map { $0.isNewline ? " " : $0 })
    guard let line = taskDraft?.line, let writer = autosave, !busy,
      let edited = setTaskDescription(source: template, line: line, description: value)
    else { error = text(key: .taskEditFailed); return }
    taskDraft?.template = template
    taskDraft?.value = value
    // A blank field is transient. Even the restart journal must keep the parent task.
    writer.edit(value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? template : edited)
  }

  func closeTask(then action: (() -> Void)? = nil) {
    guard taskEditing, !busy else { return }
    if autosave?.failure != nil { error = nil }
    taskDraft = nil
    finishEditing(then: action)
  }

  func changeTask(
    _ action: TaskAction, line: UInt64, original: String, input: String, success: @escaping () -> Void
  ) {
    guard !readOnly, !busy, current?.icon == "todo", taskDraft?.line == line else { return }
    let lines = source.components(separatedBy: "\n")
    guard line < lines.count,
      lines[Int(line)].trimmingCharacters(in: .whitespacesAndNewlines).utf8.elementsEqual(original.utf8),
      action == .delete || !input.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
      !input.contains(where: \.isNewline)
    else { error = text(key: .taskEditFailed); return }
    let edited = autosave?.value ?? editTask(source: source, line: line, input: input)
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
      deletion = deleteTask(source: source, line: line).map {
        TaskDeletion(source: $0.source, original: edited)
      }
      next = deletion?.source
    }
    guard let next else { error = text(key: .taskEditFailed); return }
    let commit = {
      self.save({ _ in next }) {
        self.taskDeletion = deletion
        success()
      }
    }
    if autosave != nil { closeTask(then: commit) } else { commit() }
  }

  func undoTask(_ deletion: TaskDeletion) {
    guard !readOnly, !busy, current?.icon == "todo", taskDeletion == deletion,
      let original = undoTaskDeletion(source: source, deletion: deletion)
    else { error = text(key: .taskEditFailed); return }
    save({ _ in original }) { self.taskDeletion = nil }
  }
}

struct TaskEditor: View {
  @Environment(\.colorScheme) private var scheme
  @State private var danger: UInt32?
  @Environment(Vault.self) var vault
  @Environment(\.dismiss) var dismiss
  @Environment(\.colors) var colors
  let line: UInt64
  let original: String
  private var value: String { vault.taskText }
  private var template: String { vault.taskDraft?.template ?? "" }
  private var row: TaskRow? {
    tasks(source: template, filter: .all, priority: "", sort: .fileOrder, reverse: false, query: "")
      .rows.first { $0.line == line }
  }

  private func resolve(keep: Bool) {
    vault.error = nil
    vault.taskDraft = nil
    vault.conflict = false
    vault.resolveConflict(keep: keep)
  }

  private func changeField(_ result: String?) {
    guard let result else { vault.error = text(key: .taskEditFailed); return }
    vault.editDescription(value, in: result)
  }

  private func apply(_ action: Vault.TaskAction) {
    vault.changeTask(action, line: line, original: original, input: value) {}
  }

  var body: some View {
    @Bindable var vault = vault
    NavigationStack {
      Form {
        Section {
          TextField(text(key: .description), text: $vault.taskText, axis: .vertical)
            .tint(Color(rgba: colors.accent))
          if let failure = vault.autosave?.failure, let error = vault.error {
            Label { Text(error) } icon: { Pixel("triangle-alert") }
            if failure == .Conflict {
              Button(text(key: .keepCopy)) { resolve(keep: true) }
              Button(text(key: .reload), role: .destructive) { resolve(keep: false) }
            }
          }
        }
        Section {
          let row = row
          Picker(text(key: .priority), selection: Binding(
            get: { row?.priority ?? "" },
            set: { changeField(setTaskPriority(source: template, line: line, priority: $0)) }
          )) {
            Text(text(key: .noPriority)).tag("")
            ForEach(["A", "B", "C", "D", "E"], id: \.self) { Text($0).tag($0) }
          }
          let format = Date.ISO8601FormatStyle(timeZone: .current).year().month().day()
          let created = row?.date ?? ""
          Toggle(text(key: .created), isOn: Binding(
            get: { !created.isEmpty },
            set: { changeField(setTaskDate(source: template, line: line, date: $0 ? Date.now.formatted(format) : "")) }
          ))
          if let date = try? format.parse(created) {
            DatePicker(text(key: .date), selection: Binding(
              get: { date }, set: { changeField(setTaskDate(source: template, line: line, date: $0.formatted(format))) }
            ), displayedComponents: .date)
          }
        }
        Button { apply(.child) } label: { commandLabel(.addSubtask, "plus") }
          .disabled(value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        Button(role: .destructive) { apply(.delete) } label: {
          commandLabel(.delete, "trash")
            .foregroundStyle(Color(rgba: danger ?? colors.danger))
        }
      }
      .navigationTitle(text(key: .editTask)).navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button { dismiss() } label: {
            commandLabel(.close, "close")
          }.accessibilityLabel(text(key: .close))
        }
      }
      .alert(text(key: .error), isPresented: Binding(
        get: { vault.error != nil && vault.autosave?.failure == nil },
        set: { if !$0 { vault.error = nil } }
      )) {
        Button(text(key: .close), role: .cancel) {}
      } message: { Text(vault.error ?? "") }
    }
    .disabled(vault.busy)
    .overlay { DownloadProgress() }
    .task(id: scheme) {
      let dark = scheme == .dark
      let selected = await Task.detached { try? currentTheme(dark: dark).variant.colors.danger }.value
      if !Task.isCancelled { danger = selected }
    }
    .presentationDetents([.fraction(0.75), .large])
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
