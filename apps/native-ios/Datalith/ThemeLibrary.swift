import SwiftUI

@Observable
final class ThemeLibrary {
  static let shared = ThemeLibrary()
  let bundled: [ThemeFamily]
  private(set) var custom: [ThemeFamily]
  private(set) var variants: [String: ThemeVariant]
  private var slots: ThemeSlots
  private(set) var overrides: [String: [String: String]]
  private(set) var revision = 0

  var preference: AppearancePreference {
    didSet {
      AppSettings.defaults.set(preference.rawValue, forKey: "theme.appearance")
      revision += 1
      publishBarTheme()
    }
  }

  private init() {
    let defaults = AppSettings.defaults
    let urls = Bundle.main.urls(forResourcesWithExtension: "json", subdirectory: "themes") ?? []
    let builtins = urls.compactMap { url -> ThemeFamily? in
      try? ThemeFamily.parse(Data(contentsOf: url))
    }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    bundled = builtins
    let files = (try? FileManager.default.contentsOfDirectory(at: Self.importDirectory,
      includingPropertiesForKeys: nil)) ?? []
    let saved = files.filter { $0.pathExtension == "json" }.compactMap { url -> ThemeFamily? in
      try? JSONDecoder().decode(ThemeFamily.self, from: Data(contentsOf: url))
    }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    custom = saved
    variants = Dictionary((builtins + saved).flatMap(\.variants).map { ($0.name, $0) },
                          uniquingKeysWith: { first, _ in first })
    slots = ThemeSlots(light: defaults.string(forKey: "theme.light") ?? "Datalith Light",
                       dark: defaults.string(forKey: "theme.dark") ?? "Datalith Dark")
    overrides = defaults.dictionary(forKey: "theme.fonts") as? [String: [String: String]] ?? [:]
    preference = AppearancePreference(rawValue: defaults.string(forKey: "theme.appearance") ?? "") ?? .system
    publishBarTheme()
  }

  private func publishBarTheme() {
    ShareBarTheme(light: current(.light).colors["background"] ?? 0xffffffff,
                  dark: current(.dark).colors["background"] ?? 0x0a0a0aff,
                  preference: preference.rawValue).publish()
  }

  func current(_ mode: ThemeMode) -> ThemeVariant { slots.resolve(mode, in: variants) }

  func apply(_ variant: ThemeVariant) {
    slots.apply(variant)
    publishBarTheme()
    AppSettings.defaults.set(variant.name, forKey: "theme." + variant.mode.rawValue)
    revision += 1
  }

  private static var importDirectory: URL {
    #if DEBUG
    if let suite = ProcessInfo.processInfo.environment["DatalithSettingsSuite"],
       let id = UUID(uuidString: suite) {
      return URL.temporaryDirectory.appending(path: "ThemeTests/" + id.uuidString, directoryHint: .isDirectory)
    }
    #endif
    return URL.applicationSupportDirectory.appending(path: "Themes", directoryHint: .isDirectory)
  }

  @MainActor func importFile(_ url: URL) async throws {
    let data = try await Task.detached(priority: .userInitiated) { try Self.read(url) }.value
    let family = try ThemeFamily.parse(data, existing: bundled + custom)
    let directory = Self.importDirectory
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    let file = directory.appendingPathComponent(UUID().uuidString + ".json")
    try JSONEncoder().encode(family).write(to: file, options: .atomic)
    custom.append(family)
    custom.sort { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    for variant in family.variants { variants[variant.name] = variant }
  }

  private static func read(_ url: URL) throws -> Data {
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    // A provider may need to download the document before reading it.
    var error: NSError?
    var result: Result<Data, Error>?
    NSFileCoordinator().coordinate(readingItemAt: url, options: [], error: &error) { local in
      result = Result { try Data(contentsOf: local) }
    }
    if let error { throw error }
    guard let result else { throw CocoaError(.fileReadUnknown) }
    return try result.get()
  }

  func setFont(_ family: String?, role: FontRole, variant: ThemeVariant) {
    overrides[variant.name, default: [:]][role.rawValue] = family
    persistFonts()
  }

  func resetFonts(_ variant: ThemeVariant) {
    overrides.removeValue(forKey: variant.name)
    persistFonts()
  }

  private func persistFonts() {
    AppSettings.defaults.set(overrides, forKey: "theme.fonts")
    revision += 1
  }

  func family(_ role: FontRole, in variant: ThemeVariant) -> String {
    overrides[variant.name]?[role.rawValue] ?? ThemeFonts.themeDefault(role, in: variant)
  }

  var colorScheme: ColorScheme? {
    switch preference { case .system: nil; case .light: .light; case .dark: .dark }
  }
}

extension ThemeMode {
  init(_ scheme: ColorScheme) { self = scheme == .dark ? .dark : .light }
}

private extension ThemeFamily {
  static func parse(_ data: Data, existing: [ThemeFamily] = []) throws -> Self {
    do {
      let family = try parseThemeFamily(data: data, families: existing.map(\.name),
                                        variants: existing.flatMap(\.variants).map(\.name))
      return Self(name: family.name, variants: family.variants.map {
        ThemeVariant(name: $0.name, mode: $0.dark ? .dark : .light, colors: $0.colors, fonts: $0.fonts)
      })
    } catch ThemeImportError.Invalid(let message) {
      throw NSError(domain: "Datalith.Theme", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
    }
  }
}
