import SwiftUI
import UniformTypeIdentifiers

struct FirstLaunch: View {
  @Environment(\.colorScheme) var systemScheme
  @Environment(\.scenePhase) var phase
  @State private var vault: Vault
  @State private var fonts = Typography()
  @State private var backgrounded = false
  @State private var picking = false
  @State private var recovering: Recent?

  init(preferences: Preferences) {
    _vault = State(initialValue: Vault(preferences: preferences))
  }

  var body: some View {
    let appearance = vault.preferences.appearance.mode
    let scheme = appearance.scheme ?? systemScheme
    let variant = vault.preferences.choices[scheme == .dark]?.variant
    let colors = variant?.readableColors ?? palette(dark: scheme == .dark)
    SlidingDrawer(picking: Binding(get: { picking }, set: { showing in
      if showing { vault.beginPicking() }
      picking = showing
    }))
      .onAppear { vault.resume() }
      .onOpenURL { vault.receive($0) }
      .alert(
        text(key: .openLink),
        isPresented: Binding(get: { vault.linkRequest != nil }, set: { if !$0 { vault.linkRequest = nil } }),
        presenting: vault.linkRequest
      ) { request in
        Button(text(key: .openLink)) { vault.openLink(request) }
        Button(text(key: .cancel), role: .cancel) {}
      } message: { request in
        Text(request.name + " / " + request.path)
      }
      .overlay(alignment: .bottom) {
        if let id = vault.copiedLink {
          Text(text(key: .linkCopied)).padding(Tokens.space4)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(rgba: colors.surfaceBar))
            .allowsHitTesting(false)
            .task(id: id) {
              UIAccessibility.post(notification: .announcement, argument: text(key: .linkCopied))
              do { try await Task.sleep(for: .seconds(4)) } catch { return }
              if vault.copiedLink == id { vault.copiedLink = nil }
            }
        }
      }
      .task {
        do { try await Task.detached(priority: .utility) { try PrivateFiles.protect() }.value }
        catch { vault.error = text(key: .unavailable) }
      }
      .onChange(
        of: phase != .active || vault.composing || vault.taskEditing || vault.busy, initial: true
      ) {
        vault.verificationPaused =
          phase != .active || vault.composing || vault.taskEditing || vault.busy
      }
      .onChange(of: phase) {
        if phase == .background {
          backgrounded = true
          vault.flushBackground()
        } else if phase == .active && backgrounded {
          backgrounded = false
          vault.preferences.reload()
          vault.foreground()
        }
      }
      .overlay {
        if vault.loading {
          ProgressView(text(key: .loading)).padding(Tokens.space6).background(Color(rgba: colors.surfaceBar))
        } else if vault.waitingForCache {
          ProgressView(text(key: .stillLoading)).padding(Tokens.space6).background(Color(rgba: colors.surfaceBar))
        } else if !vault.taskEditing { DownloadProgress() }
      }
      .alert(
        text(key: .lostAccess),
        isPresented: Binding(get: { vault.presentLostAccess }, set: { if !$0, vault.linkRequest == nil { vault.lostAccess = false } })
      ) {
        Button(text(key: .pickAgain)) {
          vault.beginPicking(continuing: vault.lostVault)
          picking = true
        }
        if let lost = vault.lostVault {
          Button(text(key: .recoveryCopies)) { recovering = lost }
        }
        Button(text(key: .close), role: .cancel) {}
      }
      .sheet(item: $recovering) { LostVaultCopies(recent: $0) }
      .alert(
        text(key: .partialFailure),
        isPresented: Binding(get: { !vault.relocationPaths.isEmpty }, set: { _ in }),
        presenting: vault.relocationPaths
      ) { paths in
        Button(text(key: .close), role: .cancel) { vault.acknowledge(paths) }
      } message: { paths in
        Text(paths.joined(separator: "\n"))
      }
      .alert(
        text(key: .conflictCopies),
        isPresented: Binding(
          get: { !vault.conflictCopies.isEmpty },
          set: { if !$0 { vault.conflictCopies = [] } })
      ) {
        Button(text(key: .close), role: .cancel) {}
      } message: {
        Text(vault.conflictCopies.joined(separator: "\n"))
      }
      .onChange(of: fonts.error, initial: true) {
        if let message = fonts.error {
          vault.error = message
          fonts.error = nil
        }
      }
      .sensoryFeedback(.error, trigger: vault.failedSave)
      .fileImporter(isPresented: $picking, allowedContentTypes: [.folder],
                    allowsMultipleSelection: false) { result in
        do {
          guard let url = try result.get().first else { vault.cancelPicking(); return }
          if vault.reconnecting != nil { vault.picked = url } else { vault.open(url) }
        } catch {
          vault.cancelPicking()
          if (error as? CocoaError)?.code == .userCancelled { return }
          vault.error = error.localizedDescription
        }
      } onCancellation: {
        vault.cancelPicking()
      }
      .alert(
        text(key: .continueVault),
        isPresented: Binding(get: { vault.picked != nil }, set: { if !$0 { vault.picked = nil } }),
        presenting: vault.picked
      ) { url in
        let previous = vault.reconnecting
        Button(text(key: .reconnect)) {
          vault.cancelPicking()
          vault.open(url, continuing: previous)
        }
        if !vault.composing && !vault.taskEditing {
          Button(text(key: .openFolder)) {
            vault.cancelPicking()
            vault.open(url)
          }
        }
        Button(text(key: .cancel), role: .cancel) { vault.cancelPicking() }
      } message: { url in
        if let previous = vault.reconnecting {
          Text(previous.displayLocation + "/" + previous.name + "\n→ " + Recent.locationDescription(url.path))
        }
      }
      .alert(
        text(key: .error),
        isPresented: Binding(
          get: {
            vault.error != nil && !vault.loading && !vault.taskEditing
              && vault.autosave?.isNewNote != true && vault.relocationPaths.isEmpty
          },
          set: { _ in })
      ) {
        Button(text(key: .close), role: .cancel) { vault.error = nil }
      } message: {
        Text(vault.error ?? "")
      }
      .overlay(alignment: .bottom) { PreferenceNotice() }
      .environment(\.colorScheme, scheme)
      .background(WindowAppearance(mode: appearance))
      .environment(vault.preferences).environment(\.square, variant?.square ?? false)
      .environment(vault).environment(fonts).environment(\.colors, colors)
      .foregroundStyle(Color(rgba: colors.text), Color(rgba: colors.textMuted)).tint(Color(rgba: colors.text))
  }
}

