import SwiftUI
import UniformTypeIdentifiers

@Observable final class Preferences {
  static let builtIns = builtInThemes()
  private(set) var appearance = AppearancePreference(mode: .system, saved: nil)
  private(set) var opening = OpeningPreference(mode: .reading, saved: nil)
  private(set) var choices = [Bool: ThemeChoice]()
  private(set) var personal = [PersonalTheme]()
  private(set) var removed: (name: String, action: DeletedTheme)?
  var error: String?

  init() {
    reload()
  }

  func reload() {
    do { appearance = try appearancePreference() }
    catch { self.error = text(key: .unavailable) }
    do { opening = try openingPreference() }
    catch { self.error = text(key: .unavailable) }
    for dark in [false, true] {
      do { choices[dark] = try currentTheme(dark: dark) }
      catch {
        let saved = try? readSettings()[dark ? "darkTheme" : "lightTheme"]
        let fallback = Self.builtIns.first { $0.dark == dark && $0.colors == palette(dark: dark) }
        let message = (saved ?? text(key: .themes)) + " · " + text(key: .unavailable)
        choices[dark] = fallback.map { ThemeChoice(variant: $0, saved: saved, message: message) }
      }
    }
  }

  func loadPersonal() {
    do { personal = try personalThemes() }
    catch {
      personal = []
      self.error = text(key: .personalThemes) + " · " + text(key: .unavailable)
    }
  }

  func setAppearance(_ mode: ThemePreference) {
    change { try chooseAppearance(expected: appearance.saved, mode: mode) }
  }

  func setMode(_ mode: OpeningMode) {
    change { try chooseOpeningMode(expected: opening.saved, mode: mode) }
  }

  func select(_ variant: ThemeVariant) {
    change {
      try chooseTheme(dark: variant.dark, expected: choices[variant.dark]?.saved, name: variant.name)
    }
  }

  private func change(_ write: () throws -> Void) {
    error = nil
    do { try write() }
    catch { self.error = text(key: error as? VaultError == .Conflict ? .conflict : .unavailable) }
    reload()
  }

  static func readTheme(_ url: URL) throws -> PersonalTheme {
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    let file = try FileHandle(forReadingFrom: url)
    defer { try? file.close() }
    let limit = Int(themeImportLimit())
    guard let data = try file.read(upToCount: limit + 1), data.count <= limit else {
      throw VaultError.Unavailable
    }
    return try importTheme(data: data)
  }

  func remove(_ theme: PersonalTheme) {
    change {
      removed = (theme.family, try deleteTheme(family: theme.family, expected: theme.revision))
    }
    loadPersonal()
  }

  func undo() {
    change {
      _ = try removed?.action.undo()
      removed = nil
    }
    loadPersonal()
  }

  func dismissUndo() { removed = nil }
}

struct Settings: View {
  @Environment(Preferences.self) private var preferences
  @Environment(\.colorScheme) private var scheme
  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: Tokens.space2) {
        section(.general)
        Text(text(key: .openDocumentsIn)).bold()
        Segments(first: .reading, second: .editing, secondSelected: Binding(
          get: { preferences.opening.mode == .editing },
          set: { preferences.setMode($0 ? .editing : .reading) }))
        section(.appearance)
        Segments<ThemePreference>(items: [(.system, .system), (.light, .light), (.dark, .dark)],
          selection: Binding(get: { preferences.appearance.mode }, set: preferences.setAppearance))
        NavigationLink {
          ThemeGallery(dark: scheme == .dark)
        } label: {
          let names = [false, true].compactMap { preferences.choices[$0]?.variant.name }
          settingsRow(text(key: .themes), icon: "palette", detail: names.joined(separator: " · "))
        }.accessibilityIdentifier("themes")
        NavigationLink { FontSettings() } label: { settingsRow(text(key: .fonts), icon: "variables") }
        section(.app)
        NavigationLink { About() } label: { settingsRow(text(key: .about), icon: "note") }
      }.padding(.horizontal, Tokens.space6).frame(maxWidth: Tokens.measure)
    }.settingsPage(text(key: .settings))
  }
}

private func section(_ key: TextKey) -> some View {
  Text(text(key: key)).font(.title2.bold()).accessibilityAddTraits(.isHeader)
    .padding(.top, Tokens.space6)
}

private func settingsRow(_ title: String, icon: String? = nil, detail: String? = nil, external: Bool = false) -> some View {
  HStack(spacing: Tokens.space2) {
    if let icon { Pixel(icon, Tokens.iconSm) }
    VStack(alignment: .leading) {
      Text(title)
      if let detail { Text(detail).font(.subheadline).foregroundStyle(.secondary) }
    }
    Spacer()
    Pixel(external ? "arrow-up-right" : "chevron-right", Tokens.iconSm).foregroundStyle(.secondary)
  }.frame(minHeight: Tokens.rowIos).contentShape(Rectangle())
}

