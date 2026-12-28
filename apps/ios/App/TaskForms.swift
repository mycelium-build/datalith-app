import SwiftUI

private let priorities = ["", "A", "B", "C", "D", "E"]

private struct PriorityPicker: View {
  @Binding var priority: String
  var body: some View {
    Picker("Priority", selection: $priority) {
      ForEach(priorities, id: \.self) { value in
        Text(value.isEmpty ? "–" : value).tag(value)
      }
    }
  }
}

private struct DeadlinePicker: View {
  @Binding var due: String

  var body: some View {
    Toggle("Due Date", isOn: Binding(get: { !due.isEmpty }, set: { due = $0 ? TaskDate.today : "" }))
    if !due.isEmpty {
      DatePicker("Due", selection: Binding(get: { TaskDate.parse(due) ?? .now }, set: { due = TaskDate.stamp($0) }),
        displayedComponents: .date)
    }
  }
}

struct TaskEditSheet: View {
  @Environment(\.dismiss) private var dismiss
  private let initialText: String
  @State private var fields: TaskFields
  @State private var adding = false
  @State private var discard = false
  @State private var child = ""
  @FocusState private var focus: Bool
  let save: (TaskFields, String) -> Void
  let remove: () -> Void

  init(fields: TaskFields, save: @escaping (TaskFields, String) -> Void, remove: @escaping () -> Void) {
    initialText = fields.text
    _fields = State(initialValue: fields)
    self.save = save
    self.remove = remove
  }

  var body: some View {
    NavigationStack {
      Form {
        TextField("Task", text: $fields.text, axis: .vertical)
          .lineLimit(2...8)
        Section {
          LabeledContent("Priority") { PriorityPicker(priority: $fields.priority).pickerStyle(.segmented) }
          DeadlinePicker(due: $fields.due)
        }
        if adding {
          TextField("Subtask", text: $child).focused($focus)
        } else {
          Button {
            adding = true
            focus = true
          } label: { Label { Text("Add a Subtask") } icon: { PixelIcon(.plus) } }
        }
        Section {
          Button(role: .destructive, action: remove) {
            Label { Text("Delete").foregroundStyle(Colors.text) } icon: { PixelIcon(.trash).foregroundStyle(Colors.danger) }
          }
        } footer: {
          if !fields.row.date.isEmpty {
            Text("Created \(TaskDate.short(fields.row.date))").frame(maxWidth: .infinity)
          }
        }
      }
      .navigationTitle("Task")
      .navigationBarTitleDisplayMode(.inline)
      .background {
        if changed { ConfirmTaskDismissal { discard = true } }
      }
      .sheetClose {
        if changed { discard = true } else { dismiss() }
      }
      .scrollContentBackground(.hidden)
      .background(Colors.surface)
      .safeAreaInset(edge: .bottom) {
        SheetSave { save(fields, child.trimmingCharacters(in: .whitespaces)) }
          .disabled(fields.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
          .background(Colors.surface)
      }
      .tint(Colors.accent)
    }
    .presentationBackground(Colors.surface)
    .alert("Discard changes?", isPresented: $discard) {
      Button("Discard", role: .destructive) { dismiss() }
      Button("Keep Editing", role: .cancel) {}
    }
  }

  private var changed: Bool {
    fields.text != initialText || fields.due != fields.row.due || fields.priority != fields.row.priority || !child.isEmpty
  }
}

private struct ConfirmTaskDismissal: UIViewControllerRepresentable {
  let confirm: () -> Void

  func makeUIViewController(context: Context) -> Controller { Controller() }
  func updateUIViewController(_ controller: Controller, context: Context) { controller.confirm = confirm }

  final class Controller: UIViewController, UIAdaptivePresentationControllerDelegate {
    var confirm: (() -> Void)?
    private weak var sheet: UIPresentationController?
    private weak var original: UIAdaptivePresentationControllerDelegate?

    override func didMove(toParent parent: UIViewController?) {
      super.didMove(toParent: parent)
      if let sheet, sheet.delegate === self { sheet.delegate = original }
      var host = parent
      while let next = host?.parent { host = next }
      sheet = host?.presentationController
      original = sheet?.delegate
      sheet?.delegate = self
    }

