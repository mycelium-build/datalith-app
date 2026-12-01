import SwiftUI
import UniformTypeIdentifiers

@main
struct DatalithApp: App {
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
          }.frame(maxWidth: .infinity, maxHeight: .infinity)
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
            model.errorMessage = error.localizedDescription
          }
        }
      }
      .alert(
        "Datalith",
        isPresented: Binding(
          get: { model.errorMessage != nil },
          set: { if !$0 { model.errorMessage = nil } })
      ) {
        Button("OK") { model.errorMessage = nil }.accessibilityIdentifier("dismissError")
      } message: {
        Text(model.errorMessage ?? "")
      }
      .task { await model.restore() }
      .onChange(of: phase) { _, value in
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

/// Keep document shortcuts on an ancestor of both UIKit text responders and the SwiftUI
/// reader. Reading and an empty vault have no focused text field to publish commands.
private struct ShellHost: UIViewControllerRepresentable {
  let model: AppModel
  func makeUIViewController(context: Context) -> DocumentController {
    DocumentController(rootView: Shell(model: model))
  }
  func updateUIViewController(_ controller: DocumentController, context: Context) {}
}

private final class DocumentController: UIHostingController<Shell> {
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
