import SwiftUI

struct Heading: Identifiable {
  let id: Int
  let level: UInt32
  let title: String
}

struct NoteOutline: View {
  let headings: [Heading]
  @Binding var position: ScrollPosition
  let pick: () -> Void

  private var current: Int? {
    guard let paragraph = position.viewID(type: Int.self) else { return headings.first?.id }
    return headings.last { $0.id <= paragraph }?.id ?? headings.first?.id
  }

  var body: some View {
    let selected = current
    if headings.isEmpty {
      Text("No headings").foregroundStyle(Colors.textMuted)
        .padding(.horizontal, Tokens.marginIos)
      Spacer()
    } else {
      let root = headings.map(\.level).min() ?? 1
      ScrollViewReader { proxy in
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(headings) { heading in
              row(heading, root: root, active: heading.id == selected)
            }
          }
        }
        .padding(.horizontal, Tokens.fib8)
        .onChange(of: selected, initial: true) { _, id in
          if let id { proxy.scrollTo(id) }
        }
        .onScrollGeometryChange(for: CGFloat.self) { $0.containerSize.height } action: { old, new in
          if new < old, let selected { proxy.scrollTo(selected) }
        }
      }
    }
  }

  private func row(_ heading: Heading, root: UInt32, active: Bool) -> some View {
    Button {
      position.scrollTo(id: heading.id, anchor: .top)
      pick()
    } label: {
      Text(heading.title)
        .lineLimit(1)
        .padding(.leading, CGFloat(heading.level - root) * Tokens.fib21)
        .padding(.horizontal, Tokens.fib13)
        .frame(maxWidth: .infinity, minHeight: Tokens.rowDrawer, alignment: .leading)
        .foregroundStyle(active ? Colors.textSelected : Colors.text)
        .background(active ? Colors.selection : .clear)
        .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityAddTraits(active ? .isSelected : [])
  }
}

struct DraftOutline: View {
  let draft: NoteDraft
  let catalog: MobileCatalog
  let dismiss: () -> Void
  @State private var headings: [Heading] = []
  @State private var position = ScrollPosition(idType: Int.self)

  var body: some View {
    NoteOutline(headings: headings, position: $position) {
      if let offset = position.viewID(type: Int.self) { draft.jump(offset) }
      dismiss()
    }
    .task(id: draft.source) {
      let text = draft.source
      let path = draft.entry.path
      try? await Task.sleep(for: .milliseconds(150))
      if Task.isCancelled { return }
      let next = await Task.detached {
        catalog.reader(current: path, source: text).headings.map {
          Heading(id: Int($0.position), level: $0.level, title: $0.text)
        }
      }.value
      if !Task.isCancelled { headings = next }
    }
  }
}
