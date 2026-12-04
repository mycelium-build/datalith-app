import SwiftUI
import UniformTypeIdentifiers

final class ShareViewController: UIViewController {
  override func viewDidLoad() {
    super.viewDidLoad()
    guard let context = extensionContext else { return }
    let host = UIHostingController(rootView: ClipSheet(context: context))
    addChild(host)
    host.view.frame = view.bounds
    host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.addSubview(host.view)
    host.didMove(toParent: self)
    preferredContentSize = CGSize(width: 440, height: 320)
  }
}

private struct SharedContent {
  var title = ""
  var url: URL?
  var text = ""
  var author = ""
  var description = ""
  var image = ""

  static func read(_ items: [NSExtensionItem]) async throws -> Self {
    var content = Self()
    var suggestedName: String?
    for item in items {
      if content.title.isEmpty { content.title = item.attributedTitle?.string ?? "" }
      if content.text.isEmpty { content.text = item.attributedContentText?.string ?? "" }
      for provider in item.attachments ?? [] {
        if let plist = try? await provider.value(for: .propertyList) as? [String: Any],
          let page = plist[NSExtensionJavaScriptPreprocessingResultsKey] as? [String: String] {
          content.title = page["title"] ?? content.title
          content.url = page["url"].flatMap(URL.init(string:)) ?? content.url
          if let selection = page["selection"], !selection.isEmpty { content.text = selection }
          content.author = page["author"] ?? ""
          content.description = page["description"] ?? ""
          content.image = page["image"] ?? ""
        }
        if content.url == nil, let value = try? await provider.value(for: .url) {
          let link: URL?
          switch value {
          case let url as URL: link = url
          case let data as Data: link = URL(dataRepresentation: data, relativeTo: nil)
          case let string as String: link = URL(string: string)
          default: link = nil
          }
          if let link, !link.isFileURL { content.url = link }
        }
        if content.text.isEmpty, let value = try? await provider.value(for: .text) {
          switch value {
          case let text as String: content.text = text
          case let attributed as NSAttributedString: content.text = attributed.string
          case let data as Data: content.text = String(data: data, encoding: .utf8) ?? ""
          default: break
          }
        }
        if suggestedName == nil, provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
          suggestedName = provider.suggestedName
        }
      }
    }
    let trimmed = content.text.trimmingCharacters(in: .whitespacesAndNewlines)
    if content.url == nil, let link = URL(string: trimmed), link.host != nil,
      ["https", "http"].contains(link.scheme?.lowercased() ?? "") {
      content.url = link
    }
    guard !trimmed.isEmpty || content.url != nil else { throw CocoaError(.fileReadUnknown) }
    if content.title.isEmpty {
      let line = trimmed == content.url?.absoluteString ? nil : trimmed.split(whereSeparator: \.isNewline).first.map(String.init)
      content.title = [suggestedName, line, content.url?.host].compactMap { $0 }
        .first { !$0.isEmpty && $0 != content.url?.absoluteString } ?? ""
    }
    return content
  }
}

private extension NSItemProvider {
  func value(for type: UTType) async throws -> NSSecureCoding? {
    guard hasItemConformingToTypeIdentifier(type.identifier) else { return nil }
    return try await withCheckedThrowingContinuation { continuation in
      loadItem(forTypeIdentifier: type.identifier, options: nil) { item, error in
        if let error { continuation.resume(throwing: error) }
        else { continuation.resume(returning: item) }
      }
    }
  }
}

private struct ClipSheet: View {
  let context: NSExtensionContext
  private let locale = Locale.current.identifier(.bcp47)
  @AppStorage(ShareBarTheme.key, store: ShareBarTheme.store) private var themeData = Data()
  @Environment(\.colorScheme) private var scheme
  /// The core's clip of what was shared (§11, decision 15), and the title being typed.
  @State private var draft: ClipDraft?
  @State private var title = ""
  @State private var vaults: [ClipVault] = []
  @State private var selection = ""
  @State private var folders: [String] = [""]
  @State private var folder = ""
  @State private var saving = false
  @State private var error: String?

