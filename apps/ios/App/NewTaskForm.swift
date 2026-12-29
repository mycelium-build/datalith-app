import SwiftUI

struct TaskComposerPresented: PreferenceKey {
  static let defaultValue = false
  static func reduce(value: inout Bool, nextValue: () -> Bool) { value = value || nextValue() }
}

struct TaskComposer: View {
  @Environment(\.verticalSizeClass) private var verticalSize
  @Environment(\.dynamicTypeSize) private var textSize
  @Environment(\.colorScheme) private var scheme
  private var stacked: Bool { textSize >= .xxxLarge }
  private var compact: Bool { verticalSize == .compact && !stacked }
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
  @State private var resumeAfterReturn = false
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

  // Alternate themes supply ink for opaque surfaces. Allow for the tint of the glass.
  private func glassInk(_ ink: Color, dark: Color? = nil) -> Color {
    let night = scheme == .dark
    if let theme = Preferences.shared.theme(night), theme.variant.family != "Datalith" {
      return night ? ink.mix(with: .white, by: 0.3) : ink.mix(with: .black, by: 0.1)
    }
    return night ? dark ?? ink : ink
  }

  private var actionInk: Color {
    glassInk(Colors.textSelected, dark: Color(red: 102 / 255, green: 176 / 255, blue: 1))
  }

  private var deleteInk: Color {
    glassInk(Colors.prioAInk, dark: Color(red: 1, green: 122 / 255, blue: 125 / 255))
  }