struct VaultChooser: View {
  @Environment(\.dismiss) var dismiss
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @State private var removal: Recent?
  @State private var closing: Recent?
  var home = false
  let pick: () -> Void
  var body: some View {
    GeometryReader { geo in
      ScrollView {
        VStack(spacing: Tokens.space4) {
          if home {
            Spacer(minLength: Tokens.space6)
            if let path = Bundle.main.path(forResource: "datalith", ofType: "png"),
              let logo = UIImage(contentsOfFile: path)
            {
              Image(uiImage: logo).resizable().interpolation(.none)
                .frame(
                  width: Tokens.space12 + Tokens.space12, height: Tokens.space12 + Tokens.space12
                )
                .accessibilityHidden(true)
            }
            Heading(AttributedString(text(key: .appName)), brand: true, centered: true)
              .accessibilityAction(named: text(key: .openDrawer)) { vault.openDrawer() }
            Spacer(minLength: Tokens.space8)
          } else {
            Button {
              if !vault.name.isEmpty { dismiss() }
              vault.documentation()
            } label: {
              HStack(spacing: Tokens.space3) {
                Pixel("book")
                Text(text(key: .documentation)).font(fonts.interface.font()).lineLimit(1)
                  .minimumScaleFactor(0.65)
                Spacer()
                if !vault.name.isEmpty && vault.activeID == nil {
                  Pixel("check", Tokens.iconSm).foregroundStyle(Color(rgba: colors.accent))
                }
              }.frame(minHeight: Tokens.rowIos).contentShape(Rectangle())
            }
          }
          if !vault.recents.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
              Text(text(key: .recents)).font(fonts.interface.font(21, bold: true))
              ForEach(vault.recents.prefix(10)) { recent in
                HStack {
                  Button {
                    if !vault.name.isEmpty { dismiss() }
                    vault.reopen(recent)
                  } label: {
                    HStack(spacing: Tokens.space3) {
                      Pixel("folder", Tokens.iconLg)
                      VStack(alignment: .leading) {
                        Text(recent.name).font(fonts.interface.font(17, bold: true))
                        Text(recent.displayLocation).font(fonts.interface.font(14)).foregroundStyle(
                          .secondary)
                      }
                      Spacer()
                    }.contentShape(Rectangle())
                  }
                  if recent.id == vault.activeID {
                    Pixel("check", Tokens.iconSm).foregroundStyle(Color(rgba: colors.accent)).frame(
                      width: Tokens.rowIos)
                  }
                  Button {
                    if recent.id == vault.activeID { closing = recent }
                    else { Task { removal = await vault.requestRemoval(recent) } }
                  } label: {
                    Pixel("close", Tokens.iconSm).frame(
                      width: Tokens.rowIos, height: Tokens.rowIos)
                  }.accessibilityLabel(text(key: recent.id == vault.activeID ? .closeAndRemove : .remove))
                }.frame(minHeight: Tokens.space12 + Tokens.space6)
                Divider()
              }
            }.padding(.bottom, Tokens.space4)
          }
          if !home { Spacer(minLength: 0) }
          Button {
            pick()
          } label: {
            HStack {
              Pixel("folder")
              Text(text(key: .openFolder))
            }
            .frame(maxWidth: .infinity, minHeight: Tokens.space12 + Tokens.space2)
            .foregroundStyle(Color(rgba: colors.textOnAccent)).background(
              Color(rgba: colors.accent))
          }
          if home {
            Button {
              vault.documentation()
            } label: {
              HStack {
                Pixel("book")
                Text(text(key: .openDocumentation)).lineLimit(2).minimumScaleFactor(0.7)
              }
              .frame(maxWidth: .infinity, minHeight: Tokens.rowIos).foregroundStyle(
                Color(rgba: colors.text))
            }.accessibilityIdentifier("openDocumentation")
          }
        }.font(fonts.interface.font(18, bold: true)).buttonStyle(.plain)
          .padding(Tokens.space6).frame(maxWidth: Tokens.measure, minHeight: geo.size.height)
      }.frame(maxWidth: .infinity).background(Color(rgba: colors.surfaceBar))
    }
    .confirmationDialog(
      text(key: .closeAndRemove), isPresented: Binding(
        get: { closing != nil }, set: { if !$0 { closing = nil } }),
      presenting: closing
    ) { recent in
      Button(text(key: .closeAndRemove) + " " + recent.name, role: .destructive) {
        Task {
          guard !vault.busy, !vault.composing, recent.id == vault.activeID else { return }
          vault.close()
          removal = await vault.requestRemoval(recent)
          if removal == nil { dismiss() }
        }
      }
      Button(text(key: .cancel), role: .cancel) {}
    }
    .sheet(item: $removal) { recent in
      LostVaultCopies(recent: recent) {
        guard recent.id != vault.activeID else { return }
        vault.recents.removeAll { $0.id == recent.id }
        removal = nil
      }
    }
  }
}