extension View {
  func settingsPage(_ title: String) -> some View {
    modifier(SettingsPage(title: title))
  }
}

private struct SettingsPage: ViewModifier {
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  let title: String
  func body(content: Content) -> some View {
    content.font(fonts.interface.font()).buttonStyle(.plain)
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .themedSurface().navigationTitle(title).navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .principal) {
          Text(title).font(fonts.interface.font(bold: true)).foregroundStyle(Color(rgba: colors.text))
        }
      }
  }
}

struct Segments<Selection: Hashable>: View {
  let items: [(Selection, TextKey)]
  @Binding var selection: Selection
  @Environment(\.colors) private var colors
  @Environment(\.square) private var square

  var body: some View {
    let shape = RoundedRectangle(cornerRadius: square ? Tokens.radiusNone : Tokens.radiusFull)
    HStack(spacing: 0) {
      ForEach(items, id: \.0) { item, key in
        let selected = item == selection
        Button { selection = item } label: {
          Text(text(key: key)).bold(selected)
            .frame(maxWidth: .infinity, minHeight: Tokens.rowIos)
            .background(selected ? Color(rgba: colors.surface) : .clear, in: shape)
            .contentShape(Rectangle())
        }.accessibilityAddTraits(selected ? .isSelected : [])
      }
    }.padding(Tokens.spaceHalf).background(Color(rgba: colors.surfaceSunken), in: shape)
  }
}

extension Segments where Selection == Bool {
  init(first: TextKey, second: TextKey, secondSelected: Binding<Bool>) {
    self.init(items: [(false, first), (true, second)], selection: secondSelected)
  }
}

private struct ThemeGallery: View {
  @Environment(Preferences.self) private var preferences
  @Environment(\.colors) private var colors
  @State var dark: Bool
  @State private var importing = false
  @State private var loading = false
  @State private var position = ScrollPosition(idType: String.self)
  @ScaledMetric private var minimum = Tokens.rowIos * 3

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: Tokens.space2) {
        Button { importing = true } label: {
          commandLabel(.importTheme, "download")
            .frame(maxWidth: .infinity, minHeight: Tokens.rowIos)
            .overlay(Rectangle().strokeBorder(Color(rgba: colors.border), lineWidth: Tokens.borderWidth))
        }.disabled(loading)
        Segments(first: .light, second: .dark, secondSelected: $dark)
        section(.builtIn)
        grid(Preferences.builtIns)
        let personal = preferences.personal.flatMap(\.variants).filter { $0.dark == dark }
        if !personal.isEmpty {
          section(.personalThemes)
          grid(personal)
        }
      }.padding(Tokens.space6).frame(maxWidth: Tokens.measure)
    }
    .scrollPosition($position)
    .settingsPage(text(key: .themes))
    .onAppear { preferences.loadPersonal() }
    .fileImporter(isPresented: $importing, allowedContentTypes: [.json]) { result in
      Task {
        loading = true
        defer { loading = false }
        do {
          let url = try result.get()
          let family = try await Task.detached { try Preferences.readTheme(url) }.value
          preferences.error = nil
          preferences.loadPersonal()
          preferences.reload()
          if !family.variants.contains(where: { $0.dark == dark }) { dark.toggle() }
          position.scrollTo(id: family.variants.first { $0.dark == dark }?.name ?? family.family, anchor: .center)
          if !family.ignored.isEmpty {
            preferences.error = ([text(key: .ignoredThemeValues)] + family.ignored).joined(separator: "\n")
          }
        } catch { preferences.error = text(key: .themeImportFailed) }
      }
    }
  }

  private func grid(_ variants: [ThemeVariant]) -> some View {
    LazyVGrid(columns: [GridItem(.adaptive(minimum: minimum), spacing: Tokens.space3)],
              alignment: .leading, spacing: Tokens.space3) {
      ForEach(variants.filter { $0.dark == dark }, id: \.name) { variant in
        let selected = preferences.choices[dark]?.variant.name == variant.name
        Button { preferences.select(variant) } label: {
          VStack(alignment: .leading, spacing: Tokens.space1) {
            ThemePreview(variant: variant)
            HStack(spacing: Tokens.space1) {
              Text(variant.name).font(.subheadline.weight(selected ? .bold : .regular))
              Spacer(minLength: 0)
              if selected { Pixel("check", Tokens.iconSm).foregroundStyle(Color(rgba: colors.accent)) }
            }
          }.contentShape(Rectangle())
        }.accessibilityAddTraits(selected ? .isSelected : [])
          .id(variant.name)
          .contextMenu {
            if let family = preferences.personal.first(where: { $0.variants.contains(variant) }) {
              Button { preferences.remove(family) } label: { DeleteLabel() }
            }
          }
      }
    }.scrollTargetLayout()
  }
}