  private func optionInk(_ priority: String) -> Color {
    priority == "A" ? deleteInk : glassInk(priorityInk(priority))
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
        inputRow
        Group {
          if let option { expanded(option) } else { options }
        }
        .font(.subheadline)
        .buttonStyle(.plain)
        .padding(.horizontal, Tokens.fib8)
        .padding(.bottom, compact ? 0 : Tokens.fib8)
        if draft.editing && !compact {
          Divider().padding(.horizontal, Tokens.fib13)
          fittingRow { actions }
            .padding(.vertical, Tokens.fib5)
        }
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
        .padding(Tokens.fib13)
        .padding(.bottom, calendarBottom)
        .tint(Colors.accent)
      }
    }
    .glassEffect(in: .rect(cornerRadius: compact && option != .due ? Tokens.fib21 : Tokens.fib34))
    .padding(.horizontal, Tokens.fib8)
    .padding(.vertical, compact ? Tokens.fib3 : Tokens.fib8)
    .task(id: option) {
      await Task.yield()
      if !Task.isCancelled { focused = option == .due ? nil : (option?.prefix.isEmpty == false ? .tag : .text) }
    }
    .onChange(of: draft.target?.parent) { _, _ in choose(nil); focused = .text }
  }

  private var inputRow: some View {
    HStack(spacing: Tokens.fib8) {
      Button(action: cancel) {
        PixelIcon(.close).frame(width: Tokens.rowIos, height: Tokens.rowIos)
          .background(Colors.surfaceControl, in: .circle)
      }
      .buttonStyle(.plain)
      .accessibilityLabel("Cancel")
      VStack(alignment: .leading, spacing: Tokens.fib3) {
        Text(caption).font(.footnote.weight(.medium)).lineLimit(2)
          .foregroundStyle(draft.editing ? actionInk : Colors.textMuted)
        field
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      Button { submit(more: false) } label: { PixelIcon(.check) }
        .buttonStyle(RoundControl(.inner, prominent: true))
        .accessibilityLabel("Done")
        .disabled(option == nil && draft.title.isEmpty && !draft.editing)
    }
    .padding(.horizontal, Tokens.fib8)
    .padding(.vertical, compact ? Tokens.fib3 : Tokens.fib8)
  }

  private func fittingRow<Content: View>(@ViewBuilder content: () -> Content) -> some View {
    let row = content()
    return ViewThatFits(in: .horizontal) {
      row
      ScrollView(.horizontal) { row }.scrollIndicators(.hidden)
    }
  }

  private var actions: some View {
    HStack(spacing: Tokens.fib13) {
      Button(action: subtask) {
        Label { Text("Add a Subtask") } icon: { PixelIcon(.plus, size: Tokens.iconSm) }
          .foregroundStyle(actionInk)
          .frame(minHeight: Tokens.rowIos).contentShape(Rectangle())
      }
      Spacer(minLength: 0)
      Button(role: .destructive, action: remove) {
        Label { Text("Delete") } icon: { PixelIcon(.trash, size: Tokens.iconSm) }
          .foregroundStyle(deleteInk)
          .fontWeight(.semibold)
          .frame(minHeight: Tokens.rowIos).contentShape(Rectangle())
      }
    }
    .fixedSize(horizontal: false, vertical: true)
    .buttonStyle(.plain)
    .font(.body.weight(.medium))
    .padding(.horizontal, Tokens.fib21)
  }

  @ViewBuilder private var options: some View {
    if stacked {
      Grid(horizontalSpacing: Tokens.fib8, verticalSpacing: Tokens.fib8) {
        GridRow { optionButton(.priority); optionButton(.due) }
        GridRow { optionButton(.project); optionButton(.context) }
      }
      .dynamicTypeSize(...DynamicTypeSize.accessibility3)
    } else {
      fittingRow {
        HStack(spacing: Tokens.fib8) {
          ForEach(Option.allCases, id: \.self) { optionButton($0) }
          if compact && draft.editing { actions }
        }
      }
    }
  }

  private func optionButton(_ item: Option) -> some View {
    let value = label(item)
    let filled = value != item.rawValue
    let ink = item == .priority ? optionInk(value) : actionInk
    return Button { choose(item) } label: {
      Text(value).font(.subheadline.weight(filled ? .semibold : .regular))
        .foregroundStyle(filled ? ink : Colors.text)
        .lineLimit(1)
        .minimumScaleFactor(0.6)
        .frame(minWidth: Tokens.fib34, minHeight: Tokens.fib34)
        .fixedSize(horizontal: !stacked, vertical: true)
        .frame(maxWidth: .infinity)
    }
    .buttonStyle(.bordered)
    .controlSize(.small)
    .tint(filled ? Colors.accent : Colors.textMuted)
    .accessibilityLabel(item.rawValue)
    .accessibilityValue(filled ? value : "")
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
        .onSubmit {
          let continuing = !draft.editing && option == nil
          submit(more: true)
          guard continuing else { return }
          // UIKit can end editing before SwiftUI publishes the loss of focus.
          if focused == nil { focused = .text }
          else { resumeAfterReturn = true }
        }
        .onChange(of: focused) {
          guard resumeAfterReturn else { return }
          resumeAfterReturn = false
          if focused == nil && option == nil { focused = .text }
        }
        .onChange(of: draft.text) { _, text in
          if !text.isEmpty { resumeAfterReturn = false }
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
        PixelIcon(.chevronLeft, size: Tokens.iconSm).frame(width: Tokens.rowIos, height: Tokens.rowIos)
          .contentShape(Rectangle())
      }.accessibilityLabel("Back to Task")
      fittingRow {
        HStack(spacing: Tokens.fib2) {
          switch item {
          case .priority:
            ForEach(priorities, id: \.self) { value in
              choice(value.isEmpty ? "–" : value, selected: draft.priority == value, ink: optionInk(value)) {
                draft.priority = value
              }
              .accessibilityLabel(value.isEmpty ? "None" : value)
            }
          case .due:
            shortcut("Today", days: 0)
            shortcut("Tomorrow", days: 1)
            shortcut("In 7 Days", days: 7)
            if !draft.due.isEmpty { choice("None", selected: false) { draft.due = "" } }
          case .project, .context:
            tagChoices(item)
          }
        }
      }
    }
    .background(Colors.surfaceControl, in: .capsule)
    .clipShape(Capsule())
  }

  private func choice(_ label: String, selected: Bool, ink: Color? = nil, set: @escaping () -> Void) -> some View {
    Button { set(); choose(nil) } label: {
      Text(label).fontWeight(selected || ink != nil ? .semibold : .regular)
        .foregroundStyle(ink ?? (selected ? actionInk : Colors.text))
        .padding(.horizontal, Tokens.fib8)
        .frame(minWidth: Tokens.rowIos, minHeight: Tokens.rowIos)
        .fixedSize()
        .frame(maxWidth: .infinity)
        .background(selected ? Colors.accent.opacity(0.2) : .clear, in: .capsule)
        .contentShape(Rectangle())
    }
    .accessibilityAddTraits(selected ? .isSelected : [])
  }

  private func shortcut(_ label: String, days: Int) -> some View {
    let day = TaskDate.stamp(Calendar.current.date(byAdding: .day, value: days, to: .now) ?? .now)
    return choice(label, selected: day == draft.due) { draft.due = day }
  }

  private var slug: String {
    query.split(whereSeparator: \.isWhitespace).joined(separator: "-").drop { $0 == "+" || $0 == "@" }.description
  }

  private func tagField(_ item: Option) -> Binding<String> {
    item == .project ? $draft.project : $draft.context
  }

  @ViewBuilder private func tagChoices(_ item: Option) -> some View {
    let value = item.prefix + slug
    let field = tagField(item)
    if !slug.isEmpty && !tags.contains(value) {
      choice("Create \(value)", selected: false, ink: Colors.textLink) { field.wrappedValue = value }
    }
    ForEach(tags.filter { $0.hasPrefix(item.prefix) && (slug.isEmpty || $0.localizedCaseInsensitiveContains(slug)) }, id: \.self) { tag in
      choice(tag, selected: field.wrappedValue == tag) { field.wrappedValue = tag }
    }
    choice("None", selected: field.wrappedValue.isEmpty) { field.wrappedValue = "" }
  }

  private func choose(_ next: Option?) {
    resumeAfterReturn = false
    query = ""
    let duration = next == nil ? 0.38 : 0.42
    withAnimation(reduceMotion ? nil : .timingCurve(0.22, 1.28, 0.36, 1, duration: duration)) { option = next }
  }

  private func submit(more: Bool) {
    if let option {
      if !option.prefix.isEmpty && !slug.isEmpty { tagField(option).wrappedValue = option.prefix + slug }
      choose(nil)
    } else if draft.input != nil || draft.editing {
      save(more)
    }
  }
}
