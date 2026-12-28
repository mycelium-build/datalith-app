import SwiftUI

enum Feedback {
  static func tick() { UIImpactFeedbackGenerator(style: .light).impactOccurred() }
  static func lift() { UIImpactFeedbackGenerator(style: .medium).impactOccurred() }
  static func select() { UISelectionFeedbackGenerator().selectionChanged() }
  static func reject() { UINotificationFeedbackGenerator().notificationOccurred(.error) }

  static let quick = Animation.smooth(duration: 0.15)
  static let shift = Animation.smooth(duration: 0.24)
  static let land = Animation.snappy(duration: 0.25, extraBounce: 0.15)
}

struct TouchStyle: ButtonStyle {
  @Environment(\.accessibilityReduceMotion) private var reduced
  var card = false

  func makeBody(configuration: Configuration) -> some View {
    let pressed = configuration.isPressed
    let scale = card && !reduced
    configuration.label
      .scaleEffect(scale && pressed ? 0.97 : 1)
      .overlay { if pressed && !scale { Colors.text.opacity(0.10).allowsHitTesting(false) } }
      .animation(reduced || (pressed && !scale) ? nil : Feedback.quick, value: pressed)
  }
}

struct SortChoice: View {
  let name: String
  let selected: Bool
  let descending: Bool

  var body: some View {
    if selected {
      Label(descending ? "\(name) · Descending" : "\(name) · Ascending",
        systemImage: descending ? "arrow.down" : "arrow.up")
    } else { Text(name) }
  }
}

struct FilterLabel: View {
  let title: LocalizedStringKey
  let active: Bool

  var body: some View {
    ZStack(alignment: .topTrailing) {
      PixelIcon(.funnel)
      Circle().fill(Colors.accent).frame(width: 8, height: 8)
        .offset(x: 4, y: -3).opacity(active ? 1 : 0)
    }
    .accessibilityLabel(title)
  }
}

// A second drag starts at the displayed position, even during a spring.
struct Motion<Value: VectorArithmetic, Content: View>: View, Animatable {
  var animatableData: Value
  @ViewBuilder let content: (Value) -> Content

  var body: some View { content(animatableData) }
}
