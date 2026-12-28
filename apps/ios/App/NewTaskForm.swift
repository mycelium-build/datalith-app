import SwiftUI

struct NewTask: Codable, Equatable {
  var text = ""
  var priority = ""
  var due = ""
  var project = ""
  var context = ""

  var input: String? {
    let title = text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !title.isEmpty else { return nil }
    let letter = title.prefixMatch(of: /^\([A-Z]\)\s/)
    let name = String(title.dropFirst(letter?.output.count ?? 0))
    let label = letter.map { String($0.output.dropLast()) } ?? (priority.isEmpty ? "" : "(\(priority))")
    let words = name.split(whereSeparator: \.isWhitespace)
    return [label, TaskDate.today, name,
      words.contains(where: { $0.hasPrefix("+") }) ? "" : project,
      words.contains(where: { $0.hasPrefix("@") }) ? "" : context,
      due.isEmpty || words.contains(where: { $0.hasPrefix("due:") }) ? "" : "due:" + due]
      .filter { !$0.isEmpty }.joined(separator: " ")
  }
}

struct NewTaskForm: View {
  let calendarBottom: CGFloat
  let tags: [String]
  @Binding var draft: NewTask
  let save: (String, Bool) -> Void
  let cancel: () -> Void
  @State private var option: Option?
  @State private var query = ""
  @Namespace private var glass
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  private enum Option: String, CaseIterable {
    case priority = "Priority", due = "Due Date", project = "Project", context = "Context"

    var prefix: String {
      switch self {
      case .project: "+"
      case .context: "@"
      default: ""
      }
    }
  }

  var body: some View {
    VStack(spacing: Tokens.fib8) {
      GlassEffectContainer(spacing: Tokens.fib8) {
        if let option {
          expanded(option).glassEffect().glassEffectID(option, in: glass)
        } else {
          ScrollView(.horizontal) {
            HStack(spacing: Tokens.fib8) {
              ForEach(Option.allCases, id: \.self) { item in
                Button(label(item)) { choose(item) }
                  .buttonStyle(.glass)
                  .glassEffectID(item, in: glass)
              }
            }
          }.scrollIndicators(.hidden).scrollClipDisabled()
        }
      }
      HStack {
        Button(action: cancel) {
          PixelIcon(.close).frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(Rectangle())
        }.accessibilityLabel("Close")
        field.frame(maxWidth: .infinity, alignment: .leading).padding(Tokens.fib13).glassEffect()
        Button { submit(more: false) } label: { PixelIcon(.check) }
          .buttonStyle(.glassProminent).tint(Colors.accent)
          .accessibilityLabel(option == nil ? "Add Task" : "Done")
          .disabled(option == nil && draft.input == nil)
      }
      if option == .due {
        let calendar = TaskCalendar(due: draft.due) { day in
          draft.due = day
          choose(nil)
        }
        .fixedSize(horizontal: false, vertical: true)
        ViewThatFits(in: .vertical) {
          calendar
          ScrollView { calendar }
        }
        .frame(maxWidth: 420)
        .padding(.bottom, calendarBottom)
        .tint(Colors.accent)
      }
    }
    .padding(Tokens.fib13)
  }

  @ViewBuilder private var field: some View {
    if option == .due {
      Text(draft.due.isEmpty ? "Which day?" : TaskDate.short(draft.due))
    } else {
      let prefix = option?.prefix ?? ""
      let tag = !prefix.isEmpty
      HStack {
        if tag { Text(prefix) }
        TaskInput(placeholder: tag ? option?.rawValue ?? "" : "New Task",
          text: tag ? $query : $draft.text, tag: tag) { submit(more: true) }
          .fixedSize(horizontal: false, vertical: true)
      }
    }
  }

  private func label(_ item: Option) -> String {
    let value = switch item {
    case .priority: draft.priority
    case .due: draft.due.isEmpty ? "" : TaskDate.short(draft.due)
    case .project: draft.project
    case .context: draft.context
    }
    return value.isEmpty ? item.rawValue : value
  }

