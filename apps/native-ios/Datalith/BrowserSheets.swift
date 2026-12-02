import SwiftUI
import UniformTypeIdentifiers

struct BrowserSheets: View {
  @Bindable var model: AppModel

  var body: some View {
    Group {
      switch model.browserSheet {
      case .vaults: vaults
      case .creationTypes(let parent):
        ThemedList {
          ForEach([NodeKind.todo, .base], id: \.self) { kind in
            Button(kind.createLabel) { model.browserSheet = .create(parent, kind) }
          }
        }
      case .actions(let node): actions(node)
      case .create(let parent, let kind):
        NameSheet(title: kind.createLabel, initial: "Untitled") { name in
          try await model.perform(.create(parent, name, kind))
          model.browserSheet = nil
        }
      case .rename(let node):
        let filename = node.path.filename as NSString
        let ext = node.kind == .folder ? "" : filename.pathExtension
        NameSheet(
          title: "Rename",
          initial: ext.isEmpty ? filename as String : filename.deletingPathExtension
        ) { name in
          guard !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw VaultError.File(message: "Enter a name")
          }
          try await model.perform(
            .relocate(node.path, node.path.parentKey, name + (ext.isEmpty ? "" : "." + ext)))
          model.browserSheet = nil
        }
      case .move(let node): destinations(node).presentationSizing(.page)
      case nil: EmptyView()
      }
    }
    .presentationDetents(model.browserSheet?.detents ?? [.medium, .large])
    .presentationDragIndicator(.visible)
    .fileImporter(isPresented: $model.browserPicker, allowedContentTypes: [.folder]) { result in
      let replacing = model.replacingRecentID
      model.replacingRecentID = nil
      switch result {
      case .success(let folder):
        model.browserSheet = nil
        Task { await model.open(folder, savedID: replacing) }
      case .failure(let error):
        if (error as NSError).code != NSUserCancelledError {
          model.showToast(error.localizedDescription)
        }
      }
    }
    .themedSheet()
  }

  private var vaults: some View {
    ThemedList {
      Section {
        Button {
          Task {
            await model.open(VaultService.documentation)
            model.browserSheet = nil
          }
        } label: {
          HStack {
            Text("Datalith Documentation").fixedSize(horizontal: false, vertical: true)
            Spacer()
            Pixel("lock")
            if model.currentVaultID == "documentation" { Pixel("check") }
          }.contentShape(Rectangle())
        }.accessibilityLabel("Datalith Documentation, read only")
          .accessibilityAddTraits(model.currentVaultID == "documentation" ? .isSelected : [])
      }
      if !model.recent.isEmpty {
        Section {
          ForEach(model.recent) { item in
            let available = item.available
            Button {
              if available {
                Task {
                  await model.reopen(item)
                  model.browserSheet = nil
                }
              } else {
                model.chooseFolder(replacing: item.id)
              }
            } label: {
              HStack {
                Text(item.name).foregroundStyle(available ? Theme.ink : Theme.muted)
                Spacer()
                if model.currentVaultID == item.id { Pixel("check") }
              }.contentShape(Rectangle())
            }
            .accessibilityAddTraits(model.currentVaultID == item.id ? .isSelected : [])
            .swipeActions {
              // A destructive swipe tells UIKit the row disappeared synchronously.
              // Switching the active vault must finish (and can fail) before removal.
              Button("Remove") { Task { await model.removeRecent(item) } }.tint(Theme.danger)
            }
          }
        }
      }
      Section {
        Button {
          model.chooseFolder()
        } label: {
          Text("Open a folder…").frame(maxWidth: .infinity, alignment: .leading).contentShape(
            Rectangle())
        }
      }
    }.contentMargins(.top, 24)
  }

  private func actions(_ node: TreeNode?) -> some View {
    ThemedList {
      if let node {
        HStack {
          Pixel(node.icon)
          Text(node.name).themeFont(.headings, .headline, size: 20).fixedSize(horizontal: false, vertical: true)
        }.accessibilityAddTraits(.isHeader)
      }
      if model.writable, node == nil || node?.kind == .folder {
        Section {
          ForEach([NodeKind.note, .todo, .base, .folder], id: \.self) { kind in
            Button(kind.createLabel) { model.browserSheet = .create(node?.path ?? "", kind) }
          }
        }
      }
      if let node {
        if model.writable {
          Section {
            Button("Rename") { model.browserSheet = .rename(node) }
            Button("Move") { model.browserSheet = .move(node) }
            Button("Duplicate") { run(.duplicate(node.path)) }
          }
        }
        Section {
          if node.kind != .folder { ShareFileAction(model: model, path: node.path) }
          Button("Copy vault-relative path") {
            UIPasteboard.general.string = node.path
            model.browserSheet = nil
            model.showToast("Path copied")
          }
        }
        if model.writable {
          Section {
            Button("Delete", role: .destructive) { run(.delete(node.path)) }.foregroundStyle(Theme.danger)
          }
        }
      }
    }.contentMargins(.top, 24)
  }

  private func run(_ action: FileAction) {
    Task {
      do {
        try await model.perform(action)
        model.browserSheet = nil
      } catch {
        model.browserSheet = nil
        model.showToast(fileMessage(error))
      }
    }
  }

  private func folders(_ nodes: [TreeNode]) -> [TreeNode] {
    nodes.filter { $0.kind == .folder }.flatMap { [$0] + folders($0.children) }
  }

  private func destinations(_ node: TreeNode) -> some View {
    VStack(alignment: .leading) {
      Text("Move to…").themeFont(.headings, .headline, size: 20).accessibilityAddTraits(.isHeader).padding()
      ThemedList {
        destination("", label: model.vaultName, node: node)
        ForEach(folders(model.nodes), id: \.path) { folder in
          destination(folder.path, label: folder.path, node: node)
        }
      }
    }.padding(.top)
  }

  private func destination(_ key: String, label: String, node: TreeNode) -> some View {
    Button {
      run(.relocate(node.path, key, node.path.filename))
    } label: {
      HStack {
        Pixel("folder")
        Text(label).fixedSize(horizontal: false, vertical: true)
      }
    }
    .disabled(key == node.path.parentKey || key == node.path || key.hasPrefix(node.path + "/"))
  }
}

