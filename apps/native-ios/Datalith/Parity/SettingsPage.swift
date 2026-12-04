import SwiftUI

// The generic renderer of a settings page (architecture §12.4): its title, then each group of rows
// the core lists, each drawn by its SettingControl. No page has rows of its own here.

struct SettingsPageView: View {
  let page: SettingsPage
  let dispatch: (Action) -> Void
  @Environment(\.dynamicTypeSize) private var size

  private var heading: some View {
    Text(page.title).themeFont(.headings, .headline, size: 20).accessibilityAddTraits(.isHeader)
  }

  var body: some View {
    List {
      ForEach(Array(page.groups.enumerated()), id: \.offset) { _, group in
        Section {
          ForEach(group.rows, id: \.key) { row in
            SettingRowView(row: row, dispatch: dispatch).listRowBackground(Theme.panel)
          }
        } header: {
          if let title = group.title {
            Text(title).themeFont(.headings, .footnote).foregroundStyle(Theme.muted)
          }
        }
      }
    }
    .accessibilityIdentifier(page.surfaceKey)
    .listStyle(.insetGrouped).scrollContentBackground(.hidden)
    .background(Theme.canvas)
    .themeFont().foregroundStyle(Theme.ink).tint(Color(uiColor: Theme.primary))
    .navigationTitle(size.isAccessibilitySize ? String() : page.title).navigationBarTitleDisplayMode(.inline)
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
    // The page's screen key, on its own element: the list carries the surface's.
    .overlay(alignment: .topLeading) {
      Color.clear.frame(width: 1, height: 1)
        .accessibilityElement().accessibilityLabel(page.title).accessibilityIdentifier(page.key)
    }
  }
}
