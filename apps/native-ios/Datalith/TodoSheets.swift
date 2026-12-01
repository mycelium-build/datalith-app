import SwiftUI

struct TodoFilterSheet: View {
  @Bindable var state: TodoPresentation
  @FocusState private var searching: Bool
  @Environment(\.dynamicTypeSize) private var size
  var body: some View {
    ThemedForm {
      TextField("Search tasks…", text: $state.query.search).focused($searching)
        .autocorrectionDisabled().textInputAutocapitalization(.never).accessibilityIdentifier(
          "todoSearch")
      themedSection("Show") {
        ForEach(TodoFilter.choices, id: \.self) { item in
          choice(item.label, selected: state.query.filter == item) { state.query.filter = item }
        }
      }
      themedSection("Sort by") {
        ForEach(TodoSort.choices, id: \.self) { item in
          choice(item.label, selected: state.query.sort == item) { state.query.sort = item }
        }
      }
      themedSection("Order") {
        if size.isAccessibilitySize {
          choice("Ascending", selected: !state.query.descending) { state.query.descending = false }
          choice("Descending", selected: state.query.descending) { state.query.descending = true }
        } else {
          Picker("Order", selection: $state.query.descending) {
            Text("Ascending").tag(false)
            Text("Descending").tag(true)
          }.pickerStyle(.segmented)
        }
      }
      if state.active { Button("Reset") { state.reset() } }
    }.themedSheet()
      .onAppear { searching = state.focusSearch }
  }
  private func choice(_ label: String, selected: Bool, action: @escaping () -> Void) -> some View {
    Button(action: action) {
      HStack {
        Text(label).foregroundStyle(Theme.ink)
        Spacer()
        if selected { Pixel("check").foregroundStyle(Theme.accent) }
      }.contentShape(Rectangle())
    }.accessibilityAddTraits(selected ? .isSelected : [])
  }
}

// Install the priority shortcuts above the sheet's own text responder.
struct TodoTaskSheet: UIViewControllerRepresentable {
  let model: AppModel
  let state: TodoPresentation
  let draft: TodoDraft
  func makeUIViewController(context: Context) -> TaskController {
    TaskController(rootView: TaskForm(model: model, state: state, draft: draft))
  }
  func updateUIViewController(_ controller: TaskController, context: Context) {}
}

final class TaskController: UIHostingController<TaskForm>, DocumentShortcutSource {
  override var keyCommands: [UIKeyCommand]? {
    guard rootView.model.todoWritable else { return nil }
    return [
      (UIKeyCommand.inputUpArrow, #selector(up)), (UIKeyCommand.inputDownArrow, #selector(down)),
    ].map {
      let key = UIKeyCommand(input: $0.0, modifierFlags: .alternate, action: $0.1)
      key.discoverabilityTitle = $0.0 == UIKeyCommand.inputUpArrow ? "Increase priority" : "Decrease priority"
      key.wantsPriorityOverSystemBehavior = true
      return key
    }
  }
  @objc private func up() { rootView.step(-1) }
  @objc private func down() { rootView.step(1) }
}

struct TaskForm: View {
  let model: AppModel
  let state: TodoPresentation
  @Bindable var draft: TodoDraft
  @FocusState private var focused: Bool
  private static let priorities: [String?] = [nil, "A", "B", "C", "D", "E"]
  private static let formatter: DateFormatter = {
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.calendar = Calendar(identifier: .gregorian)
    f.dateFormat = "yyyy-MM-dd"
    return f
  }()
  func step(_ delta: Int) {
    guard model.todoWritable else { return }
    let choices = Self.priorities
    let index = choices.firstIndex(of: draft.priority) ?? 0
    draft.priority = choices[(index + delta + choices.count) % choices.count]
  }
  var body: some View {
    ThemedForm {
      themedSection("Description") {
        TextField("Description", text: $draft.description, axis: .vertical)
          .focused($focused).accessibilityIdentifier("todoDescription")
      }
      themedSection("Priority") {
        let extra = Self.priorities.contains(draft.priority) ? [] : [draft.priority]
        TodoWrap {
          ForEach(Self.priorities + extra, id: \.self) { p in
            let selected = p == draft.priority
            let color = p.map(priorityColor) ?? Theme.muted
            Button {
              draft.priority = p
            } label: {
              Text(p ?? "None").foregroundStyle(color).padding(.horizontal, 8).padding(.vertical, 4)
                .background(
                  color.opacity(selected ? 0.25 : 0.1), in: RoundedRectangle(cornerRadius: 4)
                )
                .overlay {
                  if selected { RoundedRectangle(cornerRadius: 4).stroke(color, lineWidth: 2) }
                }
                .frame(minWidth: 44, minHeight: 44)
            }.buttonStyle(.plain).accessibilityAddTraits(selected ? .isSelected : [])
              .accessibilityIdentifier("todo.priority." + (p ?? "none"))
          }
        }
      }
      themedSection("Creation date") {
        if draft.date == nil {
          Button("Set date") { draft.date = Self.formatter.string(from: Date()) }
        } else {
          DatePicker(
            "Creation date",
            selection: Binding(
              get: { draft.date.flatMap(Self.formatter.date(from:)) ?? Date() },
              set: { draft.date = Self.formatter.string(from: $0) }), displayedComponents: .date
          )
          .datePickerStyle(.compact).labelsHidden()
          Button("Clear date") { draft.date = nil }
        }
      }
      Section {
        Button("Add subtask") { state.addSubtask(model) }
        if model.todoWritable {
          Button("Delete", role: .destructive) { state.delete(model) }.foregroundStyle(Theme.danger)
        }
      }
    }.accessibilityIdentifier("todo.taskForm").scrollDismissesKeyboard(.immediately)
      .disabled(!model.todoWritable).themedSheet()
      .tint(Theme.accent).onAppear { focused = state.focusDescription }
  }
}
