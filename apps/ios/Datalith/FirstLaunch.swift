import SwiftUI
import UniformTypeIdentifiers

struct FirstLaunch: View {
  @Environment(\.colorScheme) var scheme
  @Environment(\.scenePhase) var phase
  @State private var vault = Vault()
  @State private var fonts = Typography()
  @State private var backgrounded = false
  @State private var picking = false
  @State private var reconnecting: Recent?
  @State private var picked: URL?
  var body: some View {
    let colors = palette(dark: scheme == .dark)
    SlidingDrawer(picking: Binding(get: { picking }, set: { showing in
      if showing { reconnecting = nil }
      picking = showing
    }))
      .onAppear { vault.resume() }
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
          vault.foreground()
        }
      }
      .overlay {
        if vault.loading {
          ProgressView(text(key: .loading)).padding(Tokens.space6).background(.regularMaterial)
        } else if !vault.taskEditing { DownloadProgress() }
      }
      .alert(
        text(key: .lostAccess),
        isPresented: Binding(get: { vault.lostAccess }, set: { vault.lostAccess = $0 })
      ) {
        Button(text(key: .pickAgain)) {
          reconnecting = vault.lostVault
          picking = true
        }
        Button(text(key: .close), role: .cancel) {}
      }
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
          guard let url = try result.get().first else { reconnecting = nil; return }
          if reconnecting != nil { picked = url } else { vault.open(url) }
        } catch {
          reconnecting = nil
          if (error as? CocoaError)?.code == .userCancelled { return }
          vault.error = error.localizedDescription
        }
      } onCancellation: {
        reconnecting = nil
        picked = nil
      }
      .alert(
        text(key: .continueVault),
        isPresented: Binding(get: { picked != nil }, set: { if !$0 { picked = nil } }),
        presenting: picked
      ) { url in
        let previous = reconnecting
        Button(text(key: .reconnect)) {
          reconnecting = nil
          vault.open(url, continuing: previous)
        }
        if !vault.composing && !vault.taskEditing {
          Button(text(key: .openFolder)) {
            reconnecting = nil
            vault.open(url)
          }
        }
        Button(text(key: .cancel), role: .cancel) { reconnecting = nil }
      } message: { url in
        if let previous = reconnecting {
          Text(previous.displayLocation + "/" + previous.name + "\n→ " + Recent.locationDescription(url.path))
        }
      }
      .alert(
        text(key: .error),
        isPresented: Binding(get: { vault.error != nil }, set: { if !$0 { vault.error = nil } })
      ) {
        Button(text(key: .close), role: .cancel) {}
      } message: {
        Text(vault.error ?? "")
      }
      .environment(vault).environment(fonts).environment(\.colors, colors)
      .foregroundStyle(Color(rgba: colors.text)).tint(Color(rgba: colors.text))
  }
}

struct VaultChooser: View {
  @Environment(\.dismiss) var dismiss
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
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
                if !vault.name.isEmpty && vault.readOnly {
                  Pixel("check", Tokens.iconSm).foregroundStyle(Color(rgba: colors.accent))
                }
              }.frame(minHeight: Tokens.rowIos).contentShape(Rectangle())
            }
          }
          if !vault.recents.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
              Text(text(key: .recents)).font(fonts.interface.font(21, bold: true))
              ForEach(vault.recents) { recent in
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
                  } else {
                    Button {
                      vault.recents.removeAll { $0.id == recent.id }
                    } label: {
                      Pixel("close", Tokens.iconSm).frame(
                        width: Tokens.rowIos, height: Tokens.rowIos)
                    }.accessibilityLabel(text(key: .remove))
                  }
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
  }
}

struct DownloadProgress: View {
  @Environment(Vault.self) private var vault
  var body: some View {
    if let path = vault.downloading {
      VStack {
        ProgressView(text(key: .downloading))
        Text(path)
        Button(text(key: .cancel)) { vault.cancelDownload() }
      }.padding(Tokens.space6).background(.regularMaterial)
    }
  }
}
