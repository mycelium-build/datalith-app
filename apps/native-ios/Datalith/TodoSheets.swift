import SwiftUI

/// A task's sheet: its description (as typed, kept by the core until the sheet closes), its
/// priority (⌥↑ ⌥↓ step it, as on the desktop), its creation date, then the core's actions.
struct TaskForm: View {
  let task: TodoTaskView
  let dispatch: (Action) -> Void
  @State private var text = String()
  @FocusState private var focused: Bool
  private static let formatter: DateFormatter = {
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.calendar = Calendar(identifier: .gregorian)
    f.dateFormat = "yyyy-MM-dd"
    return f
  }()

  private func edit(_ change: TodoEdit) { dispatch(.todoTaskEdited(edit: change)) }

  var body: some View {
    ThemedForm {
      themedSection(task.descriptionLabel) {
        TextField(task.descriptionLabel, text: $text, axis: .vertical)
          .focused($focused).accessibilityIdentifier("todo.description")
          .onChange(of: text) { if text != task.description { edit(.text(text: text)) } }
      }
      Section {
        TodoWrap {
          ForEach(task.priorities, id: \.label) { choice in
            let color = choice.tint.map(Self.color) ?? Theme.muted
            Button {
              edit(.priority(priority: choice.priority))
            } label: {
              Text(choice.label).foregroundStyle(color).padding(.horizontal, 8).padding(.vertical, 4)
                .background(
                  color.opacity(choice.selected ? 0.25 : 0.1), in: RoundedRectangle(cornerRadius: 4)
                )
                .overlay {
                  if choice.selected { RoundedRectangle(cornerRadius: 4).stroke(color, lineWidth: 2) }
                }
                .frame(minWidth: 44, minHeight: 44)
            }.buttonStyle(.plain).accessibilityAddTraits(choice.selected ? .isSelected : [])
              .accessibilityIdentifier("todo.priority." + (choice.priority ?? "none"))
          }
        }
      } header: {
        // The priority's title, with its steps (⌥↑ ⌥↓, the core's `TodoTask` scope, as on the
        // desktop) beside it, so the sheet keeps its height.
        HStack(spacing: 4) {
          Text(task.priorityLabel).themeFont(.headings, .footnote).foregroundStyle(Theme.muted)
          Spacer(minLength: 0)
          ForEach(Keys.scope(.todoTask), id: \.self) { shortcut in
            let up = shortcut.id == .priorityUp
            Button { edit(.priorityStep(up: up)) } label: {
              Pixel((up ? IconId.arrowUp : IconId.arrowDown).assetName).foregroundStyle(Theme.accent)
                .frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
                // A 44-point target that does not make the title taller.
                .padding(.vertical, -15)
            }
            .buttonStyle(.borderless)
            .keyboardShortcut(shortcut.keyEquivalent, modifiers: shortcut.modifiers)
            .accessibilityLabel(up ? task.priorityUp : task.priorityDown)
            .accessibilityIdentifier(up ? "todo.priority.up" : "todo.priority.down")
          }
        }
      }
      themedSection(task.dateLabel) {
        if let date = task.date {
          DatePicker(
            task.dateLabel,
            selection: Binding(
              get: { Self.formatter.date(from: date) ?? Date() },
              set: { edit(.date(date: Self.formatter.string(from: $0))) }),
            displayedComponents: .date
          )
          .datePickerStyle(.compact).labelsHidden()
          Button(task.clearDate) { edit(.date(date: nil)) }
        } else {
          Button(task.setDate) { edit(.date(date: Self.formatter.string(from: Date()))) }
        }
      }
      // The task's actions together, under its date, as one group of rows.
      if !task.actions.items.isEmpty {
        Section {
          ForEach(task.actions.items, id: \.key) { item in ItemRow(item: item, dispatch: dispatch) }
        }
      }
    }
    .listSectionSpacing(.compact)
    .accessibilityIdentifier("todo.taskForm").scrollDismissesKeyboard(.immediately)
    .disabled(!task.editable).tint(Theme.accent)
    .onAppear {
      text = task.description
      focused = task.focus
    }
  }

  private static func color(_ rgb: UInt32) -> Color {
    Color(
      red: Double(rgb >> 16) / 255, green: Double((rgb >> 8) & 255) / 255,
      blue: Double(rgb & 255) / 255)
  }
}
