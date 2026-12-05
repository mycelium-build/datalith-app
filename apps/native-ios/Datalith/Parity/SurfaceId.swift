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
  /// The keyboard bar's suggestions for the wiki link being typed, drawn where its keys were; a tap
  /// sends `accept`.
  var suggestions: [Suggestion] = []
  var accept: (Suggestion) -> Void = { _ in }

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
        // Over the keyboard: the editing keys scroll, or the suggestions for the wiki link being
        // typed are drawn where they were; the last group (✓) stays pinned at the end.
        let pinned = surface.items.last?.group
        HStack(spacing: 0) {
          ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 4) {
              ForEach(surface.items.filter { $0.group != pinned }, id: \.key) { item in
                ItemView(item: item, kind: surface.kind, dispatch: dispatch, action: action)
              }
              ForEach(suggestions, id: \.key) { suggestion in
                SuggestionChip(suggestion: suggestion, accept: accept)
              }
            }
            .padding(.horizontal, 8)
          }
          // Read in catalog order: the keys, then ✓.
          .accessibilitySortPriority(1)
          ForEach(surface.items.filter { $0.group == pinned }, id: \.key) { item in
            ItemView(item: item, kind: surface.kind, dispatch: dispatch, action: action)
          }
          .padding(.trailing, 8)
        }
        .frame(maxWidth: .infinity)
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

/// A note suggested for the wiki link being typed: its name, the part matching the query in the
/// accent, and its folder when it is not at the root. A tap puts `[[target]]` in place.
private struct SuggestionChip: View {
  let suggestion: Suggestion
  let accept: (Suggestion) -> Void

  var body: some View {
    Button {
      accept(suggestion)
    } label: {
      HStack(alignment: .firstTextBaseline, spacing: 6) {
        Text(name).foregroundStyle(Theme.ink).lineLimit(1)
        if let detail = suggestion.detail {
          Text(detail).themeFont(.interface, .caption1).foregroundStyle(Theme.muted).lineLimit(1)
        }
      }
      .padding(.horizontal, 8)
      .frame(minHeight: 44)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityIdentifier("suggestion." + suggestion.key)
  }

  private var name: AttributedString {
    var name = AttributedString(suggestion.label)
    let label = suggestion.label as NSString
    if let highlight = suggestion.highlight {
      let start = min(Int(highlight.start), label.length)
      let end = min(max(Int(highlight.end), start), label.length)
      if let range = Range(NSRange(location: start, length: end - start), in: suggestion.label),
        let indices = Range(range, in: name)
      {
        name[indices].foregroundColor = Theme.accent
        name[indices].inlinePresentationIntent = .stronglyEmphasized
      }
    }
    return name
  }
}

extension View {
  /// The content's navigation bar: the title in its middle (`nil`: none), and the content bar
  /// (`bar`, the core's `BarsView.bar`; `nil`: hidden) in the system's bottom bar.
  func contentBars<Title: View>(title: Title?, bar: SurfaceView?, dispatch: @escaping (Action) -> Void)
    -> some View
  {
    toolbar {
      if let title {
        ToolbarItem(placement: .principal) { title }.withoutSystemBarMaterial()
      }
      if let bar {
        // The system's bottom bar, one bar button per item, a flexible space between groups.
        ToolbarItemGroup(placement: .bottomBar) {
          ForEach(Array(bar.items.enumerated()), id: \.element.key) { index, item in
            if index > 0, bar.items[index - 1].group != item.group { Spacer() }
            ItemView(item: item, kind: bar.kind, dispatch: dispatch)
          }
        }.withoutSystemBarMaterial()
      }
    }
  }
}