  var body: some View {
    let theme = (try? JSONDecoder().decode(ShareBarTheme.self, from: themeData)) ?? .defaults
    let color = Color(uiColor: UIColor(rgba: (theme.scheme ?? scheme) == .dark ? theme.dark : theme.light))
    // The core's words for this surface: it runs outside the app, with no core of its own.
    let vaultName = vaults.first { $0.grant == selection }?.name ?? ""
    let words = clipView(locale: locale, vault: vaultName, folder: folder)
    return NavigationStack {
      Form {
        TextField(words.nameLabel, text: $title).disabled(draft == nil)
        if let draft { Text(draft.body).lineLimit(4).foregroundStyle(.secondary) }
        // The destination row: the chosen vault's folders, then the other vaults.
        Picker(words.destination, selection: destination) {
          ForEach(destinations(root: words.root), id: \.tag) { place in Text(place.label).tag(place.tag) }
        }
        if let error { Text(error).foregroundStyle(.red).accessibilityAddTraits(.isStaticText) }
      }
      .scrollContentBackground(.hidden).background(color.ignoresSafeArea())
      .toolbarBackground(color, for: .navigationBar)
      .toolbarBackgroundVisibility(.visible, for: .navigationBar)
      .navigationTitle(words.title).navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button(words.cancel) { context.cancelRequest(withError: CocoaError(.userCancelled)) } // parity-allow: clipper-cancel
            .disabled(saving)
        }.withoutSystemBarMaterial()
        ToolbarItem(placement: .confirmationAction) {
          Button(words.save) { Task { await save() } }
            .disabled(saving || draft == nil || selection.isEmpty || title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }.withoutSystemBarMaterial()
      }
      .disabled(saving)
      .task {
        let start = clipStart(dataDir: SharedVaults.dataDirectory.path)
        vaults = start.vaults.filter { SavedVault(id: $0.grant, name: $0.name).canReceiveClip }
        if vaults.isEmpty { error = words.noVault }
        let chosen = vaults.first { $0.grant == start.grant }?.grant ?? vaults.first?.grant ?? ""
        choose(chosen, folder: chosen == start.grant ? start.folder : "")
        do {
          let input = try await SharedContent.read(context.inputItems.compactMap { $0 as? NSExtensionItem })
          let shared = SharedInput(
            text: input.text, subject: input.title.isEmpty ? nil : input.title,
            url: input.url?.absoluteString, author: input.author, description: input.description,
            image: input.image)
          let made = clipDraft(
            shared: shared, unixMs: Int64(Date().timeIntervalSince1970 * 1000),
            utcOffsetMinutes: Int32(TimeZone.current.secondsFromGMT() / 60))
          title = made.title
          draft = made
        } catch { self.error = error.localizedDescription }
      }
    }.preferredColorScheme(theme.scheme)
  }

  private struct Place {
    let tag: String
    let label: String
  }

  /// The chosen vault's folders (its root named `root`), then every other vault's root.
  private func destinations(root: String) -> [Place] {
    let name = vaults.first { $0.grant == selection }?.name ?? ""
    let own = folders.map { path in
      Place(tag: selection + "\n" + path, label: name + " › " + (path.isEmpty ? root : path))
    }
    let others = vaults.filter { $0.grant != selection }.map { vault in
      Place(tag: vault.grant + "\n", label: vault.name)
    }
    return own + others
  }

  private var destination: Binding<String> {
    Binding(
      get: { selection + "\n" + folder },
      set: { tag in
        let parts = tag.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: false)
        let grant = String(parts.first ?? "")
        let path = parts.count > 1 ? String(parts[1]) : ""
        if grant == selection { folder = path } else { choose(grant, folder: path) }
      })
  }

  /// A vault and folder: the folders of that vault come from the core.
  private func choose(_ grant: String, folder: String) {
    selection = grant
    self.folder = folder
    guard let vault = vaults.first(where: { $0.grant == grant }) else { return }
    let saved = SavedVault(id: vault.grant, name: vault.name)
    Task.detached {
      let listed = (try? saved.withFolder { try clipFolders(access: .folder(path: $0.path)) }) ?? [""]
      await MainActor.run {
        folders = listed.contains(folder) ? listed : listed + [folder]
      }
    }
  }

  private func save() async {
    guard !saving, let draft, let vault = vaults.first(where: { $0.grant == selection }) else { return }
    saving = true
    defer { saving = false }
    let saved = SavedVault(id: vault.grant, name: vault.name)
    let (title, folder, data) = (title, folder, SharedVaults.dataDirectory.path)
    do {
      try await Task.detached {
        _ = try saved.coordinatedWrite { root in
          try clipSave(access: .folder(path: root.path), folder: folder, title: title, draft: draft)
        }
        clipRemember(dataDir: data, grant: saved.id, folder: folder)
      }.value
      context.completeRequest(returningItems: nil)
    } catch ClipError.Failed(let reason) { self.error = reason }
    catch { self.error = error.localizedDescription }
  }
}

private extension SavedVault {
  var canReceiveClip: Bool {
    guard let url = try? resolve() else { return false }
    let access = url.startAccessingSecurityScopedResource()
    defer { if access { url.stopAccessingSecurityScopedResource() } }
    return FileManager.default.isWritableFile(atPath: url.path)
  }

  /// Runs `body` on the vault's folder, inside its security scope.
  func withFolder<T>(_ body: (URL) throws -> T) throws -> T {
    let url = try resolve()
    let access = url.startAccessingSecurityScopedResource()
    defer { if access { url.stopAccessingSecurityScopedResource() } }
    return try body(url)
  }

  /// Runs `body` on the vault's folder under file coordination: the app may be writing too.
  func coordinatedWrite<T>(_ body: (URL) throws -> T) throws -> T {
    try withFolder { url in
      var coordinationError: NSError?
      var result: Result<T, Error>?
      NSFileCoordinator().coordinate(writingItemAt: url, options: .forMerging, error: &coordinationError) { directory in
        result = Result { try body(directory) }
      }
      if let coordinationError { throw coordinationError }
      guard let result else { throw CocoaError(.fileWriteUnknown) }
      return try result.get()
    }
  }
}
