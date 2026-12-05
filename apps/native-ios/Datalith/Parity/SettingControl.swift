import SwiftUI
import UIKit

// The registry of SettingControl (architecture §12.4, §12.7): one way to draw and answer each kind
// of settings row, the same kinds as Android's. A new kind fails this build until it is drawn here.
// A row's key is its accessibility identifier; the gallery's cards and the licences are content,
// identified `theme.variant.*` and `licence.*`.

struct SettingRowView: View {
  let row: SettingRow
  let dispatch: (Action) -> Void
  @Environment(\.openURL) private var openURL
  @Environment(\.dynamicTypeSize) private var size
  @State private var picking = false

  /// The choices iOS draws as a segmented control, as its own settings do for an appearance: the
  /// theme's mode and the Fonts page's variant. Others are a menu.
  private var segmented: Bool {
    [.themeMode, .fontsVariant].contains(row.id) && !size.isAccessibilitySize
  }

  var body: some View {
    switch row.control {
    case .choice(let options) where segmented:
      Picker(selection: Binding(
        get: { options.first(where: \.selected)?.key ?? options.first?.key ?? String() },
        set: { dispatch(.settingSet(id: row.id, value: $0)) })
      ) {
        ForEach(options, id: \.key) { option in Text(option.label).tag(option.key) }
      } label: {
        Text(row.label)
      }
      .pickerStyle(.segmented)
      .accessibilityLabel(row.label).accessibilityValue(row.valueText ?? String())
      .accessibilityIdentifier(row.key)
    case .choice(let options):
      Menu {
        ForEach(options, id: \.key) { option in
          Button {
            dispatch(.settingSet(id: row.id, value: option.key))
          } label: {
            if option.selected { Label(option.label, image: IconId.check.assetName) } else { Text(option.label) }
          }
        }
      } label: {
        line(chevron: .chevronDown)
      }
      .accessibilityLabel(row.label).accessibilityValue(row.valueText ?? String())
      .accessibilityIdentifier(row.key)
    case .navigate(let page):
      // The system's navigation row: chevron, value, and the back swipe of the page it pushes on
      // the shell's stack (which tells the core).
      NavigationLink(value: page) {
        LabeledContent {
          if let value = row.valueText { Text(value).foregroundStyle(Theme.muted) }
        } label: {
          Text(row.label).foregroundStyle(Theme.ink)
        }
      }
      .labelled(row)
    case .link(let url):
      Button { if let url = URL(string: url) { openURL(url) } } label: { line(chevron: .arrowUpRight) }
        .buttonStyle(.plain).labelled(row)
    case .info(let copyable):
      Button { if copyable { UIPasteboard.general.string = row.valueText } } label: { line(chevron: nil) }
        .buttonStyle(.plain).labelled(row)
    case .run(let command, let icon):
      Button { dispatch(.command(id: command)) } label: {
        HStack {
          Pixel(icon.assetName)
          Text(row.label)
          Spacer(minLength: 0)
        }.foregroundStyle(Color(uiColor: Theme.primary)).frame(minHeight: 44).contentShape(Rectangle())
      }.buttonStyle(.plain).labelled(row)
    case .themeGallery(let families):
      ThemeGallery(families: families, dispatch: dispatch)
    case .fontFamily(let options):
      Button { picking = true } label: {
        line(chevron: .chevronRight, face: options.first(where: \.selected)?.face)
      }
      .buttonStyle(.plain).labelled(row)
      .sheet(isPresented: $picking) {
        NavigationStack {
          List(options, id: \.key) { option in
            Button {
              dispatch(.settingSet(id: row.id, value: option.key))
              picking = false
            } label: {
              HStack {
                Text(option.label).themeFont(face: option.face)
                Spacer()
                if option.selected { Pixel(IconId.check.assetName).foregroundStyle(Color(uiColor: Theme.primary)) }
              }.contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("font." + option.key)
            .accessibilityAddTraits(option.selected ? .isSelected : [])
            .listRowBackground(Theme.panel)
          }
          .navigationTitle(row.label).navigationBarTitleDisplayMode(.inline)
        }.themedSheet().presentationDetents([.medium, .large])
      }
    case .licenceList(let licences):
      LicenceRows(licences: licences)
    }
  }

  /// The row's label, its value, and a glyph at the end.
  private func line(chevron: IconId?, face: FontFace? = nil) -> some View {
    HStack {
      Text(row.label).foregroundStyle(Theme.ink)
      Spacer(minLength: 8)
      if let value = row.valueText {
        Text(value).themeFont(face: face).foregroundStyle(Theme.muted).multilineTextAlignment(.trailing)
      }
      if let chevron { Pixel(chevron.assetName).foregroundStyle(Theme.muted) }
    }.frame(minHeight: 44).contentShape(Rectangle())
  }
}

private extension View {
  /// The row's name, value and key, for `VoiceOver` and the walk.
  func labelled(_ row: SettingRow) -> some View {
    accessibilityElement(children: .ignore).accessibilityAddTraits(.isButton)
      .accessibilityLabel(row.label).accessibilityValue(row.valueText ?? String())
      .accessibilityIdentifier(row.key)
  }
}

/// The theme cards, Datalith first among the built-in ones.
private struct ThemeGallery: View {
  let families: [ThemeFamilyView]
  let dispatch: (Action) -> Void
  @Environment(\.dynamicTypeSize) private var size
  @Environment(\.horizontalSizeClass) private var width

