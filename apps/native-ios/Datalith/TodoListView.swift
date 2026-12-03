import SwiftUI

struct TodoListView: View {
  let model: AppModel
  @Bindable var state: TodoPresentation
  @Environment(\.dynamicTypeSize) private var size
  @ScaledMetric private var checkboxSize: CGFloat = 17
  /// The line of the task at the top: where the visit is left, for ← → and relaunch.
  @State private var top: UInt64?

  var body: some View {
    let page = todoPage(source: model.source, query: state.query)
    GeometryReader { geometry in
      VStack(alignment: .leading, spacing: 0) {
        let fraction = CGFloat(page.completed) / CGFloat(max(1, page.total))
        Theme.border.frame(height: 6).overlay(alignment: .leading) {
          Color(uiColor: Theme.success).frame(width: geometry.size.width * fraction)
        }.accessibilityRepresentation {
          ProgressView(value: Double(fraction)).accessibilityLabel("Completed tasks")
            .accessibilityValue("\(page.completed) of \(page.total)")
        }
        if page.errors > 0 {
          Text("\(page.errors) line(s) failed to parse").padding(8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .foregroundStyle(
              Color(
                uiColor: Theme.ui(
                  "warning.foreground", fallback: Theme.ui("primary.foreground", fallback: .white)))
            )
            .background(Color(uiColor: Theme.warning))
        }
        if state.active { chips }
        ScrollView {
          LazyVStack(alignment: .leading, spacing: 0) {
            if page.rows.isEmpty {
              VStack(spacing: 8) {
                Pixel("inbox", points: 32)
                Text("No tasks to display").multilineTextAlignment(.center)
              }.foregroundStyle(Theme.muted).padding().frame(maxWidth: .infinity)
            }
            ForEach(page.rows, id: \.line) { row in
              VStack(alignment: .leading, spacing: 0) {
                task(row, width: geometry.size.width)
                Theme.border.opacity(0.3).frame(height: 1)
              }
            }
          }
          .scrollTargetLayout()
        }
        .scrollPosition(id: $top, anchor: .top)
        .onScrollPhaseChange { _, phase in
          guard phase == .idle, let top else { return }
          model.report(model.visit, ViewPosition(encoded: Self.encode(top)))
        }
        .onAppear { top = model.position(of: model.visit).flatMap(Self.decode) }
        .scrollDismissesKeyboard(.immediately)
        if model.todoWritable {
          AddTodoField(state: state) { text in state.apply(.add(text: text), to: model) != nil }
            .frame(height: max(44, ThemeFonts.ui(.interface).lineHeight + 14))
            .padding(.horizontal, 12).padding(.bottom, 4)
        }
      }
    }
    .paneSheet(
      item: $state.sheet,
      onDismiss: {
        if state.draft != nil {
          state.save(model)
          state.draft = nil
        }
      }
    ) { sheet in
      Group {
        switch sheet {
        case .filters: TodoFilterSheet(state: state)
        case .task:
          if let draft = state.draft {
            TodoTaskSheet(model: model, state: state, draft: draft).id(draft.original.line)
          }
        }
      }.presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
    }
  }

  /// This shell's encoding of where a todo list is left: the line of its top task.
  static func encode(_ line: UInt64) -> String { "todo:\(line)" }

  static func decode(_ position: ViewPosition) -> UInt64? {
    position.encoded.hasPrefix("todo:") ? UInt64(position.encoded.dropFirst(5)) : nil
  }

  private func pill(_ text: String, priority: Color? = nil) -> some View {
    let color = priority ?? Theme.muted
    return Text(text).themeFont(.interface, .caption1).fontWeight(priority == nil ? .regular : .bold).foregroundStyle(color)
      .fixedSize(horizontal: false, vertical: true)
      .padding(.horizontal, 6).padding(.vertical, 3)
      .background(
        color.opacity(priority == nil ? 0.1 : 0.15), in: RoundedRectangle(cornerRadius: 4))
  }
  private func chip(_ label: String, clear: @escaping () -> Void) -> some View {
    Button(action: clear) {
      HStack(spacing: 4) {
        Text(label)
        Pixel("close")
      }.padding(.horizontal, 8).padding(.vertical, 4)
        .background(Theme.accent.opacity(0.15), in: RoundedRectangle(cornerRadius: 4))
        .frame(minHeight: 44)
    }.buttonStyle(.plain).accessibilityLabel("Clear " + label)
  }
  private var chips: some View {
    ScrollView(.horizontal) {
      HStack {
        ForEach(state.query.tags, id: \.self) { tag in
          chip(tag) { state.query.tags.removeAll { $0 == tag } }
        }
        if state.query.filter != .all {
          chip(state.query.filter.label) { state.query.filter = .all }
        }
        if !state.query.search.isEmpty { chip(state.query.search) { state.query.search = "" } }
        if state.query.sort != .date { chip(state.query.sort.label) { state.query.sort = .date } }
        if state.query.descending { chip("Descending") { state.query.descending = false } }
      }.padding(.horizontal, 12)
    }.scrollIndicators(.hidden)
  }

  private func task(_ row: TodoRow, width: CGFloat) -> some View {
    let wide = width >= 480 && !size.isAccessibilitySize
    let indent = min(CGFloat(row.depth) * 20, max(0, width - 260))
    let layout =
      wide
      ? AnyLayout(HStackLayout(alignment: .top))
      : AnyLayout(VStackLayout(alignment: .leading, spacing: 0))
    return HStack(alignment: .top, spacing: 0) {
      if row.hasChildren {
        Button {
          guard !model.rowTouchMoved else { return }
          state.toggle(row.line)
        } label: {
          Pixel(state.query.collapsed.contains(row.line) ? "chevron-right" : "chevron-down")
            .frame(width: 44, height: 44).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityLabel("Subtasks")
          .accessibilityValue(state.query.collapsed.contains(row.line) ? "Collapsed" : "Expanded")
      } else {
        Color.clear.frame(width: 44, height: 1).accessibilityHidden(true)
      }
      Button {
        guard !model.rowTouchMoved else { return }
          state.apply(.toggle(line: row.line), to: model)
      } label: {
        TaskCheckbox(checked: row.completed, size: checkboxSize)
          .frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
      }.buttonStyle(.plain).disabled(!model.todoWritable)
        .accessibilityLabel(row.completed ? "Mark incomplete" : "Complete")
        .accessibilityValue(row.description).accessibilityIdentifier("todo.check.\(row.line)")
      layout {
        Button {
          if !model.rowTouchMoved { state.open(row, source: model.source) }
        } label: {
          let heading =
            size.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 3))
            : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 6))
          heading {
            if let p = row.priority {
              pill("(\(p))", priority: row.completed ? Theme.muted : priorityColor(p))
            }
            Text(row.description).foregroundStyle(row.completed ? Theme.muted : Theme.ink)
              .fixedSize(horizontal: false, vertical: true)
          }.frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).contentShape(Rectangle())
        }.buttonStyle(.plain).pointerHighlight().accessibilityIdentifier("todo.row.\(row.line)")
        if row.date != nil || !row.tags.isEmpty {
          TodoWrap {
            if let date = row.date {
              Text(date).themeFont(.interface, .caption1).foregroundStyle(Theme.muted)
                .onTapGesture { if !model.rowTouchMoved { state.open(row, source: model.source) } }
            }
            ForEach(row.tags, id: \.self) { tag in
              Button {
                guard !model.rowTouchMoved else { return }
          if !state.query.tags.contains(tag) { state.query.tags.append(tag) }
              } label: {
                pill(tag).frame(minHeight: 44).contentShape(Rectangle())
              }.buttonStyle(.plain)
            }
          }.frame(maxWidth: wide ? 180 : .infinity, alignment: wide ? .trailing : .leading)
        }
      }
    }.padding(.leading, 6 + indent).padding(.trailing, 12)
      .padding(.vertical, 3).multilineTextAlignment(.leading)
      .background {
        Color.clear.contentShape(Rectangle()).onTapGesture { if !model.rowTouchMoved { state.open(row, source: model.source) } }
          .accessibilityHidden(true)
      }
  }
}

