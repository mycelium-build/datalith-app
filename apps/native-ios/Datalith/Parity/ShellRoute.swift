import SwiftUI

// The registry of ShellRoute (architecture §12.7): what fills the window for each route the core
// sets. A new route fails this build until it is drawn here.

/// The first run, or the open vault's screens (`vault`).
struct RouteHost<Vault: View>: View {
  let route: ShellRoute
  let dispatch: (Action) -> Void
  @ViewBuilder let vault: Vault

  var body: some View {
    switch route {
    case .noVault:
      ScreenHost(screen: .noVault, content: .noVault(route), dispatch: dispatch)
    case .vault:
      vault
    }
  }
}
