import Foundation

enum ThemeMode: String, Codable, CaseIterable {
  case light, dark
  var label: String { rawValue.capitalized }
}

enum AppearancePreference: String, CaseIterable {
  case system, light, dark
  func resolve(system: ThemeMode) -> ThemeMode { ThemeMode(rawValue: rawValue) ?? system }
}

enum FontRole: String, Codable, CaseIterable {
  case interface, reading, headings, code
}

struct ThemeVariant: Codable, Identifiable {
  let name: String
  let mode: ThemeMode
  let colors: [String: UInt32]
  let fonts: [String: String]
  var id: String { name }
}

struct ThemeSlots: Codable {
  var light = "Datalith Light"
  var dark = "Datalith Dark"

  mutating func apply(_ variant: ThemeVariant) {
    switch variant.mode {
    case .light: light = variant.name
    case .dark: dark = variant.name
    }
  }

  func resolve(_ mode: ThemeMode, in variants: [String: ThemeVariant]) -> ThemeVariant {
    if let selected = variants[mode == .dark ? dark : light], selected.mode == mode { return selected }
    let name = "Datalith " + mode.label
    return variants[name] ?? ThemeVariant(name: name, mode: mode, colors: [:], fonts: [:])
  }
}

struct ThemeFamily: Codable, Identifiable {
  let name: String
  let variants: [ThemeVariant]
  var id: String { name }
}
