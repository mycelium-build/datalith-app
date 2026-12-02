import SwiftUI

struct LicensesView: View {
  var body: some View {
    List(LicenseNotice.all) { entry in
      NavigationLink(entry.title) {
        ScrollView {
          Text(verbatim: entry.text).themeFont(.code, .footnote, family: "SF Mono")
            .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding()
        }.settingsPage(entry.title)
      }.listRowBackground(Theme.panel)
    }.settingsPage("Licenses")
  }
}
