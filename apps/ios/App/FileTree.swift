import SwiftUI

struct FileTree: View {
  @Environment(\.accessibilityReduceMotion) private var reduced
  @Environment(\.drawerNotice) private var notice
  let rows: [Row]
  @Binding var expanded: Set<String>
  let reveal: String?
  let selected: String?
  let pick: (Entry) -> Void
  let folderName: String
  let openFolder: () -> Void
  let settings: () -> Void

  struct Row: Identifiable {
    let entry: Entry
    let depth: Int
    var id: String { entry.path }
  }

  static func rows(in children: [String: [Entry]], expanded: Set<String>) -> [Row] {
    var result: [Row] = []
    func append(_ parent: String, depth: Int) {
      for entry in children[parent, default: []] {
        result.append(Row(entry: entry, depth: depth))
        if expanded.contains(entry.path) { append(entry.path, depth: depth + 1) }
      }
    }
    append("", depth: 0)
    return result
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      ScrollViewReader { reader in
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(rows) { row in
              button(row)
                .transition(reduced ? .opacity : .offset(y: -Tokens.fib8).combined(with: .opacity))
            }
          }
          .animation(reduced ? nil : Feedback.shift, value: rows.map(\.id))
          .padding(.horizontal, Tokens.fib8)
        }
        .onChange(of: reveal) {
          if let reveal {
            withAnimation(reduced ? nil : Feedback.shift) { reader.scrollTo(reveal) }
          }
        }
      }
      .overlay(alignment: .bottom) { notice }
      VStack(alignment: .trailing, spacing: Tokens.fib8) {
        CreateMenu(includeFolder: true)
        HStack {
          Button(action: openFolder) {
            HStack(spacing: Tokens.fib8) {
              PixelIcon(.folder)
              Text(folderName).textStyle(.uiStrong).lineLimit(1)
              PixelIcon(.chevronDown, size: Tokens.iconSm)
            }
            .padding(.horizontal, Tokens.fib13)
            .frame(minHeight: Tokens.rowIos)
            .glassEffect(.regular.interactive())
          }
          .buttonStyle(.plain)
          .accessibilityLabel("Switch Vault, \(folderName)")
          Spacer()
          Button(action: settings) {
            PixelIcon(.gear).frame(width: Tokens.rowIos, height: Tokens.rowIos)
              .glassEffect(.regular.interactive(), in: .circle)
          }
          .buttonStyle(.plain)
          .accessibilityLabel("Settings")
        }
      }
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
    .buttonStyle(TouchStyle())
    .contextMenu {
      FileMenu(entry: entry)
    }
    .accessibilityAddTraits(active ? .isSelected : [])
  }
}
