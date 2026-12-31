import SwiftUI

let priorities = ["", "A", "B", "C", "D", "E"]

func priorityInk(_ priority: String) -> Color {
  switch priority {
  case "A": Colors.prioAInk
  case "B": Colors.prioBInk
  case "C": Colors.prioCInk
  case "D": Colors.prioDInk
  case "E": Colors.prioEInk
  default: Colors.prioNone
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

extension View {
  func filterForm(_ title: LocalizedStringKey, active: Bool, reset: @escaping () -> Void) -> some View {
    self
      .scrollContentBackground(.hidden)
      .background(Colors.surface)
      .listSectionSpacing(.compact)
      .contentMargins(.top, Tokens.fib8, for: .scrollContent)
      .navigationTitle(title)
      .navigationBarTitleDisplayMode(.inline)
      .horizontalSheetBar()
      .toolbar {
        ToolbarItem(placement: .topBarTrailing) {
          Button(action: reset) {
            HStack(spacing: Tokens.fib5) {
              PixelIcon(.undo, size: Tokens.iconSm)
              Text("Reset").font(.subheadline.weight(.semibold))
            }
            .fixedSize()
          }
          .buttonStyle(.glass)
          .fixedSize()
          .disabled(!active)
        }
        .sharedBackgroundVisibility(.hidden)
      }
  }
}

struct FilterTasks: View {
  @Environment(\.displayScale) private var scale
  @Environment(\.colorScheme) private var scheme
  @Binding var filters: TaskFilters
  let tags: [String]
  private let sorts: [TextKey] = [.fileOrder, .priority, .date, .dueDate, .description, .project, .context]
  private var card: Color? { scheme == .light ? Colors.surfaceControl : nil }

  var body: some View {
    NavigationStack {
      Form {
        Section {
          segments("Show", $filters.status, all: .all, values: [.incomplete, .completed]) {
            Text($0 == .incomplete ? "To Do" : "Done")
          }
          segments("Priority", $filters.priority, all: "", values: Array(priorities.dropFirst())) {
            priorityLetter($0)
          }
        }
        .listRowBackground(card)
        Section {
          tagsPicker("Project", "+", $filters.project)
          tagsPicker("Context", "@", $filters.context)
          page("Due Date", filters.deadline.rawValue, active: filters.deadline != .all) {
            choices($filters.deadline, all: .all, values: TaskFilters.Deadline.allCases) { $0.rawValue }
          }
        }
        .listRowBackground(card)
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
        .listRowBackground(card)
      }
      .filterForm("Filter", active: filters != TaskFilters()) { filters = TaskFilters() }
    }
    .tint(.primary)
    .frame(idealWidth: 364)
    .presentationBackground(Colors.surface)
  }

  private func sortName(_ key: TextKey) -> String {
    switch key {
    case .fileOrder: "File Order"
    case .date: "Created"
    case .dueDate: "Due Date"
    default: text(key: key)
    }
  }

  // Segmented pickers discard the foreground style of a text label.
  private func priorityLetter(_ value: String) -> some View {
    let letter = Text(value).font(.subheadline.weight(.semibold))
      .foregroundStyle(priorityInk(value)).environment(\.colorScheme, scheme)
    let renderer = ImageRenderer(content: letter)
    renderer.scale = scale
    return Group {
      if let image = renderer.uiImage {
        Image(uiImage: image.withRenderingMode(.alwaysOriginal)).accessibilityLabel(value)
      } else {
        Text(value)
      }
    }
  }

  private func segments<T: Hashable, Label: View>(_ title: LocalizedStringKey, _ binding: Binding<T>,
    all: T, values: [T], @ViewBuilder label: @escaping (T) -> Label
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
        .frame(width: Tokens.rowIos)
        Picker(title, selection: Binding<T?>(get: {
          binding.wrappedValue == all ? nil : binding.wrappedValue
        }, set: { binding.wrappedValue = $0 ?? all })) {
          ForEach(values, id: \.self) { label($0).tag(Optional($0)) }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .frame(maxWidth: 5 * Tokens.fib34)
      }
    }
    .listRowInsets(.vertical, Tokens.fib5)
    .listRowInsets(.horizontal, Tokens.marginIos)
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
          .foregroundStyle(active ? Colors.textSelected : Colors.textMuted)
          .fontWeight(active ? .semibold : .regular)
      }
    }
    .listRowInsets(.horizontal, Tokens.marginIos)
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
        PixelIcon(.check).opacity(selected ? 1 : 0).accessibilityHidden(true)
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

struct TaskLine: View {
  @Environment(\.dynamicTypeSize) private var textSize
  @ScaledMetric(relativeTo: .body) private var box = Tokens.checkbox
  private var stacked: Bool { textSize >= .xxxLarge }

  let row: TaskRow
  let collapsed: Bool
  let toggle: () -> Void
  let edit: () -> Void
  let fold: () -> Void

  var body: some View {
    HStack(alignment: .top, spacing: 0) {
      Button(action: toggle) {
        CheckMark(checked: row.done, size: stacked ? box : Tokens.checkbox)
          .frame(minWidth: Tokens.rowIos, minHeight: Tokens.rowIos).contentShape(Rectangle())
      }
      .accessibilityLabel(row.done ? "Reopen Task" : "Complete Task")
      .padding(.trailing, stacked ? Tokens.fib8 : 0)
      Button(action: edit) {
        HStack(alignment: .top, spacing: Tokens.fib8) {
          if !row.priority.isEmpty { Text(row.priority).textStyle(.uiStrong).foregroundStyle(priorityInk(row.priority)) }
          VStack(alignment: .leading, spacing: Tokens.fib3) {
            Text(row.description).textStyle(.body).strikethrough(row.done)
              .foregroundStyle(row.done ? Colors.textMuted : Colors.text)
            if !row.tags.isEmpty { Text(row.tags).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted) }
            if stacked { dates }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          if !stacked { dates }
        }
        .multilineTextAlignment(.leading).padding(.vertical, Tokens.fib13)
        .frame(minHeight: Tokens.rowRecent, alignment: .top)
        .contentShape(Rectangle())
      }
      if row.hasChildren {
        Button(action: fold) {
          PixelIcon(collapsed ? .chevronRight : .chevronDown, size: Tokens.iconSm)
            .frame(width: Tokens.rowIos, height: Tokens.rowIos)
        }.accessibilityLabel(collapsed ? "Show Subtasks" : "Hide Subtasks")
      }
    }
    .buttonStyle(TouchStyle())
    .overlay(alignment: .top) { Colors.hairline.frame(height: Tokens.borderWidth) }
    .animation(UIAccessibility.isReduceMotionEnabled ? nil : Feedback.quick, value: row.done)
    .padding(.leading, CGFloat(min(4, row.depth)) * Tokens.fib21)
  }

  private var dates: some View {
    VStack(alignment: stacked ? .leading : .trailing, spacing: Tokens.fib3) {
      if !row.due.isEmpty {
        Text(TaskDate.short(row.due)).textStyle(.uiSecondary)
          .foregroundStyle(!row.done && row.due < TaskDate.today ? Colors.prioAInk : Colors.text)
      }
      if !row.date.isEmpty {
        Text("created \(TaskDate.short(row.date))").textStyle(.caption).foregroundStyle(Colors.textMuted)
      }
    }.fixedSize(horizontal: !stacked, vertical: stacked)
  }
}
