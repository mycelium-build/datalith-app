import SwiftUI
import UniformTypeIdentifiers

@main
struct DatalithApp: SwiftUI.App {
  @UIApplicationDelegateAdaptor(MenuDelegate.self) private var menus
  @State private var model = AppModel()
  @Environment(\.scenePhase) private var phase

  var body: some Scene {
    WindowGroup {
      Group {
        if model.service != nil {
          ShellHost(model: model).ignoresSafeArea()
        } else {
          VStack(spacing: 24) {
            Text("DATALITH").themeFont(.headings, .title1, size: 30).bold()
              .accessibilityAddTraits(.isHeader)
            Button("Open a folder") { model.picker = true }
              .buttonStyle(.borderedProminent).controlSize(.large)
              .accessibilityIdentifier("openFolder")
          }.frame(maxWidth: .infinity, maxHeight: .infinity).vaultToast()
        }
      }
      .appAppearance()
      .fileImporter(isPresented: $model.picker, allowedContentTypes: [.folder]) { result in
        let replacing = model.replacingRecentID
        model.replacingRecentID = nil
        switch result {
        case .success(let url): Task { await model.open(url, savedID: replacing) }
        case .failure(let error):
          if (error as NSError).code != NSUserCancelledError {
            model.showToast(error.localizedDescription)
          }
        }
      }
      .environment(model)
      .onOpenURL { model.receive($0) }
      .task { await model.restore() }
      .onChange(of: phase) { _, value in
        if value == .active { Task { await model.refreshOnForeground() } }
        if value == .background {
          let token = UIApplication.shared.beginBackgroundTask(withName: "Save Datalith note")
          Task {
            await model.flush()
            if token != .invalid { UIApplication.shared.endBackgroundTask(token) }
          }
        }
      }
    }
  }
}

/// The native menu asks the current responder for its shortcuts when opened,
/// so a sheet, cell editor or note can each supply its own commands.
protocol DocumentShortcutSource: AnyObject {}

private extension UIView {
  var focusedDescendant: UIView? {
    if isFirstResponder { return self }
    return subviews.lazy.compactMap(\.focusedDescendant).first
  }
}

private extension UIViewController {
  var documentHost: UIViewController? {
    if self is DocumentShortcutSource { return self }
    return children.lazy.compactMap(\.documentHost).first
  }
}

private extension UIKeyCommand {
  var shortcutLabel: String? {
    guard let input else { return nil }
    let symbols: [String: String] = [
      Self.inputEscape: "⎋", "\r": "↩", Self.inputUpArrow: "↑", Self.inputDownArrow: "↓",
      Self.inputLeftArrow: "←", Self.inputRightArrow: "→",
    ]
    let modifiers: [(UIKeyModifierFlags, String)] = [
      (.control, "⌃"), (.alternate, "⌥"), (.shift, "⇧"), (.command, "⌘"),
    ]
    return modifiers.filter { modifierFlags.contains($0.0) }.map(\.1).joined()
      + (symbols[input] ?? input.uppercased())
  }
}

private final class MenuDelegate: UIResponder, UIApplicationDelegate {
  override func buildMenu(with builder: UIMenuBuilder) {
    super.buildMenu(with: builder)
    guard builder.system == .main else { return }
    let shortcuts = UIDeferredMenuElement.uncached { completion in
      let window = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        .first { $0.activationState == .foregroundActive }?.keyWindow
      var responder: UIResponder? = window?.focusedDescendant
      var sources: [UIResponder] = []
      while let current = responder {
        if current is DocumentShortcutSource { sources.append(current) }
        responder = current.next
      }
      if let host = window?.rootViewController?.documentHost, !sources.contains(host) {
        sources.append(host)
      }
      var commands: [UIKeyCommand] = []
      for command in sources.flatMap({ $0.keyCommands ?? [] }) where !commands.contains(where: {
        $0.input == command.input && $0.modifierFlags == command.modifierFlags
      }) {
        command.title = command.discoverabilityTitle ?? command.title
        command.subtitle = command.shortcutLabel
        commands.append(command)
      }
      completion(commands)
    }
    builder.insertSibling(UIMenu(title: "Document", children: [shortcuts]), afterMenu: .edit)
  }
}

/// Keep document shortcuts on an ancestor of both UIKit text responders and the SwiftUI
/// reader. Reading and an empty vault have no focused text field to publish commands.
private struct ShellHost: UIViewControllerRepresentable {
  let model: AppModel
  func makeUIViewController(context: Context) -> DocumentController {
    DocumentController(rootView: Shell(model: model))
  }
  func updateUIViewController(_ controller: DocumentController, context: Context) {
    // The hosting view also backs the system rail and the window's corner insets.
    let color = UIColor(Theme.canvas)
    controller.view.backgroundColor = color
    controller.view.window?.backgroundColor = color
  }
}

private final class DocumentController: UIHostingController<Shell>, DocumentShortcutSource {
  override var keyCommands: [UIKeyCommand]? {
    let model = rootView.model
    guard !model.settings, model.browserSheet == nil, !model.picker, model.safariURL == nil,
      presentedViewController == nil
    else { return nil }
    if model.editing {
      return [
        command(UIKeyCommand.inputEscape, [], #selector(finish), "Finish editing"),
        command("e", .command, #selector(finish), "Finish editing"),
      ]
    }
    if model.searching {
      return [command(UIKeyCommand.inputEscape, [], #selector(closeSearch), "Close search")]
    }
    var commands = [
      command("k", .command, #selector(search), "Search vault"),
      command("f", [.command, .shift], #selector(search), "Search vault"),
    ]
    if model.documentKind == .base, model.path != nil {
      if model.base.cell == nil {
        commands.append(command(UIKeyCommand.inputLeftArrow, [.command, .alternate], #selector(previousView), "Previous base view"))
        commands.append(command(UIKeyCommand.inputRightArrow, [.command, .alternate], #selector(nextView), "Next base view"))
        if model.definitionWritable { commands.append(command("e", .command, #selector(edit), "Edit document")) }
      }
      return commands
    }
    if model.documentKind == .todo && model.hasText {
      commands.append(command("f", .command, #selector(filterTasks), "Filter tasks"))
      if model.todoWritable { commands.append(command("n", .command, #selector(addTask), "Add task")) }
      return commands
    }
    if model.writable, model.hasText,
      traitCollection.horizontalSizeClass == .regular || !model.drawer {
      commands.append(command("e", .command, #selector(edit), "Edit document"))
    }
    return commands
  }

  private func command(_ input: String, _ flags: UIKeyModifierFlags, _ action: Selector, _ title: String) -> UIKeyCommand {
    let command = UIKeyCommand(input: input, modifierFlags: flags, action: action)
    command.discoverabilityTitle = title
    command.wantsPriorityOverSystemBehavior = true
    return command
  }
  @objc private func previousView() { rootView.model.base.cycle(-1) }
  @objc private func nextView() { rootView.model.base.cycle(1) }
  @objc private func finish() {
    view.endEditing(true)
    Task { await rootView.model.done() }
  }
  @objc private func filterTasks() { rootView.model.todo.showFilters(search: true) }
  @objc private func addTask() { rootView.model.todo.focusAdd += 1 }
  @objc private func edit() { rootView.model.beginEditing(at: rootView.model.caret) }
  @objc private func search() { rootView.model.showSearch() }
  @objc private func closeSearch() { rootView.model.searching = false }
}
