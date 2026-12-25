import SwiftUI

@main
struct DatalithApp: App {
    private let preferences: Preferences

    init() {
        start(dataDir: URL.applicationSupportDirectory.path(percentEncoded: false))
        preferences = Preferences()
    }

    var body: some Scene {
        WindowGroup {
            FirstLaunch(preferences: preferences)
        }.commands { KeyboardCommands() }
    }
}

struct WorkspaceCommands {
  let vault: Vault
  let perform: (TextKey) -> Void
}

struct KeyboardAction<Value> {
  let perform: (Value) -> Void
  func callAsFunction(_ value: Value) { perform(value) }
}

extension FocusedValues {
  @Entry var workspaceCommands: WorkspaceCommands?
  @Entry var changeBaseView: KeyboardAction<Int>?
  @Entry var zoomGraph: KeyboardAction<Float>?
  @Entry var documentCommand: KeyboardAction<TextKey>?
}

struct KeyboardCommands: Commands {
  @FocusedValue(\.workspaceCommands) private var workspace
  @FocusedValue(\.documentCommand) private var document
  @FocusedValue(\.changeBaseView) private var changeView
  @FocusedValue(\.zoomGraph) private var zoom

  // SwiftUI needs one function-key scalar. UIKit's input names are strings.
  private let f1: KeyEquivalent = "\u{F704}"
  private let f2: KeyEquivalent = "\u{F705}"

  var body: some Commands {
    CommandGroup(replacing: .appSettings) {
      if let workspace {
        Button(text(key: .settings)) { workspace.perform(.settings) }
          .keyboardShortcut(",").disabled(workspace.vault.name.isEmpty || workspace.vault.composing)
      }
    }
    CommandMenu(text(key: .appName)) {
      if let workspace {
        let vault = workspace.vault
        let writable = !vault.readOnly && !vault.composing
        let file = vault.current
        let tasks = file?.icon == "todo"
        let editing = vault.editing
        Group {
          Button(text(key: .openFolder)) { workspace.perform(.openFolder) }
            .keyboardShortcut("o")
          Button(text(key: .vaults)) { workspace.perform(.vaults) }
            .keyboardShortcut("v", modifiers: [.control, .option])
          Button(text(key: .openDocumentation)) { vault.documentation() }
            .keyboardShortcut(f1, modifiers: [])
          Button(text(key: .themes)) { workspace.perform(.themes) }
            .keyboardShortcut(",", modifiers: [.command, .option]).disabled(vault.name.isEmpty)
        }.disabled(vault.composing)
        Button(text(key: .toggleAppearance)) { workspace.perform(.toggleAppearance) }
          .keyboardShortcut("d", modifiers: [.command, .shift])
        Divider()
        Group {
          Button(text(key: .search)) { workspace.perform(.search) }
            .keyboardShortcut("f", modifiers: [.command, .shift])
          // UIKit rejects duplicate shortcuts even on disabled menu items.
          if !editing {
            Button(text(key: .back)) {
              if let item = vault.history.last { vault.select(item, travel: -1) }
            }.keyboardShortcut("[").disabled(vault.history.isEmpty)
            Button(text(key: .forward)) {
              if let item = vault.forward.last { vault.select(item, travel: 1) }
            }.keyboardShortcut("]").disabled(vault.forward.isEmpty)
          }
          Button(text(key: .copyPath)) { UIPasteboard.general.string = file?.path }
            .keyboardShortcut("l").disabled(file == nil)
        }.disabled(vault.name.isEmpty)
        Divider()
        Group {
          Button(text(key: tasks ? .addTask : .newNote)) {
            if tasks { document?(.addTask) } else { workspace.perform(.newNote) }
          }.keyboardShortcut("n")
          Button(text(key: .newFolder)) { workspace.perform(.newFolder) }
            .keyboardShortcut("n", modifiers: [.command, .shift])
          Button(text(key: .newTasks)) { workspace.perform(.newTasks) }
            .keyboardShortcut("t", modifiers: [.command, .option])
          Button(text(key: .newBase)) { workspace.perform(.newBase) }
            .keyboardShortcut("b", modifiers: [.command, .option])
          Button(text(key: .rename)) { workspace.perform(.rename) }
            .keyboardShortcut(f2, modifiers: []).disabled(file == nil)
          Button(text(key: .duplicate)) {
            if let file { vault.perform(.duplicate(file)) }
          }.keyboardShortcut("d").disabled(file == nil)
        }.disabled(!writable)
        Divider()
        if file?.icon == "note" || file?.icon == "base" {
          Button(text(key: editing ? .done : .edit)) { document?(.edit) }
            .keyboardShortcut("e").disabled(vault.readOnly)
        }
        if tasks || file?.icon == "note" {
          Button(text(key: tasks ? .searchList : .findInNote)) { document?(.findInNote) }
            .keyboardShortcut("f")
        }
        if editing && file?.icon == "note" {
          Button(text(key: .bold)) { document?(.bold) }.keyboardShortcut("b")
          Button(text(key: .italic)) { document?(.italic) }.keyboardShortcut("i")
          Button(text(key: .link)) { document?(.link) }.keyboardShortcut("k")
          Button(text(key: .indent)) { document?(.indent) }.keyboardShortcut("]")
          Button(text(key: .outdent)) { document?(.outdent) }.keyboardShortcut("[")
        }
        if let changeView, !editing {
          Button(text(key: .nextView)) { changeView(1) }
            .keyboardShortcut(.rightArrow, modifiers: [.command, .option])
          Button(text(key: .previousView)) { changeView(-1) }
            .keyboardShortcut(.leftArrow, modifiers: [.command, .option])
        }
        if let zoom, !editing {
          Button(text(key: .zoomIn)) { zoom(1.25) }.keyboardShortcut("=")
          Button(text(key: .zoomOut)) { zoom(0.8) }.keyboardShortcut("-")
          Button(text(key: .fitGraph)) { zoom(0) }.keyboardShortcut("0", modifiers: [.command, .option])
        }
      }
    }
  }
}
