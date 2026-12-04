import SwiftUI

// The registry of VaultLoadStep (architecture §12.7): the status line of a vault being opened.
// The core writes the line and its counts ("Downloading from iCloud Drive… 3/40", then "Indexing
// your vault… 12/40") and drops it once the vault is ready; this file draws it with a bar.

extension VaultLoadStep {
  /// The line's accessibility identifier, per step: the device walk tells the steps apart.
  var key: String {
    switch self {
    case .downloading: "vault.downloading"
    case .indexing: "vault.indexing"
    }
  }
}

/// One line of text over a thin bar, at the bottom of the window.
struct VaultLoadingLine: View {
  let loading: VaultLoading

  var body: some View {
    VStack(alignment: .leading, spacing: 4) {
      Text(loading.text).themeFont().foregroundStyle(Theme.muted)
      if loading.total > 0 {
        ProgressView(value: Double(loading.done), total: Double(loading.total)).tint(Theme.accent)
      } else {
        ProgressView(value: 0, total: 1).tint(Theme.accent)
      }
    }
    .padding(.horizontal, 14).padding(.vertical, 8)
    .frame(maxWidth: 480)
    .background(Theme.panel, in: RoundedRectangle(cornerRadius: 10))
    .overlay(RoundedRectangle(cornerRadius: 10).stroke(Theme.border))
    .padding(.horizontal, 16)
    .accessibilityElement(children: .combine)
    .accessibilityIdentifier(loading.step.key)
  }
}
