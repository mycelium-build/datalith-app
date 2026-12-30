import SwiftUI

struct SettingsView: View {
  private let settings = Preferences.shared

  var body: some View {
    NavigationStack {
      SettingsPage("Settings") {
        Text("General").textStyle(.uiSection)
        Text("Open documents in").textStyle(.uiStrong)
        Picker("Open documents in", selection: Binding(get: { settings.opening.mode }, set: settings.openIn)) {
          Text("Reading").tag(OpeningMode.reading)
          Text("Writing").tag(OpeningMode.editing)
        }.pickerStyle(.segmented)
        Text("Search results").textStyle(.uiStrong)
        Picker("Search results", selection: Binding(
          get: { settings.searchLimit }, set: { settings.set("searchLimit", String($0)) }
        )) {
          ForEach(searchLimits().choices, id: \.self) { Text($0, format: .number).tag($0) }
        }.pickerStyle(.segmented)
        Toggle(isOn: settings.toggle("doneLast")) {
          SettingLabel(icon: .todo, title: "Done tasks at the bottom")
        }.tint(Colors.accent).padding(.bottom, Tokens.fib13)
        Text("Appearance").textStyle(.uiSection)
        Picker("Appearance", selection: Binding(get: { settings.appearance.mode }, set: settings.use)) {
          Text("System").tag(ThemePreference.system)
          Text("Light").tag(ThemePreference.light)
          Text("Dark").tag(ThemePreference.dark)
        }.pickerStyle(.segmented)
        NavigationLink {
          ThemeGallery()
        } label: {
          SettingLabel(icon: .palette, title: "Themes", detail: themes, arrow: .chevronRight)
        }
        NavigationLink {
          FontSettings()
        } label: {
          SettingLabel(icon: .type, title: "Fonts", arrow: .chevronRight)
        }
        Text("App").textStyle(.uiSection).padding(.top, Tokens.fib13)
        NavigationLink {
          AboutDatalith()
        } label: {
          SettingLabel(icon: .note, title: "About", arrow: .chevronRight)
        }
      }
      .sheetClose()
    }
    .tint(Colors.text)
    .presentationBackground(Colors.surface)
    .overlay(alignment: .bottom) {
      if let message = settings.failure { FileMessage(message: message, dismiss: settings.dismissError, error: true) }
    }
  }

  private var themes: String {
    [settings.light, settings.dark].compactMap { $0?.variant.name }.joined(separator: " · ")
  }
}

struct SettingsPage<Content: View>: View {
  let title: String
  let content: Content

  init(_ title: String, @ViewBuilder content: () -> Content) {
    self.title = title
    self.content = content()
  }

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: Tokens.fib13) { content }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(Tokens.marginIos)
    }
    .foregroundStyle(Colors.text)
    .background(Colors.surface)
    .horizontalSheetBar()
    .navigationTitle(title)
    .navigationBarTitleDisplayMode(.inline)
    .buttonStyle(TouchStyle())
  }
}

private struct SettingLabel: View {
  let icon: Icon
  let title: String
  var detail: String?
  var arrow: Icon?

  var body: some View {
    HStack(spacing: Tokens.fib13) {
      PixelIcon(icon)
      VStack(alignment: .leading, spacing: Tokens.fib3) {
        Text(title)
        if let detail { Text(detail).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted) }
      }
      Spacer()
      if let arrow { PixelIcon(arrow, size: Tokens.iconSm).foregroundStyle(Colors.textMuted) }
    }
    .frame(minHeight: Tokens.rowIos)
    .contentShape(Rectangle())
  }
}

private struct FontSettings: View {
  private let settings = Preferences.shared

  var body: some View {
    SettingsPage("Fonts") {
      style("Note title", "serifTitle")
      style("Headings in the note", "serifHeadings")
      Divider()
      Text("My notes").textStyle(.noteTitle)
      Text("Headings").textStyle(.h2)
      Text("This is the text of a note.").textStyle(.body)
      Divider()
      ForEach(FontRole.allCases, id: \.self) { role in
        let name = role == .serif ? "Serif font" : role.rawValue
        NavigationLink {
          choices(role, title: name)
        } label: {
          HStack {
            VStack(alignment: .leading, spacing: Tokens.fib3) {
              Text(name).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
              label(settings.font(role))
            }
            Spacer()
            PixelIcon(.chevronRight, size: Tokens.iconSm).foregroundStyle(Colors.textMuted)
          }
          .frame(minHeight: Tokens.rowIos).contentShape(Rectangle())
        }
      }
    }
  }

  private func style(_ title: String, _ key: String) -> some View {
    VStack(alignment: .leading, spacing: Tokens.fib8) {
      Text(title).textStyle(.uiStrong)
      Picker(title, selection: settings.toggle(key)) {
        Text("Pixel").tag(false)
        Text("Serif").tag(true)
      }.pickerStyle(.segmented)
    }
  }

  private func choices(_ role: FontRole, title: String) -> some View {
    SettingsPage(title) {
      ForEach(role.choices, id: \.self) { family in
        if role == .reading && family == FontFamily.serifs.first { Text("Serif").textStyle(.uiSection) }
        Button { settings.set(role.key, family.rawValue) } label: {
          HStack {
            label(family)
            Spacer()
            if settings.font(role) == family {
              PixelIcon(.check, size: Tokens.iconSm).foregroundStyle(Colors.accent)
            }
          }
          .frame(minHeight: Tokens.rowIos)
          .contentShape(Rectangle())
        }
      }
    }
  }

  private func label(_ family: FontFamily) -> some View {
    Text(family.rawValue).font(.custom(family.postScriptName(weight: 400), size: 17, relativeTo: .body))
  }
}

private struct AboutDatalith: View {
  private let details = mobileAbout(appVersion: workspaceVersion())

  var body: some View {
    SettingsPage("About") {
      VStack(spacing: Tokens.fib13) {
        DatalithLogo()
        Text("Datalith").textStyle(.brandHero)
        Text("Version \(details.appVersion)").foregroundStyle(Colors.textMuted)
      }
      .frame(maxWidth: .infinity)
      .padding(.bottom, Tokens.fib21)
      link("Documentation", details.docsUrl)
      link("Privacy", details.privacyUrl)
      link("Terms of Use", details.termsUrl)
      NavigationLink {
        SettingsPage("Licenses") {
          ForEach([LicenseDocument.mit, .overview, .notices], id: \.self) { document in
            NavigationLink(licenseTitle(document: document)) {
              let lines = licenseText(document: document).components(separatedBy: "\n")
              ScrollView {
                LazyVStack(alignment: .leading) {
                  ForEach(lines.indices, id: \.self) { index in Text(verbatim: lines[index]).textStyle(.uiSecondary) }
                }.padding(Tokens.marginIos)
              }
              .horizontalSheetBar()
              .navigationTitle(licenseTitle(document: document))
              .background(Colors.surface)
            }
            .frame(minHeight: Tokens.rowIos)
          }
        }
      } label: {
        SettingLabel(icon: .file, title: "Licenses", arrow: .chevronRight)
      }
      link("Source Code", details.sourceUrl)
      Text(details.copyright).textStyle(.caption).foregroundStyle(Colors.textMuted)
    }
  }

  @ViewBuilder private func link(_ title: String, _ url: String) -> some View {
    if let url = URL(string: url) {
      Link(destination: url) { SettingLabel(icon: .link, title: title, arrow: .arrowUpRight) }
    }
  }
}
