import SwiftUI

// The registry of SurfaceKind (architecture §12.7): how an Item is drawn on each kind of surface.
// Exhaustive on purpose: a new kind fails this build until it is drawn here.

extension SurfaceKind {
  /// Bar glyphs keep a fixed size, as system bar buttons do; every other surface is content, whose
  /// icons follow the system text size. The same rule as Android's registry.
  var glyphFollowsText: Bool {
    switch self {
    case .bar: return false
    case .actionList, .form, .settingsPage: return true
    }
  }

  /// A bar shows the glyph alone (its label is the accessibility label); rows show both.
  var showsLabel: Bool {
    switch self {
    case .bar: return false
    case .actionList, .form, .settingsPage: return true
    }
  }
}
