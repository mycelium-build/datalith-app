import SwiftUI

extension UndoOption {
  var obstacle: String? {
    if let occupiedPath { return text(key: .occupiedPath) + occupiedPath }
    if let missingParent { return text(key: .missingParent) + missingParent }
    return nil
  }
}

enum FileOperation {
  case create(TextKey, String, String)
  case rename(Entry, String)
  case move(Entry, String)
  case duplicate(Entry)
  case delete(Entry)
  case restore(String)

  func apply(to core: MobileVault, catalog: MobileCatalog) throws -> (String?, [String]) {
    switch self {
    case .create(let kind, let parent, let name):
      var candidate = name
      if kind == .newNote {
        let used = Set(
          try core.entries().filter { $0.parent == parent }.map { $0.title.lowercased() })
        var n = 2
        while used.contains(candidate.lowercased()) {
          candidate = name + " " + String(n)
          n += 1
        }
      }
      return (try core.createItem(parent: parent, kind: kind, name: candidate), [])
    case .rename(let entry, let name):
      let result = try catalog.renameItem(path: entry.path, name: name)
      return (result.path, result.failed)
    case .move(let entry, let parent):
      let result = try catalog.moveItem(path: entry.path, parent: parent)
      return (result.path, result.failed)
    case .duplicate(let entry): return (try catalog.duplicate(path: entry.path), [])
    case .delete(let entry):
      try catalog.deleteItem(path: entry.path)
      return (nil, [])
    case .restore(let id): return (try catalog.undoDeleteById(id: id), [])
    }
  }
}

struct MoveSheet: View {
  @Environment(Vault.self) var vault
  @Environment(\.dismiss) var dismiss
  @Environment(\.colors) var colors
  let entry: Entry
  @State private var filter = ""
  @State private var parent: String?

  var body: some View {
    let folders = vault.entries.filter {
      $0.folder && $0.path != entry.path && !$0.path.hasPrefix(entry.path + "/")
    }
    NavigationStack {
      List(
        ([""] + folders.map(\.path)).filter {
          filter.isEmpty || ($0.isEmpty ? vault.name : $0).localizedStandardContains(filter)
        }, id: \.self
      ) { path in
        Button {
          parent = path
        } label: {
          HStack {
            Pixel("folder")
            Text(path.isEmpty ? vault.name : path)
            Spacer()
            if parent == path { Pixel("check").foregroundStyle(Color(rgba: colors.accent)) }
          }
        }.disabled(entry.parent == path).accessibilityAddTraits(parent == path ? .isSelected : [])
          .listRowBackground(Color(rgba: colors.surface))
      }.listStyle(.plain).scrollContentBackground(.hidden).themedSurface()
        .searchable(text: $filter, prompt: text(key: .filterFolders))
        .navigationTitle(text(key: .moveTo)).navigationBarTitleDisplayMode(.inline)
        .toolbar {
          ToolbarItem(placement: .cancellationAction) { Button(text(key: .cancel)) { dismiss() } }
          ToolbarItem(placement: .confirmationAction) {
            Button(text(key: .move)) {
              if let parent {
                dismiss()
                vault.perform(.move(entry, parent))
              }
            }.disabled(parent == nil).tint(Color(rgba: colors.accent))
          }
        }
    }
  }
}

extension Entry: Identifiable {
  public var id: String { path }
}
