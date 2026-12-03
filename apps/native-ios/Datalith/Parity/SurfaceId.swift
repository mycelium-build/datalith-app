import SwiftUI

// The registry of SurfaceId (architecture §12.7): where and how each surface is presented on iOS.
// The core decides what a surface holds; this host only lays it out. A new surface fails this
// build until it is presented here.

struct SurfaceHost: View {
  let surface: SurfaceView
  let dispatch: (Action) -> Void
  /// What a tap on an item sends: its command, unless the surface carries a row (a vault's).
  var action: (Item) -> Action = { .command(id: $0.command) }
  /// The old screens' own tools, after the core's items on the content bar (todo lists until S5,
  /// Bases until S6).
  var extra: AnyView?

  var body: some View {
    Group {
      switch surface.surface {
      case .sidebarToolbar:
        // Bar glyphs under the tree, within thumb reach, evenly spaced in catalog order.
        HStack(spacing: 0) {
          ForEach(Array(surface.items.enumerated()), id: \.element.key) { index, item in
            if index > 0 { Spacer(minLength: 4) }
            ItemView(item: item, kind: surface.kind, dispatch: dispatch, action: action)
          }
        }
        .padding(.horizontal, 12)
      case .sidebarHeader:
        // Beside the vault name.
        HStack(spacing: 0) {
          ForEach(surface.items, id: \.key) { item in
            ItemView(item: item, kind: surface.kind, dispatch: dispatch, action: action)
          }
        }
      case .contentBar:
        // Bar glyphs under the content, within thumb reach, evenly spaced in catalog order.
        HStack(spacing: 0) {
          ForEach(Array(surface.items.enumerated()), id: \.element.key) { index, item in
            if index > 0 { Spacer(minLength: 4) }
            ItemView(item: item, kind: surface.kind, dispatch: dispatch, action: action)
          }
          if let extra {
            Spacer(minLength: 4)
            extra
          }
        }
        .frame(maxWidth: .infinity)
      case .fileActions, .folderActions, .treeActions, .newItem, .vaultSwitcher, .vaultRow,
        .noVault, .linkActions:
        // Rows of a sheet, a hairline between groups.
        VStack(alignment: .leading, spacing: 0) {
          ForEach(Array(surface.items.enumerated()), id: \.element.key) { index, item in
            if index > 0, surface.items[index - 1].group != item.group {
              Divider().overlay(Theme.border)
            }
            ItemView(item: item, kind: surface.kind, dispatch: dispatch, action: action)
              .padding(.horizontal, 20).padding(.vertical, 2)
          }
        }
      }
    }
    .accessibilityElement(children: .contain)
    .accessibilityIdentifier(surface.surface.key)
  }
}

extension SurfaceId {
  /// The surface's stable key from the catalog: its accessibility identifier, as an item's key is
  /// its own.
  var key: String { Self.keys[self] ?? "" }

  private static let keys: [SurfaceId: String] = Dictionary(
    uniqueKeysWithValues: catalog(locale: "en").surfaces.map { ($0.id, $0.key) })
}
