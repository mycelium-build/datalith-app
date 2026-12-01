import SwiftUI

struct FontSettings: View {
  @State var mode: ThemeMode
  private let library = ThemeLibrary.shared

  var body: some View {
    let variant = library.current(mode)
    List {
      Picker("Variant", selection: $mode) {
        ForEach(ThemeMode.allCases, id: \.self) { Text($0.label).tag($0) }
      }.pickerStyle(.segmented).listRowBackground(Theme.canvas)
      Section {
        ForEach(FontRole.allCases, id: \.self) { role in
          NavigationLink {
            FontPicker(role: role, variant: variant)
          } label: {
            LabeledContent(role.rawValue.capitalized, value: library.family(role, in: variant))
              .themeFont(role, variant: variant)
          }.accessibilityIdentifier("fonts." + role.rawValue)
        }
      }.listRowBackground(Theme.panel)
      Section {
        VStack(alignment: .leading, spacing: 8) {
          Text("Field notes").themeFont(.headings, .title2, variant: variant)
          Text("Follow the thread to the next note.").themeFont(.reading, variant: variant)
          Text("build()").themeFont(.code, variant: variant).padding(4).background(variant.color("muted.background"))
        }.foregroundStyle(variant.color("foreground")).padding(.vertical, 6)
      }.listRowBackground(variant.color("background"))
      Button("Reset to theme defaults") { library.resetFonts(variant) }
        .disabled(library.overrides[variant.name]?.isEmpty ?? true)
        .listRowBackground(Theme.panel)
    }.settingsPage("Fonts")
  }
}

private struct FontPicker: View {
  @Environment(\.dismiss) private var dismiss
  let role: FontRole
  let variant: ThemeVariant
  private let library = ThemeLibrary.shared

  var body: some View {
    let current = library.overrides[variant.name]?[role.rawValue]
    let themeDefault = ThemeFonts.themeDefault(role, in: variant)
    List {
      SettingsChoice(title: "Default (\(themeDefault))", selected: current == nil, family: themeDefault) {
        choose(nil)
      }.listRowBackground(Theme.panel)
      ForEach(ThemeFonts.available, id: \.self) { family in
        SettingsChoice(title: family, selected: current == family, family: family) { choose(family) }
          .accessibilityIdentifier("font." + family)
      }.listRowBackground(Theme.panel)
    }.settingsPage(role.rawValue.capitalized)
  }

  private func choose(_ family: String?) {
    library.setFont(family, role: role, variant: variant)
    dismiss()
  }
}
