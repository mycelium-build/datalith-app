import SwiftUI

// The generic renderer of a catalog Item (architecture §12.3): the only way the app draws a button.
// The core gives the key, label, icon, enabled and marked state; this file decides only how they
// look on a surface of the given kind.

struct ItemView: View {
  let item: Item
  let kind: SurfaceKind
  let dispatch: (Action) -> Void

  var body: some View {
    Button {
      dispatch(.command(id: item.command))
    } label: {
      HStack(spacing: 12) {
        ItemGlyph(item: item, kind: kind)
        if kind.showsLabel {
          Text(item.label).foregroundStyle(item.enabled ? Theme.ink : Theme.muted)
          Spacer(minLength: 0)
        }
      }
      .frame(minWidth: 44, minHeight: 44)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .disabled(!item.enabled)
    .pointerHighlight()
    .accessibilityLabel(item.label)
    .accessibilityIdentifier(item.key)
    .accessibilityAddTraits(item.marked ? .isSelected : [])
  }
}

/// The item's pixel icon, with the accent dot of an active filter.
private struct ItemGlyph: View {
  let item: Item
  let kind: SurfaceKind

  var body: some View {
    Pixel(item.icon.assetName, followsText: kind.glyphFollowsText)
      .foregroundStyle(item.enabled ? Theme.ink : Color(uiColor: .tertiaryLabel))
      .overlay(alignment: .topTrailing) {
        if item.marked {
          Circle().fill(Theme.accent).frame(width: 6, height: 6).offset(x: 3, y: -3)
        }
      }
  }
}
