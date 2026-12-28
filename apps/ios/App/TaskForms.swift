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
  @State private var choosing = false

  var body: some View {
    Toggle("Due Date", isOn: Binding(get: { !due.isEmpty }, set: { due = $0 ? TaskDate.today : "" }))
    if !due.isEmpty {
      Button { choosing.toggle() } label: {
        LabeledContent("Due") { Text(TaskDate.short(due)).foregroundStyle(Colors.accent) }
      }
      .onDisappear { choosing = false }
      if choosing {
        TaskCalendar(due: due) { day in
          due = day
          choosing = false
        }
      }
    }
  }
}

struct TaskCalendar: UIViewRepresentable {
  let due: String
  let pick: (String) -> Void

  func makeCoordinator() -> Coordinator { Coordinator(pick: pick) }

  func makeUIView(context: Context) -> UICalendarView {
    let calendar = UICalendarView()
    calendar.calendar = .current
    let choice = UICalendarSelectionSingleDate(delegate: context.coordinator)
    calendar.selectionBehavior = choice
    let date = Calendar.current.dateComponents([.year, .month, .day], from: TaskDate.parse(due) ?? .now)
    calendar.setVisibleDateComponents(date, animated: false)
    // Keep every day tappable, including the date already shown in the row.
    calendar.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    return calendar
  }

  func updateUIView(_ view: UICalendarView, context: Context) { context.coordinator.pick = pick }

  final class Coordinator: NSObject, UICalendarSelectionSingleDateDelegate {
    var pick: (String) -> Void
    init(pick: @escaping (String) -> Void) { self.pick = pick }

    func dateSelection(_ selection: UICalendarSelectionSingleDate, didSelectDate day: DateComponents?) {
      if let day, let date = Calendar.current.date(from: day) { pick(TaskDate.stamp(date)) }
    }
  }
}

struct TaskEditSheet: View {
  @Environment(\.dismiss) private var dismiss
  @Environment(\.scenePhase) private var phase
  private enum Field { case title, child }
  @State private var fields: TaskFields
  let source: () -> String
  @State private var adding = false
  @State private var removing = false
  @State private var child = ""
  @FocusState private var focus: Field?
  let save: (String?) -> Void
  let remove: (TaskDeletion) -> Void

  init(row: TaskRow, source: @escaping () -> String, save: @escaping (String?) -> Void, remove: @escaping (TaskDeletion) -> Void) {
    self.source = source
    _fields = State(initialValue: TaskFields(row: row, source: source()))
    self.save = save
    self.remove = remove
  }

