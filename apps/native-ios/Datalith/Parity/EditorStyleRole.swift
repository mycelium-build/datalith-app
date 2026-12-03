import UIKit

// The registry of EditorStyleRole (architecture §12.7): the colour of each run of the source in
// editing, the same roles as Android's. A new role fails this build until it is drawn here.

extension EditorStyleRole {
  /// The colour of a run of this role in the note editor, over the editor's own text colour.
  @MainActor func color(text: UIColor) -> UIColor {
    switch self {
    case .text:
      return text
    // Syntax: heading and emphasis marks, list markers, brackets, addresses, fences.
    case .markup:
      return Theme.ui("muted.foreground", fallback: .secondaryLabel)
    case .link:
      return Theme.ui("accent.background", fallback: .tintColor)
    case .tag:
      return Theme.ui("accent.background", fallback: .tintColor)
    // A front matter value, as the reader's properties.
    case .property:
      return Theme.success
    }
  }
}
