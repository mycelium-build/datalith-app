import ImageIO
import SwiftUI

// The registry of DocumentBody (architecture §12.7): what the content area shows for each body the
// core describes. A new body fails this build until it is shown here.

/// What the content area needs from the shell around it: the image loader, where each visit was
/// left, a todo list's keyboard requests, a Base's covers, the graph's canvas and the image viewer.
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
  /// ⌘F and ⌘N on a todo list, and whether one of its fields has the keyboard.
  let todoFocus: TodoFocus
  /// A pan of the shell moved the finger off the row it started on: the tap is not one.
  let touchMoved: () -> Bool
  /// A card's cover.
  let cover: (String) async -> UIImage?
  /// A Base's graph view, by its session's number (`App.graph()`).
  let graph: (UInt64) -> AnyView
  let image: () -> AnyView
}

/// The content area across visits and modes, never empty while something was shown: the previous
/// content stays until the next is read (`DocumentBody.loading`), and a note's reader stays mounted,
/// hidden, under its editor, so switching between reading and editing rebuilds nothing.
struct DocumentStage: View {
  let view: DocumentView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void
  /// The last content shown that was not `loading`.
  @State private var held: DocumentView?
  /// The last reader shown, kept under the editor of the same visit.
  @State private var reading: DocumentView?

  var body: some View {
    let shown = view.body.isLoading ? held ?? view : view
    let editing = shown.body.isEditingNote
    let reader: DocumentView? =
      if case .noteReading = shown.body { shown }
      else if editing, let reading, reading.visit == shown.visit { reading }
      else { nil }
    ZStack {
      if let reader {
        DocumentHost(view: reader, frame: frame, dispatch: dispatch).id(reader.visit)
          .opacity(editing ? 0 : 1).disabled(editing).accessibilityHidden(editing)
      }
      if reader == nil || editing {
        DocumentHost(view: shown, frame: frame, dispatch: dispatch).id(shown.visit)
      }
    }
    .onChange(of: view, initial: true) { _, view in
      if !view.body.isLoading { held = view }
      if case .noteReading = view.body { reading = view }
      if let reading, reading.visit != view.visit, !view.body.isLoading { self.reading = nil }
    }
  }
}

extension DocumentBody {
  /// The core is reading the content in.
  var isLoading: Bool {
    if case .loading = self { return true }
    return false
  }

  /// A note's text in the editor.
  var isEditingNote: Bool {
    if case .noteEditing = self { return true }
    return false
  }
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
      ScreenHost(screen: .todo, content: content, dispatch: dispatch)
    case .base(let base):
      ScreenHost(screen: base.screen, content: content, dispatch: dispatch)
    case .baseDefinition:
      ScreenHost(screen: .baseDefinition, content: content, dispatch: dispatch)
    case .image:
      ScreenHost(screen: .image, content: content, dispatch: dispatch)
    case .unavailable(let text):
      Text(text).themeFont(.headings, .footnote, size: 13).foregroundStyle(Theme.muted)
        .multilineTextAlignment(.center).padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
  }
}

/// Images of the open vault, their bytes through the core's data plane (`App.fileBytes`).
enum Pictures {
  /// The bytes of `path`, read off the main thread.
  @MainActor static func bytes(_ path: String) async -> Data? {
    let app = Core.shared.app
    return await Task.detached { app.fileBytes(path: path) }.value
  }

  @MainActor static func image(_ path: String) async -> UIImage? {
    guard let bytes = await bytes(path) else { return nil }
    return await Task.detached { UIImage(data: bytes) }.value
  }

  /// At most `side` pixels on its longer side: the reader's images (1400), a card's cover (720).
  @MainActor static func thumbnail(_ path: String, side: Int) async -> UIImage? {
    guard let bytes = await bytes(path) else { return nil }
    return await Task.detached {
      guard let source = CGImageSourceCreateWithData(bytes as CFData, nil) else { return nil }
      let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: side,
      ]
      return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map {
        UIImage(cgImage: $0)
      }
    }.value
  }
}
