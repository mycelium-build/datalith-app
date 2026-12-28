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
  case readOnly
}

struct FileCommands {
  let readOnly: Bool
  let perform: (FileCommand) -> Void
}

extension EnvironmentValues {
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
  let entry: Entry

  @Environment(\.readingMarks) private var marks

  var body: some View {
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
  let includeFolder: Bool
  @Environment(\.fileCommands) private var commands

  var body: some View {
    if let commands {
      Menu {
        CreationItems(parent: "", includeFolder: includeFolder)
      } label: {
        PixelIcon(.plus)
          .foregroundStyle(Colors.textOnAccent)
          .frame(width: Tokens.barIos, height: Tokens.barIos)
          .glassEffect(.regular.tint(Colors.accent).interactive(), in: .circle)
      }
      .buttonStyle(.plain)
      .accessibilityLabel("Create")
      .disabled(commands.readOnly)
      .opacity(commands.readOnly ? 0.4 : 1)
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
