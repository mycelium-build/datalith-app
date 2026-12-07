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

/// An item of the system's bottom bar: a toolbar button of the system's own style, as the native
/// app's `IconAction`, so that the system can move it to the iPhone Duo's vertical bar. An item
/// with a long press keeps the generic renderer, which carries it.
struct BarItem: View {
  let item: Item
  let dispatch: (Action) -> Void

  var body: some View {
    if item.longPress != nil {
      ItemView(item: item, kind: .bar, dispatch: dispatch)
    } else {
      Button {
        dispatch(.command(id: item.command))
      } label: {
        // A fixed-size image, as UIKit's bar buttons: the vertical bar draws a toolbar label at
        // its image's own size, whatever frame SwiftUI gave it.
        Image(uiImage: Theme.barGlyph(item.icon.assetName))
          .foregroundStyle(
            !item.enabled
              ? Color(uiColor: .tertiaryLabel) : item.destructive ? Theme.danger : Theme.ink
          )
          .overlay(alignment: .topTrailing) {
            if item.marked {
              Circle().fill(Theme.accent).frame(width: 6, height: 6).offset(x: 3, y: -3)
            }
          }
          .frame(minWidth: 44, minHeight: 44)
          .contentShape(Rectangle())
      }
      .tint(Theme.ink)
      .disabled(!item.enabled)
      .pointerHighlight()
      .accessibilityLabel(item.label)
      .accessibilityIdentifier(item.key)
      .accessibilityAddTraits(item.marked ? .isSelected : [])
    }
  }
}

/// An item as a row of a system list (`List`, `Form`): the system's own row button, highlighted on
/// touch, red with the destructive role, a check mark when marked. An item with a long press keeps
/// the generic renderer, which carries it.
struct ItemRow: View {
  let item: Item
  let dispatch: (Action) -> Void
  var action: (Item) -> Action = { .command(id: $0.command) }

  var body: some View {
    if item.longPress != nil {
      ItemView(item: item, kind: .actionList, dispatch: dispatch, action: action)
    } else {
      Button(role: item.destructive ? .destructive : nil) {
        dispatch(action(item))
      } label: {
        HStack(spacing: 12) {
          Pixel(item.icon.assetName)
            .foregroundStyle(!item.enabled ? Theme.muted : item.destructive ? Theme.danger : Theme.ink)
          Text(item.label)
            .foregroundStyle(!item.enabled ? Theme.muted : item.destructive ? Theme.danger : Theme.ink)
            .multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
          Spacer(minLength: 0)
          if item.marked { Pixel(IconId.check.assetName).foregroundStyle(Theme.accent) }
        }
        .contentShape(Rectangle())
      }
      .disabled(!item.enabled)
      .accessibilityLabel(item.label)
      .accessibilityIdentifier(item.key)
      .accessibilityAddTraits(item.marked ? .isSelected : [])
    }
  }
}

/// Two or three exclusive items (an order, a direction) as the system's segmented control: the
/// marked one selected, a tap sends the other's command.
struct ItemSegments: View {
  let items: [Item]
  let dispatch: (Action) -> Void

  var body: some View {
    Picker(selection: Binding(
      get: { items.first(where: \.marked)?.command ?? items[0].command },
      set: { command in dispatch(.command(id: command)) })
    ) {
      ForEach(items, id: \.key) { item in
        Text(item.label).tag(item.command).accessibilityIdentifier(item.key)
      }
    } label: {
      EmptyView()
    }
    .pickerStyle(.segmented)
    .disabled(items.allSatisfy { !$0.enabled })
  }
}

