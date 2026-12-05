import SwiftUI

// The registry of SurfaceId (architecture §12.7): where and how each surface is presented on iOS.
// The core decides what a surface holds; this host only lays it out. A new surface fails this
// build until it is presented here.

struct SurfaceHost: View {
  let surface: SurfaceView
  let dispatch: (Action) -> Void
  /// What a tap on an item sends: its command, unless the surface carries a row (a vault's).
  var action: (Item) -> Action = { .command(id: $0.command) }
  /// The old screens' own tools, after the core's items on the content bar (Bases until S6).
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
      case .sidebarHeader, .baseHeader:
        // Beside the vault name, or the Base view's.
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
      case .searchBar:
        // Beside the search field.
        HStack(spacing: 0) {
          ForEach(surface.items, id: \.key) { item in
            ItemView(item: item, kind: surface.kind, dispatch: dispatch, action: action)
          }
        }
      case .keyboardBar:
        // Over the keyboard, or in the lower pane of a tabletop posture: a toolbar of its own
        // (EditorToolbar, NoteEditor.swift), as the native app's. Drawn here only as a strip.
        HStack(spacing: 4) {
          ForEach(surface.items, id: \.key) { item in
            ItemView(item: item, kind: surface.kind, dispatch: dispatch, action: action)
          }
        }
      case .fileActions, .folderActions, .treeActions, .newItem, .vaultSwitcher, .vaultRow,
        .noVault, .linkActions, .todoFilter, .todoSort, .todoTask,
        // A settings page's rows are setting rows (SettingControl); it holds no item.
        .settingsRoot, .settingsTheme, .settingsFonts, .settingsLicences:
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

/// A surface of rows as sections of a system list: one `Section` per group of the core's items,
/// each item the system's row button (`ItemRow`). Placed inside a `List` or a `Form`, which carries
/// the surface's key. `segmented` draws the last group as a segmented control (an order's
/// direction), as the system's own sort sheets do, except at the accessibility text sizes.
struct SurfaceSections: View {
  let surface: SurfaceView
  let dispatch: (Action) -> Void
  var action: (Item) -> Action = { .command(id: $0.command) }
  var segmented = false
  @Environment(\.dynamicTypeSize) private var size

  var body: some View {
    let groups = Self.groups(surface.items)
    ForEach(Array(groups.enumerated()), id: \.element.first?.key) { index, items in
      Section {
        if segmented, index == groups.count - 1, items.count <= 3, !size.isAccessibilitySize {
          ItemSegments(items: items, dispatch: dispatch).listRowBackground(Color.clear)
            .listRowInsets(EdgeInsets())
        } else {
          ForEach(items, id: \.key) { item in
            ItemRow(item: item, dispatch: dispatch, action: action).listRowBackground(Theme.panel)
          }
        }
      }
    }
  }

  /// The items, split where their group changes, in the core's order.
  static func groups(_ items: [Item]) -> [[Item]] {
    var groups: [[Item]] = []
    for item in items {
      if let last = groups.last?.last, last.group == item.group {
        groups[groups.count - 1].append(item)
      } else {
        groups.append([item])
      }
    }
    return groups
  }
}

extension SurfaceId {
  /// The surface's stable key from the catalog: its accessibility identifier, as an item's key is
  /// its own.
  var key: String { Self.keys[self] ?? "" }

  private static let keys: [SurfaceId: String] = Dictionary(
    uniqueKeysWithValues: catalog(locale: "en").surfaces.map { ($0.id, $0.key) })
}
