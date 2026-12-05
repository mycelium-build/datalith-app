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

extension View {
  /// The row's name, value and key, for `VoiceOver` and the walk.
  func labelled(_ row: SettingRow) -> some View {
    accessibilityElement(children: .ignore).accessibilityAddTraits(.isButton)
      .accessibilityLabel(row.label).accessibilityValue(row.valueText ?? String())
      .accessibilityIdentifier(row.key)
  }
}