/// The item's pixel icon, with the accent dot of an active filter.
struct ItemGlyph: View {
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

// The glyphs every renderer draws: a pixel icon, a UIKit bar button, a task's box.


extension Theme {
  // UIKit bar buttons keep their size at every text size, as the system's own do.
  @MainActor static func barGlyph(_ icon: String, flipped: Bool = false) -> UIImage {
    let format = UIGraphicsImageRendererFormat.preferred()
    let side = iconSide(21, scale: format.scale)
    let size = CGSize(width: side, height: side)
    let image = UIGraphicsImageRenderer(size: size, format: format).image { context in
      context.cgContext.interpolationQuality = .none
      UIImage(named: icon)?.draw(in: CGRect(origin: .zero, size: size))
    }
    let glyph = flipped ? image.withHorizontallyFlippedOrientation() : image
    return glyph.withRenderingMode(.alwaysTemplate)
  }

  @MainActor static func barItem(_ icon: String, label: String, id: String,
                                 flipped: Bool = false, action: @escaping () -> Void) -> UIBarButtonItem {
    let item = UIBarButtonItem(image: barGlyph(icon, flipped: flipped),
                               primaryAction: UIAction { _ in action() })
    item.width = 44
    item.accessibilityLabel = label
    item.accessibilityIdentifier = id
    if #available(iOS 26, *) { item.hidesSharedBackground = true }
    return item
  }

  /// A task's box, `size` points on each side (already at the text size). The check mark is a
  /// pixel icon: snapped to whole pixels per cell and centred on the pixel grid.
  static func checkbox(_ checked: Bool, size: CGFloat, traits: UITraitCollection) -> UIImage {
    let format = UIGraphicsImageRendererFormat.preferred()
    let scale = format.scale
    let size = max(snapped(size, scale: scale), 4)
    return UIGraphicsImageRenderer(size: CGSize(width: size, height: size), format: format).image {
      context in
      let rect = CGRect(x: 1, y: 1, width: size - 2, height: size - 2)
      let box = UIBezierPath(roundedRect: rect, cornerRadius: 3)
      if checked {
        primary.resolvedColor(with: traits).setFill()
        box.fill()
        let mark = UIImage(named: "check")?.withTintColor(
          primaryForeground.resolvedColor(with: traits),
          renderingMode: .alwaysOriginal)
        let side = iconSide(size - 6, scale: scale)
        let origin = snapped((size - side) / 2, scale: scale)
        context.cgContext.interpolationQuality = .none
        mark?.draw(in: CGRect(x: origin, y: origin, width: side, height: side))
      } else {
        inputBorder.resolvedColor(with: traits)
          .setStroke()
        box.stroke()
      }
    }
  }
}

/// A pixel icon of Icons.xcassets at about `points` (16 by default), snapped to whole pixels per
/// cell (Theme.iconSide). A content icon follows the text size; a bar glyph passes
/// `followsText: false` and keeps its size, as UIKit bar buttons and Android's bars do.
struct Pixel: View {
  let name: String
  var flip = false
  let points: CGFloat
  let followsText: Bool
  @ScaledMetric private var size: CGFloat
  @Environment(\.displayScale) private var scale
  init(_ name: String, points: CGFloat = 16, flip: Bool = false, followsText: Bool = true) {
    self.name = name
    self.flip = flip
    self.points = points
    self.followsText = followsText
    _size = ScaledMetric(wrappedValue: points, relativeTo: .body)
  }
  var body: some View {
    // Dynamic Type's factor for this nominal size; the core snaps the product (icon_pixels).
    let textScale = followsText && points > 0 ? size / points : 1
    let side = Theme.iconSide(points, scale: scale, textScale: textScale)
    Image(name).renderingMode(.template).resizable().interpolation(.none)
      .frame(width: side, height: side).scaleEffect(x: flip ? -1 : 1)
      .accessibilityHidden(true)
  }
}

struct TaskCheckbox: View {
  let checked: Bool
  let size: CGFloat
  @Environment(\.colorScheme) private var scheme
  var body: some View {
    Image(
      uiImage: Theme.checkbox(
        checked, size: size,
        traits: UITraitCollection(
          userInterfaceStyle: scheme == .dark ? .dark : .light))
    ).renderingMode(.original)
  }
}