// Lay chips out at their natural width, wrapping both rows and long individual tokens.
struct TodoWrap: Layout {
  var spacing: CGFloat = 5
  func placement(_ width: CGFloat, _ subviews: Subviews) -> ([CGRect], CGSize) {
    var boxes: [CGRect] = []
    var x: CGFloat = 0
    var y: CGFloat = 0
    var height: CGFloat = 0
    var used: CGFloat = 0
    for view in subviews {
      let natural = view.sizeThatFits(.unspecified)
      let size = view.sizeThatFits(ProposedViewSize(width: min(natural.width, width), height: nil))
      if x > 0 && x + size.width > width {
        x = 0
        y += height + spacing
        height = 0
      }
      boxes.append(CGRect(origin: CGPoint(x: x, y: y), size: size))
      used = max(used, x + size.width)
      x += size.width + spacing
      height = max(height, size.height)
    }
    return (boxes, CGSize(width: used, height: y + height))
  }
  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    placement(proposal.width ?? .greatestFiniteMagnitude, subviews).1
  }
  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    for (view, rect) in zip(subviews, placement(bounds.width + 0.01, subviews).0) {
      view.place(
        at: CGPoint(x: bounds.minX + rect.minX, y: bounds.minY + rect.minY),
        proposal: ProposedViewSize(rect.size))
    }
  }
}

private struct AddTodoField: UIViewRepresentable {
  let state: TodoPresentation
  let submit: (String) -> Bool
  final class Coordinator: NSObject, UITextFieldDelegate {
    var owner: AddTodoField
    var request: Int
    init(_ owner: AddTodoField) {
      self.owner = owner
      request = owner.state.focusAdd
    }
    func textFieldShouldReturn(_ field: UITextField) -> Bool {
      if let text = field.text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
        owner.submit(text)
      {
        field.text = ""
      }
      return false
    }
    func textFieldDidBeginEditing(_ textField: UITextField) { owner.state.addFocused = true }
    func textFieldDidEndEditing(_ textField: UITextField) { owner.state.addFocused = false }
  }
  func makeCoordinator() -> Coordinator { Coordinator(self) }
  func makeUIView(context: Context) -> UITextField {
    let field = UITextField()
    field.borderStyle = .roundedRect
    field.placeholder = "Add a task…"
    field.accessibilityIdentifier = "todoAdd"
    field.adjustsFontForContentSizeCategory = true
    field.returnKeyType = .next
    field.delegate = context.coordinator
    return field
  }
  func updateUIView(_ field: UITextField, context: Context) {
    field.font = ThemeFonts.ui(.interface, traits: field.traitCollection)
    field.backgroundColor = UIColor(Theme.mutedSurface)
    field.textColor = UIColor(Theme.ink)
    context.coordinator.owner = self
    if context.coordinator.request != state.focusAdd {
      context.coordinator.request = state.focusAdd
      field.becomeFirstResponder()
    }
  }
}
