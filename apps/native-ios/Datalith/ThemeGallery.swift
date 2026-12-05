import SwiftUI
import UIKit

/// The theme cards, Datalith first among the built-in ones.
struct ThemeGallery: View {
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

struct ThemeCard: View {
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
struct Miniature: View {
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
