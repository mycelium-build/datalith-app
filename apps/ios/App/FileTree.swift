import SwiftUI

extension EnvironmentValues {
  @Entry var indexingCatalog: MobileCatalog?
}

struct FileTree: View {
  @Environment(\.indexingCatalog) private var catalog
  @Environment(\.accessibilityReduceMotion) private var reduced
  @Environment(\.drawerNotice) private var notice
  @State private var anchor: String?
  @State private var held: [Row]?
  let rows: [Row]
  let downloads: CloudDownloads?
  let bottomInset: CGFloat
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
    ScrollViewReader { reader in
      ScrollView {
        LazyVStack(spacing: 0) {
          ForEach(held ?? rows) { row in
            button(row)
              .transition(reduced ? .opacity : .offset(y: -Tokens.fib8).combined(with: .opacity))
          }
        }
        .scrollTargetLayout()
        .animation(reduced ? nil : Feedback.shift, value: expanded)
        .padding(.horizontal, Tokens.fib8)
      }
      .scrollPosition(id: $anchor, anchor: .top)
      .onScrollPhaseChange { _, phase in
        // A scroll started by the app can end without an idle phase. Only a finger holds the rows.
        if phase == .idle || phase == .animating { held = nil }
        else if held == nil { held = rows }
        if phase != .idle { catalog?.userActivity() }
      }
      .onChange(of: reveal) {
        if let reveal {
          withAnimation(reduced ? nil : Feedback.shift) { reader.scrollTo(reveal) }
        }
      }
    }
    .contentMargins(.bottom, Tokens.barIos + Tokens.fib8, for: .scrollContent)
    .safeAreaBar(edge: .bottom, spacing: 0) {
      HStack(spacing: Tokens.fib8) {
        Button(action: openFolder) {
          HStack(spacing: Tokens.fib8) {
            PixelIcon(.folder)
            Text(folderName).textStyle(.uiStrong).lineLimit(1)
            PixelIcon(.chevronDown, size: Tokens.iconSm)
          }
          .padding(.horizontal, Tokens.fib13)
          .frame(maxWidth: .infinity, minHeight: Tokens.barIos)
          .glassEffect(.regular.interactive())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Switch Vault, \(folderName)")
        Button(action: settings) { PixelIcon(.gear) }
          .buttonStyle(RoundControl(.floating))
          .accessibilityLabel("Settings")
      }
      .padding(Tokens.fib13)
      .padding(.bottom, bottomInset)
    }
    .overlay(alignment: .bottomTrailing) {
      VStack(alignment: .trailing, spacing: Tokens.fib8) {
        notice
        HStack {
          if let downloads, downloads.incomplete {
            DownloadProgress(downloads: downloads)
            Spacer()
          }
          CreateMenu(includeFolder: true)
        }
      }
      .padding(.horizontal, Tokens.fib13)
      .padding(.bottom, bottomInset + Tokens.fib13 + Tokens.barIos + Tokens.fib8)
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

struct DownloadProgress: View {
  let downloads: CloudDownloads

  var body: some View {
    VStack(alignment: .leading, spacing: Tokens.fib2) {
      Text("\(downloads.done) of \(downloads.total) files")
        .textStyle(.uiSecondary).monospacedDigit()
      if downloads.running {
        Button("Cancel") { downloads.cancel() }
      } else {
        Button("Try Again") { downloads.start() }
      }
    }
    .foregroundStyle(Colors.text)
    .padding(.horizontal, Tokens.fib13)
    .padding(.vertical, Tokens.fib8)
    .glassEffect(.regular, in: RoundedRectangle(cornerRadius: Tokens.fib13))
  }
}
