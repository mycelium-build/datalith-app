import SwiftUI

struct TaskComposerPresented: PreferenceKey {
  static let defaultValue = false
  static func reduce(value: inout Bool, nextValue: () -> Bool) { value = value || nextValue() }
}

struct TaskComposer: View {
  @Environment(\.verticalSizeClass) private var verticalSize
  private var compact: Bool { verticalSize == .compact }
  let calendarBottom: CGFloat
  let tags: [String]
  @Binding var draft: NewTask
  let save: (Bool) -> Void
  let cancel: () -> Void
  let subtask: () -> Void
  let remove: () -> Void
  @State private var option: Option?
  @State private var query = ""
  private enum Field { case text, tag }
  @FocusState private var focused: Field?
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

  private var caption: String {
    if let option { return option.rawValue }
    if let parent = draft.target?.parent { return "Subtask of “\(parent)”" }
    return draft.editing ? "Edit Task" : "New Task"
  }

  var body: some View {
    VStack(spacing: 0) {
      let bar = compact ? AnyLayout(HStackLayout(spacing: 0)) : AnyLayout(VStackLayout(spacing: 0))
      bar {
        HStack(spacing: Tokens.fib8) {
          Button(action: cancel) { PixelIcon(.close).frame(width: Tokens.rowIos, height: Tokens.rowIos) }
            .accessibilityLabel("Cancel")
          VStack(alignment: .leading, spacing: Tokens.fib3) {
            Text(caption).font(.caption).foregroundStyle(.secondary).lineLimit(2)
            field
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          Button { submit(more: false) } label: { PixelIcon(.check) }
            .buttonStyle(.glassProminent).buttonBorderShape(.circle).controlSize(.large).tint(Colors.accent)
            .accessibilityLabel("Done")
            .disabled(option == nil && draft.title.isEmpty && !draft.editing)
        }
        .padding(.horizontal, Tokens.fib8)
        .padding(.vertical, compact ? Tokens.fib3 : 0)
        .padding(.top, compact ? 0 : Tokens.fib8)
        if let option { expanded(option) } else { options }
        if draft.editing && !compact {
          Divider()
          ScrollView(.horizontal) { actions }.scrollIndicators(.hidden)
        }
      }
      .glassEffect(in: .rect(cornerRadius: Tokens.fib21))
      .padding(.horizontal, Tokens.fib8)
      .padding(.vertical, compact ? Tokens.fib3 : Tokens.fib8)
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
        .background(Colors.surface)
      }
    }
    .task(id: option) {
      await Task.yield()
      if !Task.isCancelled { focused = option == .due ? nil : (option?.prefix.isEmpty == false ? .tag : .text) }
    }
    .onChange(of: draft.target?.parent) { _, _ in choose(nil); focused = .text }
  }

  private var actions: some View {
    HStack(spacing: Tokens.fib21) {
      Button(action: subtask) { Label { Text("Add a Subtask") } icon: { PixelIcon(.plus, size: Tokens.iconSm) } }
      Button(role: .destructive, action: remove) {
        Label { Text("Delete") } icon: { PixelIcon(.trash, size: Tokens.iconMd) }
      }.foregroundStyle(Colors.danger)
    }
    .font(.subheadline.weight(.medium))
    .padding(.horizontal, Tokens.fib21)
    .frame(minHeight: Tokens.rowIos)
  }

  private var options: some View {
    ScrollView(.horizontal) {
      HStack(spacing: Tokens.fib5) {
        ForEach(Option.allCases, id: \.self) { item in
          let value = label(item)
          Button(value) { choose(item) }
            .font(.subheadline)
            .buttonStyle(.bordered)
            .controlSize(.small)
            .tint(value == item.rawValue ? Colors.textMuted : Colors.accent)
            .fixedSize()
            .accessibilityLabel(item.rawValue)
            .accessibilityValue(value == item.rawValue ? "" : value)
        }
        if compact && draft.editing { actions }
      }
      .padding(.horizontal, Tokens.fib13)
      .frame(minHeight: Tokens.rowIos)
    }
    .scrollIndicators(.hidden)
  }

  @ViewBuilder private var field: some View {
    if option == .due {
      Text(draft.due.isEmpty ? "Choose a day" : TaskDate.short(draft.due))
    } else if let option, !option.prefix.isEmpty {
      HStack {
        Text(option.prefix)
        TextField(option.rawValue, text: $query).focused($focused, equals: .tag)
          .autocorrectionDisabled().textInputAutocapitalization(.never)
          .onSubmit { submit(more: true) }
      }
    } else {
      TextField(caption, text: $draft.text, prompt: Text(""), axis: .vertical)
        .lineLimit(1...(compact ? 1 : 3))
        .focused($focused, equals: .text)
        .submitLabel(.next)
        .onSubmit { submit(more: true) }
        .onChange(of: draft.text) { _, text in
          guard text.contains(where: \.isNewline) else { return }
          draft.text = text.split(whereSeparator: \.isNewline).joined(separator: " ")
          if text.last?.isNewline == true { submit(more: true) }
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
            ForEach(priorities, id: \.self) { value in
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
    } else if draft.input != nil || draft.editing {
      save(more)
    }
  }
}
