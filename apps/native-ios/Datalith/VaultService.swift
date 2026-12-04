import Foundation

/// The old namespace's vault over the session the core opened (the legacy bridge, until X1). The
/// core holds the folder's security scope and the catalog, and serves files through its data plane
/// (`App.fileBytes`, `App.sharePayload`); this only names the folder for the file picker.
actor VaultService {
  /// The embedded documentation's stand-in: it has no folder on disk.
  static let documentation = URL(fileURLWithPath: "/datalith-embedded:/documentation")
  let url: URL
  private let vault: Vault

  init(vault: Vault) {
    let root = vault.root()
    url = FileManager.default.fileExists(atPath: root)
      ? URL(fileURLWithPath: root) : Self.documentation
    self.vault = vault
  }
}