  var body: some View {
    let count = size.isAccessibilitySize ? 1 : width == .regular ? 3 : 2
    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), alignment: .top), count: count), spacing: 12) {
      ForEach(families, id: \.name) { family in ThemeCard(family: family, dispatch: dispatch) }
    }.padding(.vertical, 6)
  }
}

private struct ThemeCard: View {
  let family: ThemeFamilyView
  let dispatch: (Action) -> Void
  @State private var preview: String?

  var body: some View {
    let shown = family.variants.first { $0.name == preview }
      ?? family.variants.first { $0.name == family.shown } ?? family.variants[0]
    VStack(alignment: .leading, spacing: 4) {
      Button { dispatch(.themeVariantApplied(variant: shown.name)) } label: {
        VStack(alignment: .leading, spacing: 6) {
          Miniature(variant: shown)
            .overlay(alignment: .topTrailing) {
              if shown.applied {
                Pixel(IconId.check.assetName).foregroundStyle(shown.colors.color(shown.colors.primaryForeground))
                  .padding(4).background(shown.colors.color(shown.colors.primary), in: Circle()).padding(4)
              }
            }
          Text(family.name).fontWeight(.semibold).fixedSize(horizontal: false, vertical: true)
        }.contentShape(Rectangle())
      }.buttonStyle(.plain)
        .accessibilityLabel(shown.applyLabel)
        .accessibilityAddTraits(shown.applied ? .isSelected : [])
        .accessibilityIdentifier("theme.variant." + shown.name)
      TodoWrap(spacing: 4) {
        ForEach(family.variants, id: \.name) { variant in
          Button { preview = variant.name } label: {
            Text(variant.label).themeFont(.interface, .caption1).padding(.horizontal, 6).padding(.vertical, 3)
              .background(shown.name == variant.name ? Theme.selected : Theme.mutedSurface, in: Capsule())
              .frame(minHeight: 44)
          }.buttonStyle(.plain).accessibilityLabel(variant.previewLabel)
            .accessibilityAddTraits(shown.name == variant.name ? .isSelected : [])
            .accessibilityIdentifier("theme.variant.preview." + variant.name)
        }
        if family.removable {
          Button { dispatch(.themeRemoved(family: family.name)) } label: {
            Pixel(IconId.trash.assetName).foregroundStyle(Theme.danger).frame(minWidth: 44, minHeight: 44)
          }.buttonStyle(.plain).accessibilityLabel(family.removeLabel)
            .accessibilityIdentifier("theme.variant.remove." + family.name)
        }
      }
    }.padding(7).background(Theme.canvas, in: RoundedRectangle(cornerRadius: 10))
      .overlay {
        RoundedRectangle(cornerRadius: 10).strokeBorder(shown.applied ? Color(uiColor: Theme.primary) : Theme.border,
                                                         lineWidth: shown.applied ? 2 : 1)
          .allowsHitTesting(false)
      }
  }
}

/// A variant drawn small: its title bar, sidebar, text in its fonts, and accents.
private struct Miniature: View {
  let variant: ThemeVariantView

  var body: some View {
    let c = variant.colors
    VStack(spacing: 0) {
      c.color(c.titleBar).frame(height: 7)
      HStack(spacing: 0) {
        VStack(alignment: .leading, spacing: 4) {
          c.color(c.sidebarAccent).frame(height: 5)
          c.color(c.sidebarBorder).frame(width: 13, height: 3)
          c.color(c.sidebarBorder).frame(width: 9, height: 3)
          Spacer(minLength: 0)
        }.padding(3).frame(width: 24).background(c.color(c.sidebar))
        VStack(alignment: .leading, spacing: 4) {
          c.color(c.foreground).frame(width: 48, height: 6)
          c.color(c.mutedForeground).frame(width: 64, height: 4)
          c.color(c.muted).frame(width: 36, height: 5)
          HStack(spacing: 4) {
            c.color(c.primary).frame(width: 18, height: 6)
            c.color(c.link).frame(width: 18, height: 3)
            Circle().fill(c.color(c.accent)).frame(width: 5, height: 5)
          }
          Spacer(minLength: 0)
        }.padding(5).frame(maxWidth: .infinity, alignment: .leading)
      }
    }.frame(height: 72).background(c.color(c.background))
      .clipShape(RoundedRectangle(cornerRadius: 5))
      .overlay { RoundedRectangle(cornerRadius: 5).strokeBorder(c.color(c.border)) }
      .accessibilityHidden(true)
  }
}

/// The licences, Datalith's first; one opens its full text.
private struct LicenceRows: View {
  let licences: [LicenceRow]
  @State private var open: LicenceRow?

  var body: some View {
    VStack(spacing: 0) {
    ForEach(Array(licences.enumerated()), id: \.element.key) { index, licence in
      Button { open = licence } label: {
        HStack {
          Text(licence.title).foregroundStyle(Theme.ink)
          Spacer(minLength: 8)
          Pixel(IconId.chevronRight.assetName).foregroundStyle(Theme.muted)
        }.frame(minHeight: 44).contentShape(Rectangle())
      }.buttonStyle(.plain)
        .accessibilityLabel(licence.title)
        .accessibilityIdentifier("licence.\(index)")
    }
    }
    .sheet(item: $open) { licence in
      NavigationStack {
        ScrollView {
        Text(verbatim: Core.shared.app.licenceText(key: licence.key)).themeFont(.code, .footnote, face: .mono)
          .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding()
        }.background(Theme.canvas).navigationTitle(licence.title).navigationBarTitleDisplayMode(.inline)
      }.themedSheet()
    }
  }
}

extension LicenceRow: Identifiable {
  public var id: String { key }
}
