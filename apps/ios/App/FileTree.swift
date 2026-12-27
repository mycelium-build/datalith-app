import SwiftUI

struct FileTree: View {
  let children: [String: [Entry]]
  let selected: String?
  let pick: (Entry) -> Void
  let openFolder: () -> Void

  @State private var expanded: Set<String> = []

  private struct Row: Identifiable {
    let entry: Entry
    let depth: Int
    var id: String { entry.path }
  }

  private func rows(in parent: String, depth: Int) -> [Row] {
    var result: [Row] = []
    for entry in children[parent, default: []] {
      result.append(Row(entry: entry, depth: depth))
      if expanded.contains(entry.path) {
        result += rows(in: entry.path, depth: depth + 1)
      }
    }
    return result
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      Text("Files").textStyle(.noteTitle)
        .padding(.horizontal, Tokens.marginIos)
        .padding(.vertical, Tokens.fib13)
      ScrollView {
        LazyVStack(spacing: 0) {
          ForEach(rows(in: "", depth: 0)) { row in
            button(row)
          }
        }
        .padding(.horizontal, Tokens.fib8)
      }
      Button("Open Folder", action: openFolder)
        .buttonStyle(.glass)
        .padding(Tokens.fib13)
    }
    .foregroundStyle(Colors.text)
  }

  private func button(_ row: Row) -> some View {
    let entry = row.entry
    let active = selected == entry.path
    let isOpen = expanded.contains(entry.path)
    return Button {
      if !entry.folder {
        pick(entry)
      } else if isOpen {
        expanded.remove(entry.path)
      } else {
        expanded.insert(entry.path)
      }
    } label: {
      HStack(spacing: Tokens.fib13) {
        PixelIcon(isOpen ? .folderOpen : Icon(rawValue: entry.icon) ?? .file)
        Text(entry.title).lineLimit(1).truncationMode(.middle)
      }
      .padding(.leading, CGFloat(min(row.depth, 6)) * Tokens.fib21)
      .padding(.horizontal, Tokens.fib8)
      .frame(maxWidth: .infinity, minHeight: Tokens.rowDrawer, alignment: .leading)
      .foregroundStyle(active ? Colors.textSelected : Colors.text)
      .background(active ? Colors.selection : .clear)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityAddTraits(active ? .isSelected : [])
  }
}
