import SwiftUI
import UniformTypeIdentifiers

struct FirstLaunch: View {
  @Environment(\.colorScheme) var scheme
  @State private var vault = Vault()
  @State private var fonts = Typography()
  @State private var picking = false
  @State private var settings = false
  var body: some View {
    let colors = palette(dark: scheme == .dark)
    ZStack(alignment: .leading) {
      if vault.name.isEmpty {
        Home(picking: $picking)
      } else {
        NavigationStack { Document().id(vault.current?.path) }
        if vault.drawer {
          Color.primary.opacity(0.35).ignoresSafeArea().onTapGesture { vault.drawer = false }
          Drawer(picking: $picking, settings: $settings)
            .containerRelativeFrame(.horizontal) { width, _ in min(width * 0.86, Tokens.measure / 2)
            }
            .transition(.move(edge: .leading))
        }
      }
    }
    .animation(.snappy, value: vault.drawer)
    .fileImporter(isPresented: $picking, allowedContentTypes: [.folder]) { result in
      do { vault.open(try result.get()) } catch { vault.error = error.localizedDescription }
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
    .tint(Color(rgba: colors.accent))
  }
}

private struct Home: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Binding var picking: Bool
  var body: some View {
    GeometryReader { geo in
      ScrollView {
        VStack(spacing: Tokens.space4) {
          Spacer(minLength: Tokens.space6)
          Image("datalith").resizable().interpolation(.none).scaledToFit().frame(
            height: Tokens.space12 + Tokens.space12)
          Text(text(key: .appName)).font(fonts.heading(brand: true))
          Spacer(minLength: Tokens.space8)
          if !vault.recents.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
              Text(text(key: .recents)).font(fonts.interface.font(21, bold: true))
              ForEach(vault.recents) { recent in
                HStack {
                  Button {
                    vault.reopen(recent)
                  } label: {
                    HStack(spacing: Tokens.space3) {
                      Pixel("folder", Tokens.iconLg).foregroundStyle(.tint)
                      VStack(alignment: .leading) {
                        Text(recent.name).bold()
                        Text(recent.location).font(fonts.interface.font(14)).foregroundStyle(
                          .secondary)
                      }
                      Spacer()
                    }.contentShape(Rectangle())
                  }
                  Button {
                    vault.recents.removeAll { $0.id == recent.id }
                  } label: {
                    Pixel("close", Tokens.iconSm).frame(width: Tokens.rowIos, height: Tokens.rowIos)
                  }.accessibilityLabel(text(key: .remove))
                }.frame(minHeight: Tokens.space12 + Tokens.space6)
                Divider()
              }
            }.padding(.bottom, Tokens.space4)
          }
          Button {
            picking = true
          } label: {
            HStack {
              Pixel("folder")
              Text(text(key: .openFolder))
            }
            .frame(maxWidth: .infinity, minHeight: Tokens.space12 + Tokens.space2)
            .foregroundStyle(Color(rgba: colors.textOnAccent)).background(
              Color(rgba: colors.accent))
          }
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
        }.font(fonts.interface.font(18, bold: true)).buttonStyle(.plain)
          .padding(Tokens.space6).frame(maxWidth: Tokens.measure, minHeight: geo.size.height)
      }.frame(maxWidth: .infinity).background(Color(rgba: colors.surfaceBar))
    }
  }
}
