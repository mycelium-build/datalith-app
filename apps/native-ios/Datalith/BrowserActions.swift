import SwiftUI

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

func fileMessage(_ error: Error) -> String {
  switch error {
  case VaultError.File(let message), VaultError.Catalog(let message): message
  case VaultError.InvalidPath: "Invalid path"
  default: error.localizedDescription
  }
}