extension NodeKind {
  fileprivate var createLabel: String {
    switch self {
    case .note: "New note"
    case .todo: "New todo list"
    case .base: "New base"
    default: "New folder"
    }
  }
}

private struct NameSheet: View {
  let title: String
  let initial: String
  let submit: (String) async throws -> Void
  @State private var error: String?
  @State private var busy = false
  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 12) {
        Text(title).themeFont(.headings, .headline, size: 20).accessibilityAddTraits(.isHeader)
        SelectedName(initial: initial, title: title) { value in
          guard !busy else { return }
          busy = true
          Task {
            defer { busy = false }
            do { try await submit(value) } catch { self.error = fileMessage(error) }
          }
        }.frame(height: max(44, ThemeFonts.ui(.interface).lineHeight + 20))
        if let error { Text(error).foregroundStyle(Theme.danger) }
      }.padding(24)
    }.padding(.top, 12)
  }
}

private struct SelectedName: UIViewRepresentable {
  let initial: String
  let title: String
  let submit: (String) -> Void
  final class Field: UITextField, UITextFieldDelegate {
    var submit: (String) -> Void = { _ in }
    private var selectedInitialName = false
    override func didMoveToWindow() {
      super.didMoveToWindow()
      guard window != nil, !selectedInitialName else { return }
      selectedInitialName = true
      DispatchQueue.main.async {
        self.becomeFirstResponder()
        self.selectAll(nil)
      }
    }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
      submit(text ?? "")
      return false
    }
  }
  func makeUIView(context: Context) -> Field {
    let field = Field()
    field.borderStyle = .roundedRect
    field.text = initial
    field.adjustsFontForContentSizeCategory = true
    field.autocorrectionType = .no
    field.returnKeyType = .done
    field.delegate = field
    field.accessibilityLabel = title
    field.accessibilityIdentifier = "entryName"
    return field
  }
  func updateUIView(_ view: Field, context: Context) {
    view.font = ThemeFonts.ui(.interface, traits: view.traitCollection)
    view.textColor = UIColor(Theme.ink)
    view.submit = submit
  }
}