struct DownloadProgress: View {
  @Environment(\.colors) private var colors
  @Environment(Vault.self) private var vault
  var body: some View {
    if let path = vault.downloading {
      VStack {
        ProgressView(text(key: .downloading))
        Text(path)
        Button(text(key: .cancel)) { vault.cancelDownload() }
      }.padding(Tokens.space6).background(Color(rgba: colors.surfaceBar))
    }
  }
}

private struct LostVaultCopies: View {
  @Environment(\.colors) private var colors
  let recent: Recent
  var remove: (() -> Void)? = nil
  @Environment(\.dismiss) private var dismiss
  @Environment(\.scenePhase) private var phase
  @State private var copies = [RecoveryCopy]()
  @State private var drafts = [Recent.Draft]()
  @State private var exporting = false
  @State private var selected: Recent.Draft?
  @State private var loading = true
  @State private var failed = false

  var body: some View {
    NavigationStack {
      List {
        Group {
          if remove != nil { Text(text(key: .exportBeforeRemoval)) }
          if loading { ProgressView() }
          if failed { Text(text(key: .unavailable)) }
          if !failed && !loading && copies.isEmpty && drafts.isEmpty { Text(text(key: .noResults)) }
          if !drafts.isEmpty {
            Section(text(key: .exportDraft)) {
              ForEach(drafts.indices, id: \.self) { i in
                Button {
                  selected = drafts[i]
                  exporting = true
                } label: {
                  HStack { Text(drafts[i].path ?? recent.name); Spacer(); Pixel("share") }
                }
              }
            }
          }
          ForEach([true, false], id: \.self) { protected in
            let files = copies.filter { $0.inRecovery == protected }
            if !files.isEmpty {
              Section(text(key: protected ? .recoveryCopies : .undoOptions)) {
                ForEach(files, id: \.backupPath) { copy in
                  ShareLink(item: copy.exportURL) {
                    HStack { Text(copy.originalPath); Spacer(); Pixel("share") }
                  }.accessibilityLabel(text(key: .share) + " " + copy.originalPath)
                }
              }
            }
          }
          if let remove, !loading && !failed {
            Section {
              Button(text(key: .remove), role: .destructive, action: remove)
            }
          }
        }.listRowBackground(Color(rgba: colors.surface))
      }
      .listStyle(.plain).scrollContentBackground(.hidden).themedSurface()
      .navigationTitle(recent.name)
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button { dismiss() } label: { commandLabel(.close, "close") }
        }
      }
      .task(id: phase) { if phase == .active { await load() } }
      .refreshable { await load() }
      .fileExporter(
        isPresented: $exporting, item: selected.map { Data($0.value.utf8) },
        defaultFilename: selected?.path.map { ($0 as NSString).lastPathComponent }
      ) { result in
        if case .failure = result { failed = true }
      }
    }
  }

  private func load() async {
    loading = true
    let (notes, files) = await Task.detached { [recent] in
      let notes = try? recent.drafts()
      let files = try? await Recent.backups(identity: recent.id)
      return (notes, files)
    }.value
    guard !Task.isCancelled else { return }
    failed = notes == nil || files == nil
    drafts = notes ?? []
    copies = files ?? []
    loading = false
  }
}

private extension ThemePreference {
  var scheme: ColorScheme? {
    switch self {
    case .system: nil
    case .light: .light
    case .dark: .dark
    }
  }
}

// Apply the same traits to UIKit presentations and input views outside the SwiftUI tree.
private struct WindowAppearance: UIViewRepresentable {
  let mode: ThemePreference

  final class Anchor: UIView {
    var style: UIUserInterfaceStyle = .unspecified {
      didSet { if oldValue != style { window?.overrideUserInterfaceStyle = style } }
    }

    override func didMoveToWindow() {
      super.didMoveToWindow()
      window?.overrideUserInterfaceStyle = style
    }
  }

  func makeUIView(context: Context) -> Anchor { Anchor() }

  func updateUIView(_ view: Anchor, context: Context) {
    switch mode {
    case .system: view.style = .unspecified
    case .light: view.style = .light
    case .dark: view.style = .dark
    }
  }
}
