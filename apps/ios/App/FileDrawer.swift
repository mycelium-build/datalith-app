import SwiftUI

struct FileDrawer<Files: View, Reader: View>: View {
  @ViewBuilder let files: (_ picked: @escaping () -> Void) -> Files
  @ViewBuilder let reader: () -> Reader

  @State private var open = true
  @State private var drag: CGFloat = 0

  var body: some View {
    GeometryReader { proxy in
      let size = proxy.size
      // The short dimension distinguishes an unfolded Duo from a landscape phone.
      let split = min(size.width, size.height) >= 560
      let panel = split ? 268.0 : min(340, max(0, size.width - 56), size.width * 0.85)
      let reveal = min(panel, max(0, (open ? panel : 0) + drag))
      ZStack(alignment: .leading) {
        files { if !split { settle(false) } }
          .frame(width: panel)
          .background(Colors.surfaceSidebar)
          .overlay {
            Color.black.opacity(0.20 * (1 - reveal / max(panel, 1))).allowsHitTesting(false)
          }
          .accessibilityElement(children: .contain)
          .accessibilityHidden(!open)
          .allowsHitTesting(open)
        reader()
          .accessibilityHidden(open && !split)
          .frame(width: size.width - (split ? reveal : 0), height: size.height)
          .background(Colors.surface)
          .overlay(alignment: .leading) {
            if reveal > 0 { Colors.border.frame(width: Tokens.borderWidth) }
          }
          .overlay {
            if open && !split {
              Color.clear.contentShape(Rectangle()).onTapGesture { settle(false) }
            }
          }
          .offset(x: reveal)
      }
      .frame(width: size.width, height: size.height, alignment: .leading)
      .clipped()
      .background(alignment: .leading) {
        Colors.surfaceSidebar.frame(width: reveal).ignoresSafeArea(edges: .vertical)
      }
      .contentShape(Rectangle())
      .gesture(HorizontalPan { pan in
        let distance = pan.translation(in: nil).x
        switch pan.state {
        case .began, .changed:
          drag = distance
        case .ended:
          let position = (open ? panel : 0) + distance
          settle(position + pan.velocity(in: nil).x * 0.16 > panel / 2)
        default:
          settle(open)
        }
      })
    }
  }

  private func settle(_ show: Bool) {
    withAnimation(.snappy(duration: 0.3, extraBounce: 0)) {
      open = show
      drag = 0
    }
  }
}

private struct HorizontalPan: UIGestureRecognizerRepresentable {
  let handle: (UIPanGestureRecognizer) -> Void

  func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

  func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
    let pan = UIPanGestureRecognizer()
    pan.maximumNumberOfTouches = 1
    pan.delegate = context.coordinator
    return pan
  }

  func handleUIGestureRecognizerAction(_ recognizer: UIPanGestureRecognizer, context: Context) {
    handle(recognizer)
  }

  final class Coordinator: NSObject, UIGestureRecognizerDelegate {
    func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
      guard let pan = gestureRecognizer as? UIPanGestureRecognizer else { return false }
      let velocity = pan.velocity(in: nil)
      return abs(velocity.x) > abs(velocity.y)
    }

    func gestureRecognizer(
      _ gestureRecognizer: UIGestureRecognizer,
      shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
      otherGestureRecognizer is UIPanGestureRecognizer
    }
  }
}
