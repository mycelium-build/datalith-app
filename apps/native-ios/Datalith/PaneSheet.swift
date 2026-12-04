import SwiftUI

extension EnvironmentValues {
  @Entry var presentsInPane = false
}

private struct PanePresentation {
  let view: AnyView
  let dismiss: () -> Void
}

private enum PanePresentations: PreferenceKey {
  static let defaultValue: [PanePresentation] = []
  static func reduce(value: inout [PanePresentation], nextValue: () -> [PanePresentation]) {
    value.append(contentsOf: nextValue())
  }
}

extension View {
  func paneSheet<Sheet: View>(isPresented: Binding<Bool>, onDismiss: (() -> Void)? = nil,
                              @ViewBuilder content: @escaping () -> Sheet) -> some View {
    modifier(PaneSheet(presented: isPresented, onDismiss: onDismiss, sheet: content))
  }

  func paneSheet<Item: Identifiable, Sheet: View>(item: Binding<Item?>, onDismiss: (() -> Void)? = nil,
                                                  @ViewBuilder content: @escaping (Item) -> Sheet) -> some View {
    paneSheet(isPresented: Binding(get: { item.wrappedValue != nil },
                                   set: { if !$0 { item.wrappedValue = nil } }),
              onDismiss: onDismiss) {
      if let value = item.wrappedValue { content(value).id(value.id) }
    }
  }

  /// The presenting controls can be inside a row or a toolbar. Place their
  /// sheet at the pane boundary, independently of the size of the control.
  func paneSheetHost(frame: CGRect?) -> some View {
    overlayPreferenceValue(PanePresentations.self) { presentations in
      if let frame, let presentation = presentations.last {
        ZStack(alignment: .bottom) {
          Button(action: presentation.dismiss) { // parity-allow: sheet-outside-tap
            Color(uiColor: Theme.overlay).contentShape(Rectangle())
          }.buttonStyle(.plain).accessibilityLabel(Words.shell.dismiss)
          VStack(spacing: 0) {
            Capsule().fill(Theme.muted).frame(width: 32, height: 4)
              .frame(height: 32).frame(maxWidth: .infinity).contentShape(Rectangle())
              .gesture(DragGesture().onEnded { if $0.translation.height > 32 { presentation.dismiss() } })
              .accessibilityHidden(true)
            presentation.view.environment(\.presentsInPane, true)
          }
          .frame(maxWidth: 440, maxHeight: min(500, frame.height * 0.85))
          .background(Theme.canvas, in: RoundedRectangle(cornerRadius: 16))
          .clipShape(RoundedRectangle(cornerRadius: 16))
          .accessibilityAddTraits(.isModal)
          .accessibilityAction(.escape, presentation.dismiss) // parity-allow: sheet-escape
        }
        .frame(width: frame.width, height: frame.height)
        .position(x: frame.midX, y: frame.midY)
      }
    }
  }
}

private struct PaneSheet<Sheet: View>: ViewModifier {
  @Environment(\.presentsInPane) private var inPane
  @Binding var presented: Bool
  let onDismiss: (() -> Void)?
  @ViewBuilder let sheet: () -> Sheet

  func body(content: Content) -> some View {
    content
      .sheet(isPresented: Binding(get: { !inPane && presented },
                                  set: { if !inPane { presented = $0 } }),
             onDismiss: onDismiss, content: sheet)
      .background {
        if inPane && presented {
          Color.clear.preference(key: PanePresentations.self, value: [
            PanePresentation(view: AnyView(sheet().onDisappear { onDismiss?() }),
                             dismiss: { presented = false })
          ])
        }
      }
  }
}
