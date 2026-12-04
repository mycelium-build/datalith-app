import SwiftUI
import UniformTypeIdentifiers

@main
struct DatalithApp: SwiftUI.App {
  @UIApplicationDelegateAdaptor(MenuDelegate.self) private var menus
  @State private var model = AppModel()
  @Environment(\.scenePhase) private var phase
  private let core = Core.shared
  /// `AppPaused` dispatched so far: the background task ends once the core has settled them.
  @State private var pauses: UInt64 = 0
  @State private var background = UIBackgroundTaskIdentifier.invalid

  var body: some Scene {
    WindowGroup {
      RouteHost(route: core.store.shell.route, dispatch: model.dispatch) {
        ShellHost(model: model).ignoresSafeArea()
      }
      .overlay(alignment: .bottom) {
        // The core's toasts; a sheet shows them itself, as it covers the screen.
        if core.store.shell.sheet == nil {
          ToastHost(toasts: core.store.shell.toasts, dispatch: model.dispatch)
            .padding(.bottom, model.service == nil || model.settings ? 8 : 58)
        }
      }
      .appAppearance()
      .fileImporter(isPresented: $model.picker, allowedContentTypes: [.folder]) { result in
        switch result {
        case .success(let url): model.picked(url)
        case .failure(let error):
          if (error as NSError).code != NSUserCancelledError {
            model.showToast(error.localizedDescription)
          }
        }
      }
      .environment(model)
      .onOpenURL { model.receive($0) }
      .task {
        core.presenter = model
        await model.restore()
      }
      .onChange(of: core.store.shell, initial: true) { _, shell in model.follow(shell) }
      .onChange(of: core.store.lifecycle.pausesSettled) { _, settled in
        if settled >= pauses, background != .invalid {
          UIApplication.shared.endBackgroundTask(background)
          background = .invalid
        }
      }
      .onChange(of: phase) { _, value in
        if value == .active { core.dispatch(.appResumed) }
        if value == .background {
          // The core writes what is pending; the task lasts until it reports the pause settled.
          if background == .invalid {
            background = UIApplication.shared.beginBackgroundTask(withName: "core.pause") {
              UIApplication.shared.endBackgroundTask(background)
              background = .invalid
            }
          }
          Task {
            pauses += 1
            core.dispatch(.appPaused)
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
    guard !model.settings, !model.coreSheet, !model.picker, model.safariURL == nil,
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
    if case .base(let base) = Core.shared.store.document.body {
      if base.cell == nil {
        commands.append(command(UIKeyCommand.inputLeftArrow, [.command, .alternate], #selector(previousView), "Previous base view"))
        commands.append(command(UIKeyCommand.inputRightArrow, [.command, .alternate], #selector(nextView), "Next base view"))
        if Core.shared.store.bars.bar.items.contains(where: { $0.command == .baseEditDefinition && $0.enabled }) {
          commands.append(command("e", .command, #selector(edit), "Edit document"))
        }
      }
      return commands
    }
    if case .todo(let todo) = Core.shared.store.document.body {
      commands.append(command("f", .command, #selector(searchTasks), "Search tasks"))
      if todo.canAdd { commands.append(command("n", .command, #selector(addTask), "Add task")) }
      return commands
    }
    // The core's content bar offers Edit: the same command.
    let editable = Core.shared.store.bars.bar.items.contains { $0.command == .noteEdit && $0.enabled }
    if editable, traitCollection.horizontalSizeClass == .regular || !model.drawer {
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
  @objc private func previousView() { rootView.model.dispatch(.baseViewStep(forward: false)) }
  @objc private func nextView() { rootView.model.dispatch(.baseViewStep(forward: true)) }
  @objc private func finish() {
    view.endEditing(true)
    Task { await rootView.model.done() }
  }
  @objc private func searchTasks() { rootView.model.todoFocus.search += 1 }
  @objc private func addTask() { rootView.model.todoFocus.add += 1 }
  @objc private func edit() {
    let model = rootView.model
    if case .base = Core.shared.store.document.body {
      model.dispatch(.command(id: .baseEditDefinition))
    } else {
      model.dispatch(.command(id: .noteEdit))
    }
  }
  @objc private func search() { rootView.model.showSearch() }
  @objc private func closeSearch() { rootView.model.searching = false }
}
