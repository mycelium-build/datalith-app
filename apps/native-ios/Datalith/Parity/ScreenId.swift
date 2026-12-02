import SwiftUI

// The registry of ScreenId (architecture §12.7): how each screen arranges its content and the
// surfaces the core lists for it. A new screen fails this build until it is arranged here.

struct ScreenHost<Content: View>: View {
  let screen: ScreenId
  let surfaces: [SurfaceView]
  let dispatch: (Action) -> Void
  @ViewBuilder let content: Content

  var body: some View {
    switch screen {
    case .sidebar:
      // The tree fills the drawer; its toolbar sits at the bottom, within thumb reach.
      VStack(spacing: 0) {
        content.frame(maxHeight: .infinity)
        ForEach(surfaces, id: \.surface) { surface in
          SurfaceHost(surface: surface, dispatch: dispatch)
        }
      }
    }
  }
}
