import Foundation

struct OpenFolder: Sendable {
  let root: URL
  let provider: FolderProvider
  let vault: MobileVault
  let catalog: MobileCatalog
  let readOnly: Bool
  private(set) var children: [String: [Entry]] = [:]
  private(set) var files: [String: Entry] = [:]

  init(root: URL, provider: FolderProvider, readOnly: Bool = false) throws {
    self.root = root
    self.provider = provider
    self.readOnly = readOnly
    vault = MobileVault(provider: provider, readOnly: readOnly)
    catalog = try vault.openCatalog(identity: root.standardizedFileURL.path)
    try refresh()
  }

  mutating func refresh() throws {
    let entries = try vault.entries().filter { $0.folder || $0.readable || $0.icon == "image" }
    children = Dictionary(grouping: entries, by: \.parent)
    files = Dictionary(entries.filter { !$0.folder }.map { ($0.path, $0) }, uniquingKeysWith: { first, _ in first })
  }
}
