import SwiftUI
import UniformTypeIdentifiers

struct ThemeGallery: View {
  let directory: URL?
  @Bindable private var library = ThemeLibrary.shared
  @Environment(\.dynamicTypeSize) private var size
  @State private var query = ""
  @State private var picking = false
  @State private var toast: VaultToast?

  var body: some View {
    GeometryReader { geometry in
      ScrollView {
        VStack(alignment: .leading, spacing: 12) {
          Picker("Appearance", selection: $library.preference) {
            ForEach(AppearancePreference.allCases, id: \.self) { Text($0.rawValue.capitalized).tag($0) }
          }.pickerStyle(.segmented)
          HStack {
            Pixel("search").foregroundStyle(Theme.muted)
            TextField("Search themes", text: $query).autocorrectionDisabled().textInputAutocapitalization(.never).submitLabel(.search)
          }.padding(10).background(Theme.panel, in: RoundedRectangle(cornerRadius: 8))
          heading("Custom")
          Button("Import…") { picking = true }.frame(minHeight: 44).accessibilityIdentifier("theme.import")
          cards(library.custom, width: geometry.size.width)
          heading("Built-in")
          cards(library.bundled, width: geometry.size.width)
        }.padding()
      }
    }.settingsPage("Theme")
      .overlay(alignment: .bottom) {
        if let toast { ToastView(toast: toast, undo: {}).padding(.bottom).accessibilityIdentifier("theme.error") }
      }
      .task(id: toast?.id) {
        guard let toast else { return }
        UIAccessibility.post(notification: .announcement, argument: toast.message)
        try? await Task.sleep(for: .seconds(5))
        if !Task.isCancelled { self.toast = nil }
      }
      .fileImporter(isPresented: $picking, allowedContentTypes: [.json]) { result in
        Task {
          do {
            try await library.importFile(result.get())
            query = ""
          } catch {
            if (error as NSError).code != NSUserCancelledError {
              toast = VaultToast(message: "Couldn’t import theme. " + error.localizedDescription, undo: nil)
            }
          }
        }
      }
      .fileDialogDefaultDirectory(directory)
  }

  private func heading(_ text: String) -> some View {
    Text(text).themeFont(.headings, .headline).accessibilityAddTraits(.isHeader)
  }

  private func cards(_ families: [ThemeFamily], width: CGFloat) -> some View {
    let pad = UIDevice.current.userInterfaceIdiom == .pad
    let count = size.isAccessibilitySize ? 1 : pad && width >= 820 ? 4 : pad && width >= 500 ? 3 : 2
    return LazyVGrid(columns: Array(repeating: GridItem(.flexible(), alignment: .top), count: count), spacing: 12) {
      ForEach(families) { family in
        let variants = family.variants.filter {
          library.preference == .system || library.preference.rawValue == $0.mode.rawValue
        }
        if !variants.isEmpty, query.isEmpty || family.name.localizedStandardContains(query)
            || family.variants.contains(where: { $0.name.localizedStandardContains(query) }) {
          ThemeCard(family: family, variants: variants)
        }
      }
    }
  }
}

private struct ThemeCard: View {
  let family: ThemeFamily
  let variants: [ThemeVariant]
  @State private var preview: String?
  private let library = ThemeLibrary.shared

  var body: some View {
    let shown = variants.first { $0.name == preview } ?? variants.first { isActive($0) } ?? variants[0]
    let active = isActive(shown)
    VStack(alignment: .leading, spacing: 4) {
      Button { library.apply(shown) } label: {
        VStack(alignment: .leading, spacing: 6) {
          miniature(shown)
            .overlay(alignment: .topTrailing) {
              if active {
                Pixel("check").foregroundStyle(shown.color("primary.foreground")).padding(4)
                  .background(shown.color("primary.background"), in: Circle()).padding(4)
              }
            }
          Text(family.name).fontWeight(.semibold).fixedSize(horizontal: false, vertical: true)
        }.contentShape(Rectangle())
      }.buttonStyle(.plain)
        .accessibilityLabel("Use " + shown.name + " as the " + shown.mode.label.lowercased() + " theme")
        .accessibilityAddTraits(active ? .isSelected : [])
        .accessibilityIdentifier("theme.apply." + shown.name)
      TodoWrap(spacing: 4) {
        ForEach(variants) { variant in
          let label = variant.name.hasPrefix(family.name + " ")
            ? String(variant.name.dropFirst(family.name.count + 1)) : variant.mode.label
          Button { preview = variant.name } label: {
            Text(label).themeFont(.interface, .caption1).padding(.horizontal, 6).padding(.vertical, 3)
              .background(shown.name == variant.name ? Theme.selected : Theme.mutedSurface, in: Capsule())
              .frame(minHeight: 44)
          }.buttonStyle(.plain).accessibilityLabel("Preview " + variant.name)
            .accessibilityAddTraits(shown.name == variant.name ? .isSelected : [])
        }
      }
    }.padding(7).background(Theme.panel, in: RoundedRectangle(cornerRadius: 10))
      .overlay {
        RoundedRectangle(cornerRadius: 10).strokeBorder(active ? Color(uiColor: Theme.primary) : Theme.border,
                                                         lineWidth: active ? 2 : 1)
          .allowsHitTesting(false)
      }
  }

  private func isActive(_ variant: ThemeVariant) -> Bool { library.current(variant.mode).name == variant.name }

  private func miniature(_ v: ThemeVariant) -> some View {
    VStack(spacing: 0) {
      v.color("title_bar.background").frame(height: 7)
      HStack(spacing: 0) {
        VStack(alignment: .leading, spacing: 4) {
          v.color("sidebar.accent.background").frame(height: 5)
          v.color("sidebar.border").frame(width: 13, height: 3)
          v.color("sidebar.border").frame(width: 9, height: 3)
          Spacer(minLength: 0)
        }.padding(3).frame(width: 24).background(v.color("sidebar.background"))
        VStack(alignment: .leading, spacing: 3) {
          Text("Field notes").themeFont(.headings, .caption1, variant: v)
          Text("Follow the thread…").themeFont(.reading, .caption2, variant: v).foregroundStyle(v.color("muted.foreground"))
          Text("build()").themeFont(.code, .caption2, variant: v).background(v.color("muted.background"))
          ViewThatFits(in: .horizontal) {
            HStack(spacing: 4) { samples(v) }
            VStack(alignment: .leading) { samples(v) }
          }
        }.padding(5).frame(maxWidth: .infinity, alignment: .leading)
      }
    }.foregroundStyle(v.color("foreground")).background(v.color("background"))
      .clipShape(RoundedRectangle(cornerRadius: 5))
      .overlay { RoundedRectangle(cornerRadius: 5).strokeBorder(v.color("border")) }
      .accessibilityHidden(true)
  }

  @ViewBuilder private func samples(_ v: ThemeVariant) -> some View {
    Text("Open").themeFont(.interface, .caption2, variant: v).padding(.horizontal, 3)
      .foregroundStyle(v.color("primary.foreground")).background(v.color("primary.background"))
    Text("Atlas").underline().themeFont(.reading, .caption2, variant: v).foregroundStyle(v.color("link"))
    Circle().fill(v.color("accent.background")).frame(width: 5, height: 5)
  }
}
