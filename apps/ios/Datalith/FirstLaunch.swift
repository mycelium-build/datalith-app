import SwiftUI
import UniformTypeIdentifiers

struct FirstLaunch: View {
  @Environment(\.colorScheme) var scheme
  @State private var vault = Vault()
  @ScaledMetric(relativeTo: .body) private var bodyPoints: CGFloat = 17
  @State private var fonts = Typography()
  @State private var picking = false
  @State private var settings = false
  var body: some View {
    let colors = palette(dark: scheme == .dark)
    SlidingDrawer(picking: $picking, settings: $settings)
      .sensoryFeedback(.error, trigger: vault.failedSave)
      .fileImporter(isPresented: $picking, allowedContentTypes: [.folder]) { result in
        do { vault.open(try result.get()) } catch CocoaError.userCancelled { return } catch {
          vault.error = error.localizedDescription
        }
      }
      .sheet(isPresented: $settings) { Settings() }
      .alert(
        text(key: .error),
        isPresented: Binding(get: { vault.error != nil }, set: { if !$0 { vault.error = nil } })
      ) {
        Button(text(key: .close), role: .cancel) {}
      } message: {
        Text(vault.error ?? "")
      }
      .environment(vault).environment(fonts).environment(\.colors, colors)
      .onChange(of: bodyPoints, initial: true) { fonts.bodyPoints = bodyPoints }
      .tint(Color(rgba: colors.accent))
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
            Text(text(key: .appName)).font(fonts.heading(brand: true))
              .accessibilityAction(named: "Open drawer") { vault.drawer = true }
            Spacer(minLength: Tokens.space8)
          } else {
            Button {
              if !vault.name.isEmpty { dismiss() }
              vault.documentation()
            } label: {
              HStack(spacing: Tokens.space3) {
                Pixel("book")
                Text(text(key: .documentation)).font(fonts.interface.font())
                Spacer()
                if !vault.name.isEmpty && vault.readOnly {
                  Pixel("check", Tokens.iconSm).foregroundStyle(.tint)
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
                      Pixel("folder", Tokens.iconLg).foregroundStyle(.tint)
                      VStack(alignment: .leading) {
                        Text(recent.name).font(fonts.interface.font(17, bold: true))
                        Text(recent.displayLocation).font(fonts.interface.font(14)).foregroundStyle(
                          .secondary)
                      }
                      Spacer()
                    }.contentShape(Rectangle())
                  }
                  if recent.id == vault.activeID {
                    Pixel("check", Tokens.iconSm).foregroundStyle(.tint).frame(width: Tokens.rowIos)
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
                Text(text(key: .openDocumentation))
              }
              .frame(maxWidth: .infinity, minHeight: Tokens.rowIos).foregroundStyle(
                Color(rgba: colors.textLink))
            }.accessibilityIdentifier("openDocumentation")
          }
        }.font(fonts.interface.font(18, bold: true)).buttonStyle(.plain)
          .padding(Tokens.space6).frame(maxWidth: Tokens.measure, minHeight: geo.size.height)
      }.frame(maxWidth: .infinity).background(Color(rgba: colors.surfaceBar))
    }
  }
}
