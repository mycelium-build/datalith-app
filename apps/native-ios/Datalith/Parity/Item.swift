import SwiftUI

// The generic renderer of a catalog Item (architecture §12.3): the only way the app draws a button.
// The core gives the key, label, icon, enabled and marked state; this file decides only how they
// look on a surface of the given kind.

struct ItemView: View {
  let item: Item
  let kind: SurfaceKind
  let dispatch: (Action) -> Void
  /// What a tap sends: the item's command, unless its surface carries a row (a vault's).
  var action: (Item) -> Action = { .command(id: $0.command) }
  /// A long press, only on the items the core gives one (`Item.longPress`), sends
  /// `CommandLongPressed`; the tap that ends it is not a tap. `VoiceOver` offers it as an action of
  /// the core's name.
  @State private var held = false

  var body: some View {
    Button {
      if held {
        held = false
        return
      }
      dispatch(action(item))
    } label: {
      HStack(spacing: 12) {
        ItemGlyph(item: item, kind: kind)
        if kind.showsLabel {
          Text(item.label).foregroundStyle(tint).multilineTextAlignment(.leading)
            .fixedSize(horizontal: false, vertical: true)
          Spacer(minLength: 0)
        }
      }
      .frame(minWidth: 44, minHeight: 44)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .disabled(!item.enabled)
    .simultaneousGesture(
      LongPressGesture(minimumDuration: 0.5).onEnded { _ in
        held = true
        // A release that never reaches the button (the finger slid off) must not eat a later tap.
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { held = false }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        dispatch(.commandLongPressed(id: item.command))
      },
      including: item.longPress != nil && item.enabled ? .all : .subviews
    )
    .accessibilityActions {
      if let name = item.longPress, item.enabled {
        Button(name) { dispatch(.commandLongPressed(id: item.command)) }
      }
    }
    .pointerHighlight()
    .accessibilityLabel(item.label)
    .accessibilityIdentifier(item.key)
    .accessibilityAddTraits(item.marked ? .isSelected : [])
  }

  private var tint: Color {
    if !item.enabled { return Theme.muted }
    return item.destructive ? Theme.danger : Theme.ink
  }
}

/// The item's pixel icon, with the accent dot of an active filter.
private struct ItemGlyph: View {
  let item: Item
  let kind: SurfaceKind

  var body: some View {
    Pixel(item.icon.assetName, followsText: kind.glyphFollowsText)
      .foregroundStyle(
        !item.enabled ? Color(uiColor: .tertiaryLabel) : item.destructive ? Theme.danger : Theme.ink
      )
      .overlay(alignment: .topTrailing) {
        if item.marked {
          Circle().fill(Theme.accent).frame(width: 6, height: 6).offset(x: 3, y: -3)
        }
      }
  }
}
