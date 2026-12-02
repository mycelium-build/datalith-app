import SwiftUI

enum FileAction {
  case create(String, String, NodeKind)
  case relocate(String, String, String)
  case duplicate(String)
  case delete(String)
  case restore(DeletedItem, String?)
}

enum FileResult {
  case created(String, NodeKind)
  case relocated(String, String)
  case duplicated
  case deleted(String, DeletedItem)
  case restored(String?)
}

struct VaultToast: Identifiable {
  let id = UUID()
  let message: String
  let undo: (() -> Void)?
}

private struct ToastOverlay: ViewModifier {
  @Environment(AppModel.self) private var model
  let bottom: CGFloat
  let visible: Bool

  func body(content: Content) -> some View {
    content.overlay(alignment: .bottom) {
      if visible, let toast = model.toast {
        ToastView(toast: toast) {
          model.toast = nil
          toast.undo?()
        }.padding(.bottom, bottom)
      }
    }
  }
}

extension View {
  func vaultToast(bottom: CGFloat = 8, visible: Bool = true) -> some View {
    modifier(ToastOverlay(bottom: bottom, visible: visible))
  }
}

private struct ToastView: View {
  let toast: VaultToast
  let undo: () -> Void
  var body: some View {
    HStack {
      Text(toast.message).fixedSize(horizontal: false, vertical: true)
      if toast.undo != nil {
        Button("Undo", action: undo).foregroundStyle(Theme.accent).frame(minHeight: 44)
      }
    }
    .themeFont().foregroundStyle(Color(uiColor: Theme.ui("popover.foreground", fallback: .label)))
    .padding(.horizontal, 18).padding(.vertical, 6)
    .background(Theme.panel, in: Capsule()).shadow(radius: 3)
    .padding(.horizontal, 8)
  }
}

extension String {
  var parentKey: String { split(separator: "/").dropLast().joined(separator: "/") }
  var filename: String { (self as NSString).lastPathComponent }
}

extension TreeNode {
  var icon: String {
    switch kind {
    case .folder: "folder"
    case .note: "note"
    case .todo: "todo"
    case .base: "base"
    case .image: "image"
    case .other: "file"
    }
  }
}

enum BrowserSheet {
  case vaults
  case creationTypes(String)
  case actions(TreeNode?)
  case create(String, NodeKind)
  case rename(TreeNode)
  case move(TreeNode)

  var detents: Set<PresentationDetent> {
    switch self {
    case .creationTypes: [.height(160), .medium]
    case .move: [.large]
    default: [.medium, .large]
    }
  }
}

func fileMessage(_ error: Error) -> String {
  switch error {
  case VaultError.File(let message), VaultError.Catalog(let message): message
  case VaultError.InvalidPath: "Invalid path"
  default: error.localizedDescription
  }
}
