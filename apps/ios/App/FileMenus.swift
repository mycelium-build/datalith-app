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

struct FileCommands {
  let readOnly: Bool
  let perform: (FileCommand) -> Void
}

extension EnvironmentValues {
  @Entry var phoneWidth: CGFloat = 0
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
  @Environment(\.phoneWidth) private var width
  @Environment(\.dynamicTypeSize) private var size
  let entry: Entry
  var spacing: CGFloat = Tokens.fib13

  @Environment(\.readingMarks) private var marks

  private var fitsToolbar: Bool {
    guard width > 0 else { return false }
    let font = TypeStyle.noteTitle.uiFont(at: size)
    let label = (entry.displayTitle as NSString).size(withAttributes: [.font: font])
    let tools = entry.icon == "note" ? Tokens.barIos : 2 * Tokens.barIos
    return label.height <= Tokens.rowIos && label.width + Tokens.iconSm + Tokens.fib8
      + 2 * Tokens.marginIos + tools < width
  }

  var body: some View {
    if fitsToolbar {
      Color.clear.frame(height: 0)
        .toolbar {
          ToolbarItem(placement: .topBarLeading) { menu.fixedSize() }
            .sharedBackgroundVisibility(.hidden)
        }
    } else {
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
          Menu("Create Here") { CreationItems(parent: entry.path, includeFolder: true) }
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
  // The regular glass button adds 7 points on each side of its label.
  static let labelSize: CGFloat = Tokens.barIos - 14
  let includeFolder: Bool
  var compactMenu = false
  @Environment(\.fileCommands) private var commands

  var body: some View {
    if let commands {
      Menu {
        CreationItems(parent: "", includeFolder: includeFolder)
      } label: {
        if compactMenu {
          Label { Text("Create") } icon: { Icon.plus.image() }
        } else {
          PixelIcon(.plus).foregroundStyle(Colors.textOnAccent)
            .frame(width: Self.labelSize, height: Self.labelSize)
        }
      }
      .menuStyle(.button)
      .buttonStyle(.glassProminent)
      .buttonBorderShape(.circle)
      .buttonSizing(.flexible)
      .frame(width: Tokens.barIos, height: Tokens.barIos)
      .tint(Colors.accent)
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
      Label { Text(title) } icon: { icon.image() }
    }
  }
}
