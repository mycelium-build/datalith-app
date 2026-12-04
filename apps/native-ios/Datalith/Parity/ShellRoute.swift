import SwiftUI

// The registry of ShellRoute (architecture §12.7): what fills the window for each route the core
// sets. A new route fails this build until it is drawn here.

/// The first run, or the open vault's screens (`vault`).
struct RouteHost<Vault: View>: View {
  let route: ShellRoute
  let dispatch: (Action) -> Void
  @ViewBuilder let vault: Vault

  var body: some View {
    Group {
      switch route {
      case .noVault:
        ScreenHost(screen: .noVault, content: .noVault(route), dispatch: dispatch)
      case .vault:
        vault
      }
    }
    // VoiceOver's escape is the Escape key: the core closes the sheet, search or drawer, or
    // leaves editing (Android's TalkBack reaches the same through Back).
    .accessibilityAction(.escape) { dispatch(.dismiss) }
  }
}

extension View {
  /// The content's VoiceOver actions for what its gestures do: the edge swipe that opens the
  /// sidebar and the pull that opens search (TalkBack reaches both through the content bar).
  func contentAccessibilityActions(openSidebar: @escaping () -> Void, search: @escaping () -> Void)
    -> some View
  {
    accessibilityAction(named: Words.shell.openSidebar, openSidebar)
      .accessibilityAction(named: Words.shell.searchVault, search)
  }
}