    func presentationControllerShouldDismiss(_ controller: UIPresentationController) -> Bool { false }
    func presentationControllerDidAttemptToDismiss(_ controller: UIPresentationController) { confirm?() }
  }
}

struct NewTaskForm: View {
  let tags: [String]
  let save: (String) -> Void
  let cancel: () -> Void
  @State private var text = ""
  @State private var priority = ""
  @State private var due = ""
  @State private var showDate = false
  @FocusState private var focused: Bool
  private var trimmed: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

  var body: some View {
    VStack(spacing: Tokens.fib8) {
      ScrollView(.horizontal) {
        HStack {
          Menu(priority.isEmpty ? "Priority" : priority) { PriorityPicker(priority: $priority) }
          Button(due.isEmpty ? "Due Date" : TaskDate.short(due)) { showDate = true }
            .popover(isPresented: $showDate) {
              Form { DeadlinePicker(due: $due) }
                .frame(minWidth: 315, minHeight: 180)
                .presentationCompactAdaptation(.popover)
            }
          tagMenu("Project", prefix: "+")
          tagMenu("Context", prefix: "@")
        }.buttonStyle(.glass)
      }.scrollIndicators(.hidden)
      HStack {
        Button(action: cancel) {
          PixelIcon(.close).frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(Rectangle())
        }.accessibilityLabel("Cancel")
        TextField("New Task", text: $text)
          .focused($focused)
          .submitLabel(.done).onSubmit(submit)
          .padding(Tokens.fib13).glassEffect()
        Button(action: submit) { PixelIcon(.check) }
          .buttonStyle(.glassProminent).tint(Colors.accent)
          .accessibilityLabel("Add Task")
          .disabled(trimmed.isEmpty)
      }
    }
    .padding(Tokens.fib13)
    .onAppear { focused = true }
  }

  private func tagMenu(_ name: LocalizedStringKey, prefix: String) -> some View {
    Menu(name) {
      ForEach(tags.filter { $0.hasPrefix(prefix) }, id: \.self) { tag in
        Button(tag) { insert(tag + " ") }
      }
      Button("New…") { insert(prefix) }
    }
  }

  private func insert(_ value: String) {
    if !text.isEmpty && !text.hasSuffix(" ") { text += " " }
    text += value
    focused = true
  }

  private func submit() {
    guard !trimmed.isEmpty else { return }
    let letter = priority.isEmpty ? "" : "(\(priority)) "
    let date = due.isEmpty ? "" : " due:" + due
    save(letter + TaskDate.today + " " + trimmed + date)
  }
}

struct FilterTasks: View {
  @Binding var filters: TaskFilters
  let tags: [String]

  var body: some View {
    Picker("Show", selection: $filters.status) {
      Text("All").tag(TextKey.all)
      Text("To Do").tag(TextKey.incomplete)
      Text("Done").tag(TextKey.completed)
    }.pickerStyle(.inline)
    Section {
      Picker("Priority", selection: $filters.priority) {
        ForEach(priorities, id: \.self) { Text($0.isEmpty ? "All" : $0).tag($0) }
      }
      tagsPicker("Project", "+", $filters.project)
      tagsPicker("Context", "@", $filters.context)
      Picker("Due Date", selection: $filters.deadline) {
        ForEach(TaskFilters.Deadline.allCases, id: \.self) { Text($0.rawValue).tag($0) }
      }
    }
    Section {
      Picker("Sort By", selection: $filters.sort) {
        Text("File Order").tag(TextKey.fileOrder)
        Text("Priority").tag(TextKey.priority)
        Text("Created").tag(TextKey.date)
        Text("Description").tag(TextKey.description)
        Text("Project").tag(TextKey.project)
        Text("Context").tag(TextKey.context)
      }
      Toggle("Reverse Order", isOn: $filters.reverse)
      Button("Reset") { filters = TaskFilters() }
    }
  }

  private func tagsPicker(_ title: LocalizedStringKey, _ prefix: String, _ value: Binding<String>) -> some View {
    Picker(title, selection: value) {
      Text("All").tag("")
      ForEach(tags.filter { $0.hasPrefix(prefix) }, id: \.self) { Text($0).tag($0) }
    }
  }
}
