import SwiftUI

// The registry of SurfaceId (architecture §12.7): where and how each surface is presented on iOS.
// The core decides what a surface holds; this host only lays it out. A new surface fails this
// build until it is presented here.

struct SurfaceHost: View {
  let surface: SurfaceView
  let dispatch: (Action) -> Void

  var body: some View {
    switch surface.surface {
    case .sidebarToolbar:
      // A row of bar glyphs under the tree, groups kept together in catalog order.
      HStack(spacing: 4) {
        ForEach(surface.items, id: \.key) { item in
          ItemView(item: item, kind: surface.kind, dispatch: dispatch)
        }
        Spacer(minLength: 0)
      }
      .padding(.horizontal, 8)
    }
  }
}
