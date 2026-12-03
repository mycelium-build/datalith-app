import SwiftUI

// The registry of DocumentBody (architecture §12.7): what the content area shows for each body the
// core describes. A new body fails this build until it is shown here.

/// What the content area needs from the shell around it: the old image loader (until S9C), where
/// each visit was left, and the screens not moved to the core yet (todo lists until S5, Bases until
/// S6, the image viewer until S9).
struct DocumentFrame {
  let loadImage: (String) async -> UIImage?
  /// Where `visit` was last left on screen, or where the core restores it.
  let position: (UInt64) -> ViewPosition?
  /// Where `visit` is left now, once scrolling settles: the core keeps it for ← → and relaunch.
  let report: (UInt64, ViewPosition) -> Void
  /// Where on screen two taps in reading landed, so the editor they open keeps that line there.
  let anchor: (CGFloat) -> Void
  /// Where the last two taps in reading landed, for the editor they opened.
  let anchorY: CGFloat?
  let todo: () -> AnyView
  let base: () -> AnyView
  let image: () -> AnyView
}

/// The content of the file the core shows, or its empty state.
struct DocumentHost: View {
  let view: DocumentView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void

  var body: some View {
    let content = ScreenContent.document(view, frame)
    switch view.body {
    case .empty:
      ScreenHost(screen: .empty, content: content, dispatch: dispatch)
    case .loading:
      // Read in a moment: nothing, rather than a flash of a spinner.
      Color.clear
    case .noteReading:
      ScreenHost(screen: .noteReading, content: content, dispatch: dispatch)
    case .noteEditing:
      ScreenHost(screen: .noteEditing, content: content, dispatch: dispatch)
    case .todo:
      frame.todo()
    case .base:
      frame.base()
    case .image:
      ScreenHost(screen: .image, content: content, dispatch: dispatch)
    case .unavailable(let text):
      Text(text).themeFont(.headings, .footnote, size: 13).foregroundStyle(Theme.muted)
        .multilineTextAlignment(.center).padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
  }
}