  var body: some View {
    NavigationStack {
      Form {
        TextField("Task", text: $fields.text).focused($focus, equals: .title).submitLabel(.done)
        Section {
          LabeledContent("Priority") { PriorityPicker(priority: $fields.priority).pickerStyle(.segmented) }
          DeadlinePicker(due: $fields.due)
        }
        if adding {
          TextField("Subtask", text: $child).focused($focus, equals: .child)
        } else {
          Button {
            adding = true
            focus = .child
          } label: { Label { Text("Add a Subtask") } icon: { PixelIcon(.plus) } }
        }
        Section {
          Button(role: .destructive) {
            guard let change = fields.deletion(in: source()) else { save(nil); return }
            removing = true
            remove(change)
          } label: {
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
      .sheetClose { dismiss() }
      .scrollContentBackground(.hidden)
      .background(Colors.surface)
      .tint(Colors.accent)
      .onChange(of: phase) { _, value in if value != .active { commit() } }
      .onChange(of: focus) { previous, _ in if previous != nil { commit() } }
      .onChange(of: fields.priority) { focus = nil; commit() }
      .onChange(of: fields.due) { focus = nil; commit() }
      .onDisappear { commit() }
    }
    .presentationBackground(Colors.surface)
  }

  private func commit() {
    guard !removing else { return }
    let current = source()
    let title = child.trimmingCharacters(in: .whitespaces)
    guard fields.changed || !title.isEmpty else { return }
    guard let line = fields.line(in: current), var next = fields.apply(to: current) else { save(nil); return }
    if !title.isEmpty {
      guard let added = addSubtask(source: next, line: line, today: TaskDate.today, description: title)
      else { save(nil); return }
      next = added
      child = ""
      adding = false
    }
    fields.accept(next, line: line)
    save(next)
  }
}

struct FilterTasks: View {
  @Binding var filters: TaskFilters
  let tags: [String]
  private let sorts: [TextKey] = [.fileOrder, .priority, .date, .dueDate, .description, .project, .context]

  var body: some View {
    NavigationStack {
      ScrollView {
        VStack(alignment: .leading, spacing: Tokens.fib8) {
          segments("Show", $filters.status, all: .all, values: [.incomplete, .completed]) {
            $0 == .incomplete ? "To Do" : "Done"
          }
          segments("Priority", $filters.priority, all: "", values: Array(priorities.dropFirst())) { $0 }
          tagsPicker("Project", "+", $filters.project)
          tagsPicker("Context", "@", $filters.context)
          page("Due Date", filters.deadline.rawValue) {
            Picker("Due Date", selection: $filters.deadline) {
              ForEach(TaskFilters.Deadline.allCases, id: \.self) { Text($0.rawValue).tag($0) }
            }
          }
          Divider()
          page("Sort By", sortName(filters.sort) + (filters.reverse ? " ↓" : " ↑")) {
            ForEach(sorts, id: \.self) { key in
              Button {
                filters.reverse = filters.sort == key && !filters.reverse
                filters.sort = key
              } label: {
                SortChoice(name: sortName(key), selected: key == filters.sort, descending: filters.reverse)
                  .foregroundStyle(key == filters.sort ? Colors.accent : Colors.text)
              }
            }
          }
          if filters.active || filters.sort != .fileOrder || filters.reverse {
            Button("Reset") { filters = TaskFilters() }
          }
        }
        .padding(Tokens.fib13)
      }
      .toolbar(.hidden, for: .navigationBar)
    }
    .tint(Colors.accent)
    .frame(idealWidth: 336, idealHeight: 420)
    .presentationCompactAdaptation(.popover)
  }

  private func sortName(_ key: TextKey) -> String { key == .date ? "Created" : text(key: key) }

  private func segments<T: Hashable>(_ title: LocalizedStringKey, _ binding: Binding<T>, all: T,
    values: [T], name: @escaping (T) -> String) -> some View {
    VStack(alignment: .leading, spacing: Tokens.fib5) {
      Text(title).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
      HStack {
        Button("All") { binding.wrappedValue = all }
          .buttonStyle(.borderedProminent)
          .tint(binding.wrappedValue == all ? Colors.accent : Colors.surfaceControl)
          .foregroundStyle(binding.wrappedValue == all ? Color.white : Colors.text)
        Picker(title, selection: Binding<T?>(get: {
          binding.wrappedValue == all ? nil : binding.wrappedValue
        }, set: { binding.wrappedValue = $0 ?? all })) {
          ForEach(values, id: \.self) { Text(name($0)).tag(Optional($0)) }
        }.pickerStyle(.segmented)
      }
    }
  }

  private func tagsPicker(_ title: LocalizedStringKey, _ prefix: String, _ value: Binding<String>) -> some View {
    page(title, value.wrappedValue.isEmpty ? "All" : value.wrappedValue) {
      Picker(title, selection: value) {
        Text("All").tag("")
        ForEach(tags.filter { $0.hasPrefix(prefix) }, id: \.self) { Text($0).tag($0) }
      }
    }
  }

  private func page(_ title: LocalizedStringKey, _ value: String, @ViewBuilder choices: () -> some View) -> some View {
    NavigationLink {
      List { choices() }.listStyle(.plain)
        .pickerStyle(.inline)
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
    } label: {
      HStack {
        Text(title).foregroundStyle(Colors.text)
        Spacer()
        Text(value).lineLimit(1)
        PixelIcon(.chevronRight, size: Tokens.iconSm)
      }
      .foregroundStyle(Colors.textMuted)
      .frame(minHeight: Tokens.rowIos)
      .contentShape(Rectangle())
    }
    .buttonStyle(TouchStyle())
  }
}