private struct ThemePreview: View {
  let variant: ThemeVariant
  var body: some View {
    let palette = variant.colors
    HStack(spacing: Tokens.space2) {
      Color(rgba: palette.surfaceSunken).aspectRatio(1, contentMode: .fit)
      VStack(alignment: .leading, spacing: Tokens.space1) {
        stripe(palette.text, length: 0.7)
        stripe(palette.textMuted, length: 1)
        stripe(palette.textMuted, length: 0.8)
        stripe(palette.accent, length: 0.4)
      }
    }.frame(height: Tokens.rowIos).padding(Tokens.space2)
      .background(Color(rgba: palette.surfaceBar)).accessibilityHidden(true)
  }

  private func stripe(_ ink: UInt32, length: CGFloat) -> some View {
    GeometryReader { proxy in
      Color(rgba: ink).frame(width: proxy.size.width * length)
    }.frame(height: Tokens.space1)
  }
}

private struct About: View {
  private let info = mobileAbout(
    appVersion: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
      ?? workspaceVersion())
  @Environment(\.colors) private var colors
  var body: some View {
    ScrollView {
      VStack(spacing: 0) {
        VStack(spacing: Tokens.space2) {
          if let path = Bundle.main.path(forResource: "datalith", ofType: "png"),
             let logo = UIImage(contentsOfFile: path) {
            Image(uiImage: logo).resizable().interpolation(.none).scaledToFit()
              .frame(height: Tokens.space12 + Tokens.space4).accessibilityHidden(true)
          }
          Heading(AttributedString(text(key: .appName)), brand: true, centered: true)
          Text(info.appVersion).foregroundStyle(.secondary)
          Text(info.description)
          Text(info.copyright + " · " + licenseTitle(document: .mit)).foregroundStyle(.secondary)
        }.multilineTextAlignment(.center).padding(.vertical, Tokens.space6)
        link(.documentation, info.docsUrl)
        link(.privacyPolicy, info.privacyUrl)
        link(.termsOfService, info.termsUrl)
        NavigationLink {
          ScrollView {
            VStack {
              ForEach([LicenseDocument.mit, .overview, .notices], id: \.self) { document in
                NavigationLink { LicensePage(document: document) } label: {
                  settingsRow(licenseTitle(document: document), icon: "note")
                }
              }
            }.padding(Tokens.space6).frame(maxWidth: Tokens.measure)
          }.settingsPage(text(key: .licenses))
        } label: { settingsRow(text(key: .viewLicenses)) }
        link(.viewReleaseSource, info.sourceUrl)
      }.padding(.horizontal, Tokens.space6).frame(maxWidth: Tokens.measure)
    }.settingsPage(text(key: .about))
  }

  @ViewBuilder private func link(_ key: TextKey, _ string: String) -> some View {
    if let url = URL(string: string) {
      Link(destination: url) { settingsRow(text(key: key), external: true) }
        .foregroundStyle(Color(rgba: colors.textLink))
    }
  }
}

private struct LicensePage: View {
  let document: LicenseDocument
  @State private var bodyText: String?
  var body: some View {
    ScrollView {
      if let bodyText {
        Text(bodyText).textSelection(.enabled).padding(Tokens.space6).frame(maxWidth: Tokens.measure)
      } else { ProgressView() }
    }.settingsPage(licenseTitle(document: document))
      .task { bodyText = await Task.detached { [document] in licenseText(document: document) }.value }
  }
}

struct PreferenceNotice: View {
  @Environment(Preferences.self) private var preferences
  @Environment(\.colors) private var colors
  @State private var dismissed: [String] = []

  var body: some View {
    let messages = [false, true].compactMap { preferences.choices[$0]?.message }
    let failure = preferences.error
    let removed = preferences.removed
    VStack(alignment: .leading, spacing: Tokens.space2) {
      if let failure {
        notice(failure) { preferences.error = nil }
      } else if !messages.isEmpty && messages != dismissed {
        notice(messages.joined(separator: "\n")) { dismissed = messages }
      }
      if let removed {
        HStack {
          Text(removed.name + text(key: .deleted))
          Spacer()
          Button(text(key: .undo)) { preferences.undo() }
            .foregroundStyle(Color(rgba: colors.textLink)).frame(minHeight: Tokens.rowIos)
        }.padding(.horizontal, Tokens.space4).background(Color(rgba: colors.surfaceBar))
          .task(id: ObjectIdentifier(removed.action)) {
            do { try await Task.sleep(for: .seconds(10)); preferences.dismissUndo() }
            catch {}
          }
      }
    }.onChange(of: messages) { dismissed = [] }
  }

  private func notice(_ message: String, close: @escaping () -> Void) -> some View {
    HStack {
      Text(message)
      Spacer()
      Button(action: close) { commandLabel(.close, "close") }.labelStyle(.iconOnly)
        .frame(width: Tokens.rowIos, height: Tokens.rowIos)
    }.padding(Tokens.space3).background(Color(rgba: colors.surfaceBar))
  }
}
