import SwiftUI

// The share-in surface (§11, decision 15): the share extension's sheet. It runs outside the app's
// core, so it is no catalog surface and no walk step; its words are the core's (`clip_view`). This
// file draws its form, as Android's Clip.kt does. Built into the share extension only.

/// The clip of what was shared, its title, and where it goes; `context` is the extension's.
struct ClipSheet: View {
  let context: NSExtensionContext
  private let locale = Locale.current.identifier(.bcp47)
  /// The app's appearance when it last ran (the core's `ClipStart.theme`).
  @State private var theme: ClipTheme?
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
    let forced: ColorScheme? = theme.flatMap { $0.followsSystem ? nil : $0.dark ? .dark : .light }
    let fallback: UInt32 = (forced ?? scheme) == .dark ? 0x131313ff : 0xf9f9f9ff
    let color = Color(uiColor: UIColor(rgba: theme?.background ?? fallback))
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
          Button(words.cancel) { context.cancelRequest(withError: CocoaError(.userCancelled)) }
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
        theme = start.theme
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
    }.preferredColorScheme(forced)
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
