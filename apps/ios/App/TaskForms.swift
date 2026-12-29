import SwiftUI

let priorities = ["", "A", "B", "C", "D", "E"]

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
  let save: (TaskFields, String) -> String?
  let remove: (TaskFields) -> Bool

  init(row: TaskRow, source: @escaping () -> String, save: @escaping (TaskFields, String) -> String?,
       remove: @escaping (TaskFields) -> Bool) {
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
            removing = remove(fields)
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
    guard let next = save(fields, title), let line = fields.line(in: current) else { return }
    child = ""
    adding = false
    fields.accept(next, line: line)
  }
}

struct FilterTasks: View {
  @Binding var filters: TaskFilters
  let tags: [String]
  private let sorts: [TextKey] = [.fileOrder, .priority, .date, .dueDate, .description, .project, .context]

  var body: some View {
    NavigationStack {
      Form {
        Section {
          segments("Show", $filters.status, all: .all, values: [.incomplete, .completed]) {
            Text($0 == .incomplete ? "To Do" : "Done")
          }
          segments("Priority", $filters.priority, all: "", values: Array(priorities.dropFirst())) {
            Text($0)
          }
        }
        Section {
          tagsPicker("Project", "+", $filters.project)
          tagsPicker("Context", "@", $filters.context)
          page("Due Date", filters.deadline.rawValue, active: filters.deadline != .all) {
            choices($filters.deadline, all: .all, values: TaskFilters.Deadline.allCases) { $0.rawValue }
          }
        }
        Section {
          page("Sort By", sortName(filters.sort) + (filters.reverse ? " ↑" : " ↓"),
            active: filters.sort != .fileOrder || filters.reverse) {
            ForEach(sorts, id: \.self) { key in
              choice(sortName(key), selected: key == filters.sort, descending: filters.reverse) {
                var next = filters
                next.reverse = next.sort == key && !next.reverse
                next.sort = key
                filters = next
              }
            }
          }
        }
      }
      .listSectionSpacing(.compact)
      .contentMargins(.top, Tokens.fib8, for: .scrollContent)
      .navigationTitle("Filter")
      .navigationBarTitleDisplayMode(.inline)
      .horizontalSheetBar()
      .toolbar {
        ToolbarItem(placement: .topBarTrailing) {
          Button { filters = TaskFilters() } label: {
            HStack(spacing: Tokens.fib5) {
              PixelIcon(.undo, size: Tokens.iconSm)
              Text("Reset").font(.subheadline.weight(.semibold))
            }
            .fixedSize()
          }
          .buttonStyle(.glass)
          .fixedSize()
          .disabled(filters == TaskFilters())
        }
        .sharedBackgroundVisibility(.hidden)
      }
    }
    .tint(.primary)
    .frame(idealWidth: 364, idealHeight: 432)
  }

  private func sortName(_ key: TextKey) -> String {
    switch key {
    case .fileOrder: "File Order"
    case .date: "Created"
    case .dueDate: "Due Date"
    default: text(key: key)
    }
  }

  private func segments<T: Hashable>(_ title: LocalizedStringKey, _ binding: Binding<T>,
    all: T, values: [T], label: @escaping (T) -> Text
  ) -> some View {
    LabeledContent(title) {
      HStack(spacing: Tokens.fib8) {
        Picker(title, selection: Binding<T?>(get: {
          binding.wrappedValue == all ? all : nil
        }, set: { _ in binding.wrappedValue = all })) {
          Text("All").tag(Optional(all))
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
        Picker(title, selection: Binding<T?>(get: {
          binding.wrappedValue == all ? nil : binding.wrappedValue
        }, set: { binding.wrappedValue = $0 ?? all })) {
          ForEach(values, id: \.self) { label($0).tag(Optional($0)) }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
      }
    }
    .listRowInsets(.vertical, Tokens.fib5)
    .listRowInsets(.horizontal, Tokens.fib13)
  }

  private func tagsPicker(_ title: LocalizedStringKey, _ prefix: String, _ value: Binding<String>) -> some View {
    page(title, value.wrappedValue.isEmpty ? "All" : value.wrappedValue, active: !value.wrappedValue.isEmpty) {
      choices(value, all: "", values: tags.filter { $0.hasPrefix(prefix) }) { $0 }
    }
  }

  private func page<Content: View>(_ title: LocalizedStringKey, _ value: String, active: Bool,
    @ViewBuilder content: @escaping () -> Content
  ) -> some View {
    NavigationLink {
      List { content() }
        .listSectionSpacing(.compact)
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .horizontalSheetBar()
    } label: {
      LabeledContent(title) {
        Text(value).lineLimit(2).multilineTextAlignment(.trailing)
          .foregroundStyle(active ? Colors.textLink : .secondary)
          .fontWeight(active ? .semibold : .regular)
      }
    }
  }

  @ViewBuilder private func choices<T: Hashable>(_ binding: Binding<T>, all: T, values: [T],
    name: @escaping (T) -> String
  ) -> some View {
    Section {
      choice("All", selected: binding.wrappedValue == all) { binding.wrappedValue = all }
    }
    Section {
      ForEach(values.filter { $0 != all }, id: \.self) { value in
        choice(name(value), selected: binding.wrappedValue == value) { binding.wrappedValue = value }
      }
    }
  }

  private func choice(_ name: String, selected: Bool, descending: Bool? = nil, action: @escaping () -> Void) -> some View {
    Button(action: action) {
      HStack {
        Image(systemName: "checkmark").opacity(selected ? 1 : 0).accessibilityHidden(true)
        Text(name).multilineTextAlignment(.leading)
        if selected, let descending {
          Spacer()
          Text(descending ? "Descending ↑" : "Ascending ↓").foregroundStyle(.secondary)
        }
      }
    }
    .accessibilityAddTraits(selected ? .isSelected : [])
  }
}
