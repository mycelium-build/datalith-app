import SwiftUI

enum AppSettings {
  // UI tests exercise persisted preferences across launches in their own suite.
  static let defaults: UserDefaults = {
    #if DEBUG
    if let suite = ProcessInfo.processInfo.environment["DatalithSettingsSuite"],
       let isolated = UserDefaults(suiteName: suite) { return isolated }
    #endif
    return .standard
  }()
}

enum DocumentOpenMode: String, CaseIterable {
  case reading, editing

  static let key = "defaultOpenMode"
  static var current: Self { Self(rawValue: AppSettings.defaults.string(forKey: key) ?? "") ?? .reading }

  /// "Open notes in" as the core's catalog names it: its group, its label and its options' labels
  /// (§11 decision 16). Settings itself moves into the core in S8.
  static let setting: SettingEntry = {
    let locale = Locale.current.identifier(.bcp47)
    guard let entry = catalog(locale: locale).settings.first(where: { $0.id == .generalOpenMode }) else {
      fatalError("The core's catalog has no \"Open notes in\"")
    }
    return entry
  }()

  /// This mode's name, in the core's words.
  var label: String {
    Self.setting.options.first { $0.key == rawValue }?.label ?? rawValue.capitalized
  }
}

struct SettingsView: View {
  let vault: URL?
  @Environment(\.colorScheme) private var scheme
  @AppStorage(DocumentOpenMode.key, store: AppSettings.defaults) private var openMode = DocumentOpenMode.reading
  private let library = ThemeLibrary.shared
  private static let build: [String: String] = {
    guard let url = Bundle.main.url(forResource: "BuildIdentity", withExtension: "plist"),
      let data = try? Data(contentsOf: url) else { return [:] }
    return (try? PropertyListDecoder().decode([String: String].self, from: data)) ?? [:]
  }()

  var body: some View {
    List {
      themedSection(DocumentOpenMode.setting.group ?? "") {
        NavigationLink {
          List {
            ForEach(DocumentOpenMode.allCases, id: \.self) { mode in
              SettingsChoice(title: mode.label, selected: openMode == mode) { openMode = mode }
            }.listRowBackground(Theme.panel)
          }.settingsPage(DocumentOpenMode.setting.label)
        } label: {
          LabeledContent(DocumentOpenMode.setting.label, value: openMode.label)
        }.accessibilityIdentifier("settings.openMode")
          .onChange(of: openMode) { _, mode in Core.shared.dispatch(.settingSet(id: .generalOpenMode, value: mode.rawValue)) }
      }.listRowBackground(Theme.panel)
      themedSection("Appearance") {
        let mode = library.preference.resolve(system: ThemeMode(scheme))
        let variant = library.current(mode)
        let family = (library.bundled + library.custom).first { $0.variants.contains { $0.name == variant.name } }
        NavigationLink { ThemeGallery(directory: vault == VaultService.documentation ? nil : vault) } label: {
          LabeledContent("Theme", value: family?.name ?? variant.name)
        }.accessibilityIdentifier("settings.theme")
        NavigationLink("Fonts") { FontSettings(mode: mode) }.accessibilityIdentifier("settings.fonts")
      }.listRowBackground(Theme.panel)
      themedSection("About") {
        HStack {
          Image("datalith60x60").resizable().interpolation(.none).frame(width: 36, height: 36)
            .accessibilityHidden(true)
          VStack(alignment: .leading) {
            Text("Datalith Native").themeFont(.headings, .headline)
            Text("\(Self.build["version"] ?? "") (\(Self.build["commit"] ?? ""))")
              .themeFont(.interface, .footnote).foregroundStyle(Theme.muted)
          }
        }.accessibilityElement(children: .combine)
        external("Privacy policy", "https://datalith.work/privacy/")
        external("Terms of service", "https://datalith.work/terms/")
        NavigationLink("Licenses") { LicensesView() }.accessibilityIdentifier("settings.licenses")
        external("Release source", "https://github.com/mycelium-build/datalith-app/releases/tag/" + (Self.build["tag"] ?? ""))
      }.listRowBackground(Theme.panel)
    }.settingsPage("Settings")
  }

  private func external(_ label: String, _ path: String) -> some View {
    Link(destination: URL(string: path)!) {
      HStack { Text(label); Spacer(); Pixel("arrow-up-right").foregroundStyle(Theme.muted) }
    }
  }
}

extension View {
  func settingsPage(_ title: String) -> some View { modifier(SettingsPage(title: title)) }
}

private struct SettingsPage: ViewModifier {
  @Environment(\.dynamicTypeSize) private var size
  let title: String

  private var heading: some View {
    Text(title).themeFont(.headings, .headline, size: 20).accessibilityAddTraits(.isHeader)
  }

  func body(content: Content) -> some View {
    content.listStyle(.insetGrouped).scrollContentBackground(.hidden).background(Theme.canvas)
      .themeFont().foregroundStyle(Theme.ink).tint(Color(uiColor: Theme.primary))
      .navigationTitle(size.isAccessibilitySize ? "" : title).navigationBarTitleDisplayMode(.inline)
      .toolbarVisibility(.hidden, for: .bottomBar)
      .toolbarVisibility(.visible, for: .navigationBar)
      .themedBars()
      .toolbar {
        ToolbarItem(placement: .principal) {
          if !size.isAccessibilitySize { heading }
        }.withoutSystemBarMaterial()
      }
      .safeAreaInset(edge: .top, spacing: 0) {
        if size.isAccessibilitySize {
          heading.fixedSize(horizontal: false, vertical: true).multilineTextAlignment(.center)
            .padding(.horizontal).frame(maxWidth: .infinity).background(Theme.canvas)
        }
      }
  }
}

struct SettingsChoice: View {
  let title: String
  let selected: Bool
  var family: String?
  let action: () -> Void
  var body: some View {
    Button(action: action) {
      HStack {
        Text(title).themeFont(family: family).foregroundStyle(Theme.ink)
        Spacer()
        if selected { Pixel("check").foregroundStyle(Color(uiColor: Theme.primary)) }
      }.contentShape(Rectangle())
    }.accessibilityAddTraits(selected ? .isSelected : [])
  }
}
