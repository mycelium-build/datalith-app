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
  /// The core's words for this surface: it runs outside the app, with no core of its own.
  private let words = clipView(locale: Locale.current.identifier(.bcp47))
  @AppStorage(ShareBarTheme.key, store: ShareBarTheme.store) private var themeData = Data()
  @Environment(\.colorScheme) private var scheme
  @State private var content: SharedContent?
  @State private var title = ""
  @State private var vaults: [SavedVault] = []
  @State private var selection = ""
  @State private var saving = false
  @State private var error: String?

  var body: some View {
    let theme = (try? JSONDecoder().decode(ShareBarTheme.self, from: themeData)) ?? .defaults
    let color = Color(uiColor: UIColor(rgba: (theme.scheme ?? scheme) == .dark ? theme.dark : theme.light))
    return NavigationStack {
      Form {
        TextField("Note title", text: $title).disabled(content == nil)
        Picker("Vault", selection: $selection) {
          ForEach(vaults) { item in Text(item.name).tag(item.id) }
        }
        if let error { Text(error).foregroundStyle(.red).accessibilityAddTraits(.isStaticText) }
      }
      .scrollContentBackground(.hidden).background(color.ignoresSafeArea())
      .toolbarBackground(color, for: .navigationBar)
      .toolbarBackgroundVisibility(.visible, for: .navigationBar)
      .navigationTitle("Save to Datalith Native").navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button(words.cancel) { context.cancelRequest(withError: CocoaError(.userCancelled)) } // parity-allow: clipper-cancel
            .disabled(saving)
        }.withoutSystemBarMaterial()
        ToolbarItem(placement: .confirmationAction) {
          Button("Save") { Task { await save() } }
            .disabled(saving || content == nil || selection.isEmpty || title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }.withoutSystemBarMaterial()
      }
      .disabled(saving)
      .task {
        let saved = SharedVaults.load()
        vaults = saved.recent.filter { $0.canReceiveClip }
        selection = vaults.first { $0.id == saved.current }?.id ?? vaults.first?.id ?? ""
        if vaults.isEmpty { error = "Open a writable vault in Datalith Native to save a note." }
        do {
          let input = try await SharedContent.read(context.inputItems.compactMap { $0 as? NSExtensionItem })
          title = input.title
          content = input
        } catch { self.error = error.localizedDescription }
      }
    }.preferredColorScheme(theme.scheme)
  }

  private func save() async {
    guard !saving, let content, let vault = vaults.first(where: { $0.id == selection }) else { return }
    saving = true
    defer { saving = false }
    let clip = Clip(title: title, source: content.url?.absoluteString ?? "", author: content.author,
                    created: Date().ISO8601Format(Date.ISO8601FormatStyle(includingFractionalSeconds: true)),
                    description: content.description, image: content.image,
                    content: content.text.isEmpty ? content.url?.absoluteString ?? "" : content.text)
    do {
      try await Task.detached { try vault.write(clip) }.value
      context.completeRequest(returningItems: nil)
    } catch VaultError.File(let message) { self.error = message }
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

  func write(_ clip: Clip) throws {
    let url = try resolve()
    let access = url.startAccessingSecurityScopedResource()
    defer { if access { url.stopAccessingSecurityScopedResource() } }
    var coordinationError: NSError?
    var result: Result<String, Error>?
    NSFileCoordinator().coordinate(writingItemAt: url, options: .forMerging, error: &coordinationError) { directory in
      result = Result { try saveClip(root: directory.path, clip: clip) }
    }
    if let coordinationError { throw coordinationError }
    guard let result else { throw CocoaError(.fileWriteUnknown) }
    _ = try result.get()
  }
}
