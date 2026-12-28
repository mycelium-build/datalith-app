import SwiftUI
import UniformTypeIdentifiers

struct ThemeGallery: View {
  private let settings = Preferences.shared
  @Environment(\.colorScheme) private var scheme
  @State private var night = false
  @State private var imported: [PersonalTheme] = []
  @State private var builtIn = builtInThemes()
  @State private var picking = false
  @State private var removing: PersonalTheme?
  @State private var removed: DeletedTheme?
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var added: String?
  @State private var failure: String?

  var body: some View {
    ScrollViewReader { reader in
      SettingsPage("Themes") {
        Button { picking = true } label: {
          HStack(spacing: Tokens.fib8) { PixelIcon(.download); Text("Import…").textStyle(.uiStrong) }
            .frame(maxWidth: .infinity, minHeight: Tokens.actionLg)
            .background(Colors.surfaceControl, in: .capsule)
        }
        Picker("Theme", selection: $night) {
          Text("Light").tag(false)
          Text("Dark").tag(true)
        }.pickerStyle(.segmented)
        personal
        Text("Built In").textStyle(.uiSection)
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Tokens.fib13), count: 2), spacing: Tokens.fib13) {
          ForEach(builtIn.filter { $0.dark == night }, id: \.name) { tile($0) }
        }
      }
      .onChange(of: added) {
        guard let added else { return }
        withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.3)) {
          reader.scrollTo(added, anchor: .center)
        }
      }
    }
    .onAppear {
      night = scheme == .dark
      reload()
    }
    .fileImporter(isPresented: $picking, allowedContentTypes: [.json, .plainText, .data]) { selection in
      if case .success(let url) = selection { load(url) }
    }
    .alert("Remove “\(removing?.family ?? "")”?", isPresented: Binding(
      get: { removing != nil }, set: { if !$0 { removing = nil } }
    ), presenting: removing) { family in
      Button("Remove", role: .destructive) { remove(family) }
      Button("Cancel", role: .cancel) {}
    }
    .safeAreaInset(edge: .bottom) {
      if let failure {
        FileMessage(message: failure, dismiss: { self.failure = nil }, error: true)
      } else if let added {
        FileMessage(message: "Imported “\(added)”", dismiss: { self.added = nil }).id(added)
      } else if let removed {
        FileMessage(message: "Theme removed", dismiss: { self.removed = nil }, undo: { restore(removed) })
      }
    }
  }

  @ViewBuilder private var personal: some View {
    if imported.contains(where: { $0.variants.contains(where: { $0.dark == night }) }) {
      Text("Imported").textStyle(.uiSection)
      ForEach(imported, id: \.family) { family in
        ForEach(family.variants.filter { $0.dark == night }, id: \.name) { variant in
          HStack {
            tile(variant)
            Button { removing = family } label: {
              PixelIcon(.trash).foregroundStyle(Colors.danger)
                .frame(width: Tokens.rowIos, height: Tokens.rowIos)
            }.accessibilityLabel("Remove \(family.family)")
          }.id(variant.name)
        }
      }
    }
  }

  private func tile(_ variant: ThemeVariant) -> some View {
    let selected = settings.theme(night)?.variant.name == variant.name
    return Button { settings.select(variant) } label: {
      VStack(alignment: .leading, spacing: Tokens.fib5) {
        ThemeSample(colors: variant.colors)
        HStack(spacing: Tokens.fib5) {
          Text(variant.name).textStyle(.uiSecondary)
          Spacer(minLength: 0)
          if selected { PixelIcon(.check, size: Tokens.iconSm).foregroundStyle(Colors.accent) }
        }
      }
    }
    .accessibilityAddTraits(selected ? .isSelected : [])
  }

  private func reload() {
    do {
      imported = try personalThemes()
      try settings.refreshThemes()
    } catch { failure = "Couldn’t load your themes." }
  }

  private func load(_ url: URL) {
    Task {
      do {
        let result = try await Task.detached {
          let scoped = url.startAccessingSecurityScopedResource()
          defer { if scoped { url.stopAccessingSecurityScopedResource() } }
          let limit = Int(themeImportLimit())
          let handle = try FileHandle(forReadingFrom: url)
          defer { try? handle.close() }
          guard let data = try handle.read(upToCount: limit + 1), data.count <= limit else {
            throw VaultError.Unavailable
          }
          return try importTheme(data: data)
        }.value
        reload()
        if let choice = result.variants.first(where: { $0.dark == night }) ?? result.variants.first {
          night = choice.dark
          settings.select(choice)
          added = choice.name
        }
      } catch { failure = "Couldn’t import this theme." }
    }
  }

  private func remove(_ family: PersonalTheme) {
    do {
      added = nil
      removed = try deleteTheme(family: family.family, expected: family.revision)
      reload()
      // The fallback warning for the theme just removed would cover the Undo button.
      if family.variants.contains(where: { settings.theme($0.dark)?.saved == $0.name }) {
        settings.dismissError()
      }
    } catch { failure = "Couldn’t remove this theme." }
  }

  private func restore(_ theme: DeletedTheme) {
    do {
      _ = try theme.undo()
      removed = nil
      reload()
    } catch { failure = "Couldn’t restore this theme." }
  }
}

private struct ThemeSample: View {
  let colors: Palette
  var body: some View {
    Canvas { context, size in
      func bar(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat, _ value: UInt32) {
        let component = { (shift: UInt32) in Double((value >> shift) & 255) / 255 }
        let color = Color(red: component(24), green: component(16), blue: component(8), opacity: component(0))
        let rect = CGRect(x: x * size.width, y: y * size.height, width: width * size.width, height: height * size.height)
        context.fill(Path(rect), with: .color(color))
      }
      bar(0, 0, 1, 1, colors.surface)
      bar(0.05, 0.1, 0.28, 0.8, colors.surfaceSunken)
      bar(0.39, 0.15, 0.38, 0.07, colors.text)
      bar(0.39, 0.36, 0.55, 0.07, colors.textMuted)
      bar(0.39, 0.57, 0.49, 0.07, colors.textMuted)
      bar(0.39, 0.78, 0.22, 0.07, colors.accent)
    }
    .frame(height: 62)
    .border(Colors.border)
  }
}
