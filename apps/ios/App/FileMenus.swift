import SwiftUI

enum FileCommand {
  case create(String, TextKey)
  case rename(Entry)
  case move(Entry)
  case duplicate(Entry)
  case newTab(Entry)
  case copyPath(Entry)
  case copyLink(Entry)
  case share(Entry)
  case delete(Entry)
  case toggle(Entry, String, UInt32)
  case readOnly
  case notice(String)
  case copyCode(String)
  case copyDestination(URL)
  case openInTab(URL)
}

// One object for the whole life of a vault: a new list of files must not redraw every paragraph that has a command.
@MainActor final class FileCommands {
  fileprivate(set) var readOnly = false
  fileprivate(set) var perform: (FileCommand) -> Void = { _ in }

  func update(readOnly: Bool, perform: @escaping (FileCommand) -> Void) -> FileCommands {
    self.readOnly = readOnly
    self.perform = perform
    return self
  }
}

extension EnvironmentValues {
  @Entry var fileTitleWidth: CGFloat = 0
  @Entry var fileCommands: FileCommands?
}

extension Entry {
  var displayTitle: String {
    switch icon {
    case "base", "todo": (title as NSString).deletingPathExtension
    default: title
    }
  }
}

struct FileTitle: View {
  @Environment(\.fileTitleWidth) private var width
  @Environment(\.dynamicTypeSize) private var size
  let entry: Entry
  var spacing: CGFloat = Tokens.fib13
  var inBar = true
  var inContent = true

  @Environment(\.readingMarks) private var marks

  private var fitsToolbar: Bool {
    guard width > 0 else { return false }
    let font = TypeStyle.noteTitle.uiFont(at: size)
    let label = (entry.displayTitle as NSString).size(withAttributes: [.font: font])
    return label.height <= Tokens.rowIos && label.width + Tokens.iconSm + Tokens.fib8 < width
  }

  var body: some View {
    if fitsToolbar {
      if inBar {
        Color.clear.frame(height: 0)
          .toolbar {
            ToolbarItem(placement: .topBarLeading) { menu.fixedSize() }
              .sharedBackgroundVisibility(.hidden)
          }
      }
    } else if inContent {
      menu.padding(.bottom, spacing)
    }
  }

  private var menu: some View {
    Menu {
      FileMenu(entry: entry)
    } label: {
      HStack(spacing: Tokens.fib8) {
        Text(marks.text(entry.displayTitle)).textStyle(.noteTitle).multilineTextAlignment(.leading)
        PixelIcon(.chevronDown, size: Tokens.iconSm).foregroundStyle(Colors.textMuted)
      }
      .foregroundStyle(Colors.text)
    }
    .buttonStyle(.plain)
  }
}

struct FileMenu: View {
  let entry: Entry
  @Environment(\.fileCommands) private var commands

  var body: some View {
    if let commands {
      if !commands.readOnly {
        ControlGroup {
          item("Rename", .pen, .rename(entry))
          item("Move", .move, .move(entry))
          item("Duplicate", .copy, .duplicate(entry))
        }.controlGroupStyle(.menu)
      }
      if entry.folder {
        if !commands.readOnly {
          Menu {
            CreationItems(parent: entry.path, includeFolder: true)
          } label: {
            Label { Text("Create Here") } icon: { Icon.plus.image() }
          }
        }
      } else {
        item("Open in a New Tab", .plus, .newTab(entry))
      }
      item("Copy Path", .folder, .copyPath(entry))
      item("Copy Datalith Link", .link, .copyLink(entry))
      if !entry.folder { item("Share", .share, .share(entry)) }
      if !commands.readOnly {
        Section {
          Button { commands.perform(.delete(entry)) } label: {
            Label { Text("Delete") } icon: { Icon.trash.image(ink: UIColor(Colors.danger)) }
          }
        }
      }
    }
  }

  private func item(_ name: LocalizedStringKey, _ icon: Icon, _ command: FileCommand) -> some View {
    Button { commands?.perform(command) } label: {
      Label { Text(name) } icon: { icon.image() }
    }
  }
}

struct CreateMenu: View {
  let includeFolder: Bool
  var compactMenu = false
  var tabletBar = false
  @Environment(\.fileCommands) private var commands

  var body: some View {
    if let commands {
      Menu {
        CreationItems(parent: "", includeFolder: includeFolder)
      } label: {
        Label { Text("Create") } icon: {
          if compactMenu { Icon.plus.image() } else { PixelIcon(.plus) }
        }
        .labelStyle(.iconOnly)
      }
      .menuStyle(.button)
      .buttonStyle(RoundControl(tabletBar ? .tabletBar : .floating, prominent: true))
      .accessibilityLabel("Create")
      .disabled(commands.readOnly)
    }
  }
}

private struct CreationItems: View {
  let parent: String
  let includeFolder: Bool
  @Environment(\.fileCommands) private var commands

  var body: some View {
    item(.newNote, "Note", .note)
    item(.newBase, "Base", .base)
    item(.newTasks, "Todo", .todo)
    if includeFolder {
      Section { item(.newFolder, "New Folder", .folderPlus) }
    }
  }

  private func item(_ kind: TextKey, _ title: LocalizedStringKey, _ icon: Icon) -> some View {
    Button { commands?.perform(.create(parent, kind)) } label: {
      Label { Text(title) } icon: { icon.image(ink: UIColor(Colors.text)) }
    }
  }
}
