import SwiftUI

enum FontRole: String, CaseIterable {
  case interface = "Interface"
  case reading = "Reading"
  case code = "Code"
  case serif = "Serif"

  var key: String { "font" + rawValue }

  var choices: [FontFamily] {
    switch self {
    case .interface: FontFamily.interfaceFonts
    case .reading: FontFamily.interfaceFonts + FontFamily.serifs
    case .code: FontFamily.codeFonts
    case .serif: FontFamily.serifs
    }
  }
}

@Observable final class Preferences {
  static let shared = Preferences()
  private(set) var opening = OpeningPreference(mode: .reading, saved: nil)
  private(set) var appearance = AppearancePreference(mode: .system, saved: nil)
  private(set) var light: ThemeChoice?
  private(set) var dark: ThemeChoice?
  private(set) var failure: String?
  private var values: [String: String] = [:]

  private init() {
    do {
      values = try readSettings()
      opening = try openingPreference()
      appearance = try appearancePreference()
      try refreshThemes()
    } catch { failure = "Couldn’t load all your settings." }
  }

  var scheme: ColorScheme? {
    switch appearance.mode {
    case .system: nil
    case .light: .light
    case .dark: .dark
    }
  }

  var interface: FontFamily { font(.interface) }
  var reading: FontFamily { font(.reading) }
  var code: FontFamily { font(.code) }
  var title: FontFamily { flag("serifTitle") ? font(.serif) : .pixeloidSans }
  var heading: FontFamily { flag("serifHeadings") ? font(.serif) : .pixeloidSans }

  func font(_ role: FontRole) -> FontFamily {
    let saved = values[role.key]
    return role.choices.first { $0.rawValue == saved } ?? role.choices[0]
  }

  var searchLimit: Int32 {
    let limits = searchLimits()
    return limits.choices.first { String($0) == values["searchLimit"] } ?? limits.defaultLimit
  }

  func flag(_ key: String) -> Bool { values[key] == "true" }

  func toggle(_ key: String) -> Binding<Bool> {
    Binding(get: { self.flag(key) }, set: { self.set(key, String($0)) })
  }

  func set(_ key: String, _ value: String) {
    save {
      try setSetting(key: key, expected: values[key], value: value)
      values[key] = value
    }
  }

  func openIn(_ mode: OpeningMode) {
    save {
      try chooseOpeningMode(expected: opening.saved, mode: mode)
      opening = try openingPreference()
    }
  }

  func use(_ mode: ThemePreference) {
    save {
      try chooseAppearance(expected: appearance.saved, mode: mode)
      appearance = try appearancePreference()
    }
  }

  func theme(_ night: Bool) -> ThemeChoice? { night ? dark : light }

  func color(_ role: KeyPath<Palette, UInt32>?, dark: Bool, fallback: UInt32) -> UInt32 {
    guard let role, let variant = theme(dark)?.variant, variant.family != "Datalith" else { return fallback }
    return variant.colors[keyPath: role]
  }

  func select(_ variant: ThemeVariant) {
    save {
      try chooseTheme(dark: variant.dark, expected: theme(variant.dark)?.saved, name: variant.name)
      try refreshThemes()
    }
  }

  func refreshThemes() throws {
    light = try currentTheme(dark: false)
    dark = try currentTheme(dark: true)
    failure = light?.message ?? dark?.message
  }

  func dismissError() { failure = nil }

  private func save(_ change: () throws -> Void) {
    do { try change() }
    catch { failure = "Couldn’t save this setting." }
  }
}