  private func expanded(_ item: Option) -> some View {
    HStack(spacing: 0) {
      Button { choose(nil) } label: {
        PixelIcon(.chevronLeft).frame(width: Tokens.rowIos, height: Tokens.rowIos)
      }.accessibilityLabel("Back to Task")
      ScrollView(.horizontal) {
        HStack(spacing: Tokens.fib13) {
          switch item {
          case .priority:
            ForEach(["", "A", "B", "C", "D", "E"], id: \.self) { value in
              Button(value.isEmpty ? "–" : value) { draft.priority = value; choose(nil) }
                .frame(minWidth: Tokens.fib34)
            }
          case .due:
            Button("Today") { setDay(0) }
            Button("Tomorrow") { setDay(1) }
            Button("In 7 Days") { setDay(7) }
            if !draft.due.isEmpty { Button("None") { draft.due = ""; choose(nil) } }
          case .project, .context:
            tagChoices(item)
          }
        }.padding(.trailing, Tokens.fib13)
      }.scrollIndicators(.hidden)
    }.buttonStyle(.plain)
  }

  private var slug: String {
    query.split(whereSeparator: \.isWhitespace).joined(separator: "-").drop { $0 == "+" || $0 == "@" }.description
  }

  @ViewBuilder private func tagChoices(_ item: Option) -> some View {
    let value = item.prefix + slug
    if !slug.isEmpty && !tags.contains(value) {
      Button("Create \(value)") { setTag(item, value) }.foregroundStyle(Colors.accent)
    }
    ForEach(tags.filter { $0.hasPrefix(item.prefix) && (slug.isEmpty || $0.localizedCaseInsensitiveContains(slug)) }, id: \.self) { tag in
      Button(tag) { setTag(item, tag) }
    }
    Button("None") { setTag(item, "") }
  }

  private func setDay(_ days: Int) {
    draft.due = TaskDate.stamp(Calendar.current.date(byAdding: .day, value: days, to: .now) ?? .now)
    choose(nil)
  }

  private func setTag(_ item: Option, _ tag: String) {
    if item == .project { draft.project = tag } else { draft.context = tag }
    choose(nil)
  }

  private func choose(_ next: Option?) {
    query = ""
    let duration = next == nil ? 0.38 : 0.42
    withAnimation(reduceMotion ? nil : .timingCurve(0.22, 1.28, 0.36, 1, duration: duration)) { option = next }
  }

  private func submit(more: Bool) {
    if let option {
      if !option.prefix.isEmpty && !slug.isEmpty { setTag(option, option.prefix + slug) }
      else { choose(nil) }
    } else if let input = draft.input {
      save(input, more)
    }
  }
}

// Return submits the current line without handing the keyboard back to the system.
private struct TaskInput: UIViewRepresentable {
  let placeholder: String
  @Binding var text: String
  let tag: Bool
  let submit: () -> Void

  func makeCoordinator() -> Coordinator { Coordinator(self) }

  func makeUIView(context: Context) -> UITextField {
    let field = UITextField()
    field.returnKeyType = .next
    field.delegate = context.coordinator
    field.addTarget(context.coordinator, action: #selector(Coordinator.edit), for: .editingChanged)
    field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    DispatchQueue.main.async { field.becomeFirstResponder() }
    return field
  }

  func updateUIView(_ field: UITextField, context: Context) {
    context.coordinator.input = self
    field.placeholder = placeholder
    field.textColor = UIColor(Colors.text)
    field.autocapitalizationType = tag ? .none : .sentences
    field.autocorrectionType = tag ? .no : .default
    if field.markedTextRange == nil && field.text != text { field.text = text }
  }

  final class Coordinator: NSObject, UITextFieldDelegate {
    var input: TaskInput
    init(_ input: TaskInput) { self.input = input }

    @objc func edit(_ field: UITextField) { input.text = field.text ?? "" }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
      input.submit()
      return false
    }
  }
}
