import SwiftUI

struct NoteToolbar: ToolbarContent {
  @Environment(\.displayScale) private var scale
  let layout: PanelLayout
  let motion: PanelMotion
  let open: OpenPanel
  let tabs: NoteTabs
  let actions: TabActions
  let navigate: (NoteTabs.Action) -> Void
  let tabZoom: Namespace.ID
  let showTabs: () -> Void
  let search: () -> Void
  @Binding var searching: Bool
  let searchView: () -> VaultSearch
  let edit: () -> Void
  let editing: Bool

  var body: some ToolbarContent {
    if layout.tablet {
      tablet { EmptyView() }
    } else {
      phone
    }
  }

  private var outlineInset: CGFloat {
    let systemTrailingSpace: CGFloat = 134
    let gap: CGFloat = 10
    return open.value == .outline ? max(0, layout.width(.outline) + gap - systemTrailingSpace) : 0
  }

  @ToolbarContentBuilder private var phone: some ToolbarContent {
    if layout.column {
      let showPen = hasNote && !editing
      column(documentTools: showPen ? 1 : 0) { if showPen { pen } }
    } else {
      horizontal
    }
  }

  @ToolbarContentBuilder fileprivate func column<Tools: View>(documentTools: Int, @ViewBuilder tools: () -> Tools) -> some ToolbarContent {
    let budget = ColumnBudget(height: layout.fullHeight, panels: layout.split, documentTools: documentTools)
    let items = columnItems(budget, tools: tools())
    if #available(iOS 27.1, *) { items.axisBehavior(.verticalPreferred) }
    else { items }
  }

  @ToolbarContentBuilder private func columnItems(_ budget: ColumnBudget, tools: some View) -> some ToolbarContent {
    if budget.hasMenu {
      ToolbarOverflowMenu {
        if budget.panelsInMenu { panels }
        if budget.tabsInMenu {
          Section {
            openNotes
            Button(action: search) { Label { Text("Search") } icon: { PixelIcon(.search) } }
          }
        }
        if budget.historyInMenu { Section { history } }
      }
    } else if layout.split {
      ToolbarItemGroup(placement: .topBarLeading) { panels }.visibilityPriority(.low)
    }
    // iOS places its overflow button after leading items and before bottom items.
    let placement: ToolbarItemPlacement = budget.hasMenu ? .bottomBar : .topBarLeading
    if !budget.historyInMenu {
      ToolbarItemGroup(placement: placement) { history }
    }
    ToolbarItemGroup(placement: placement) { tools }.visibilityPriority(.high)
    if !budget.tabsInMenu {
      ToolbarItemGroup(placement: .bottomBar) { tabButtons }
        .visibilityPriority(ToolbarItemVisibilityPriority(higherThan: .low))
    }
    create(.bottomBar).visibilityPriority(.high)
  }

  @ViewBuilder private var panels: some View {
    toggle(.files, "Files", .panelLeft, .panelLeftFilled)
    toggle(.outline, "Outline", .panelRight, .panelRightFilled)
      .disabled(tabs.current.document?.headings == nil)
  }

  @ToolbarContentBuilder private var horizontal: some ToolbarContent {
    if layout.split {
      ToolbarItem(placement: .topBarLeading) {
        toggle(.files, "Files", .panelLeft, .panelLeftFilled)
      }.visibilityPriority(.low)
    }
    if !layout.duoBar {
      ToolbarItemGroup(placement: .bottomBar) { history }
        .visibilityPriority(.high)
    }
    if !editing { editTools }
    if layout.duoBar {
      ToolbarItem(placement: .topBarPinnedTrailing) {
        GlassIsland(placement: .floating) {
          toggle(.outline, "Outline", .panelRight, .panelRightFilled)
            .disabled(tabs.current.document?.headings == nil)
        }
        .padding(.leading, Tokens.fib13)
        .padding(.trailing, outlineInset)
        .fixedSize()
      }
      .sharedBackgroundVisibility(.hidden)
    }
    if !layout.duoBar {
      tabCount
      create(.bottomBar).visibilityPriority(.high)
    }
  }

  @ToolbarContentBuilder private func outlineToggle(_ placement: ToolbarItemPlacement) -> some ToolbarContent {
    ToolbarItem(placement: placement) {
      toggle(.outline, "Outline", .panelRight, .panelRightFilled)
        .disabled(tabs.current.document?.headings == nil)
    }
  }

  @ToolbarContentBuilder private var editTools: some ToolbarContent {
    if layout.phone { ToolbarSpacer(.flexible, placement: .bottomBar) }
    if hasNote {
      ToolbarItem(placement: .topBarTrailing) { pen }
        .visibilityPriority(.high)
    }
  }

  @ToolbarContentBuilder private func create(_ placement: ToolbarItemPlacement) -> some ToolbarContent {
    if !layout.column { ToolbarSpacer(.fixed, placement: placement) }
    ToolbarItem(placement: placement) {
      CreateMenu(includeFolder: false, compactMenu: layout.tablet && layout.size.width < 440, tabletBar: layout.tablet)
    }.sharedBackgroundVisibility(.hidden)
  }

  fileprivate var extraToolsWidth: CGFloat {
    if case .text = tabs.current.document?.content { return 64 }
    return 0
  }

  fileprivate var hasNote: Bool {
    if case .note = tabs.current.document?.content { return true }
    return false
  }

  fileprivate var pen: some View { EditNoteButton(edit: edit) }

  @ViewBuilder fileprivate var history: some View {
    Button { navigate(.back) } label: { Label { Text("Back") } icon: { PixelIcon(.chevronLeft) } }
      .accessibilityLabel("Back")
      .disabled(tabs.current.past.isEmpty)
    Button { navigate(.forward) } label: { Label { Text("Forward") } icon: { PixelIcon(.chevronRight) } }
      .accessibilityLabel("Forward")
      .disabled(tabs.current.future.isEmpty)
  }

  @ToolbarContentBuilder fileprivate func tablet<Tools: View>(@ViewBuilder tools: () -> Tools) -> some ToolbarContent {
    let controls = tools()
    ToolbarItem(placement: .topBarLeading) {
      toggle(.files, "Files", .panelLeft, .panelLeftFilled)
    }
    if layout.split {
      ToolbarItem(placement: .principal) {
        TabletBar(toolbar: self, tools: controls)
          .frame(width: layout.size.width - 76 - layout.windowButtons, height: Tokens.barIos)
          .buttonStyle(.plain)
      }.sharedBackgroundVisibility(.hidden)
    } else {
      ToolbarSpacer(.fixed, placement: .topBarLeading)
      if !editing { ToolbarItemGroup(placement: .topBarLeading) { history } }
      if !editing && hasNote {
        ToolbarItem(placement: .topBarTrailing) { pen }
      }
      if !editing { ToolbarItem(placement: .topBarTrailing) { magnifier } }
      outlineToggle(.topBarTrailing)
      if !editing { create(.topBarTrailing) }
    }
  }

  fileprivate var magnifier: some View {
    Button(action: search) { Label { Text("Search the Vault") } icon: { PixelIcon(.search) } }
      .accessibilityLabel("Search the Vault")
  }

  @ToolbarContentBuilder private var tabCount: some ToolbarContent {
    ToolbarItem(placement: .bottomBar) { magnifier }.visibilityPriority(ToolbarItemVisibilityPriority(higherThan: .low))
    ToolbarItem(placement: .bottomBar) { openNotes }
  }

  @ViewBuilder fileprivate var tabButtons: some View {
    magnifier
    openNotes
  }

  private var openNotes: some View {
    Button(action: showTabs) {
      if layout.duoBar { countLabel }
      else { Label { Text("Tabs") } icon: { countIcon } }
    }
    .matchedTransitionSource(id: "tabs", in: tabZoom)
    .accessibilityLabel("Tabs")
    .accessibilityValue(Text(tabs.tabs.count.formatted()))
  }

  private var countLabel: some View {
    Text(tabs.tabs.count.formatted())
      .textStyle(.caption)
      .minimumScaleFactor(0.5)
      .frame(width: Tokens.iconMd, height: Tokens.iconMd)
      .overlay(Rectangle().strokeBorder(lineWidth: Tokens.focusWidth))
  }

  private var countIcon: Image {
    let renderer = ImageRenderer(content: countLabel)
    renderer.scale = scale
    return Image(uiImage: (renderer.uiImage ?? UIImage()).withRenderingMode(.alwaysTemplate))
  }

  fileprivate func toggle(_ side: Panel, _ name: LocalizedStringKey, _ icon: Icon, _ active: Icon) -> some View {
    PanelToggle(open: open, side: side, name: name, icon: icon, active: active)
  }
}

private struct PanelToggle: View {
  let open: OpenPanel
  let side: Panel
  let name: LocalizedStringKey
  let icon: Icon
  let active: Icon

  var body: some View {
    let shown = open.value?.shows(side) == true
    Button { open.value = open.layout.toggle(side, in: open.value) } label: {
      Label { Text(name) } icon: { PixelIcon(shown ? active : icon) }
    }
    .accessibilityLabel(name)
    .accessibilityAddTraits(shown ? .isSelected : [])
  }
}

private struct EditNoteButton: View {
  @Environment(\.fileCommands) private var commands
  let edit: () -> Void

  var body: some View {
    Button {
      if commands?.readOnly == true { commands?.perform(.readOnly) } else { edit() }
    } label: { Label { Text("Edit Note") } icon: { PixelIcon(.pen) } }.accessibilityLabel("Edit Note")
  }
}

private struct GlassIsland<Content: View>: View {
  var placement: RoundControl.Placement = .tabletBar
  @ViewBuilder let content: Content

  var body: some View {
    HStack(spacing: placement == .tabletBar ? Tokens.fib8 : Tokens.fib2) { content }
      .labelStyle(.iconOnly)
      .menuStyle(.button)
      .buttonStyle(RoundControl(placement, grouped: true))
      .frame(height: placement.diameter)
      .glassEffect(.regular.interactive(), in: .capsule)
      .frame(minHeight: Tokens.rowIos)
  }
}

extension View {
  func documentTools<Tools: View>(_ layout: PanelLayout, _ toolbar: NoteToolbar?, count: Int, @ViewBuilder tools: () -> Tools) -> some View {
    let controls = tools()
    return self.toolbar {
      if let toolbar, layout.column {
        toolbar.column(documentTools: count) { controls }
      } else {
        if !layout.titlesAboveBar {
          ToolbarItemGroup(placement: .topBarTrailing) { controls }
        }
        if let toolbar { toolbar.tablet { controls } }
      }
    }
  }
}

struct ColumnBudget {
  let panelsInMenu: Bool
  let tabsInMenu: Bool
  let historyInMenu: Bool
  var hasMenu: Bool { panelsInMenu || tabsInMenu }

  // Reserve Create and every document control before allocating pairs. The
  // first collapsed pair also needs one slot for the single overflow button.
  init(height: CGFloat, panels: Bool, documentTools: Int) {
    // Status items, Live Activities and margins leave seven native slots on a 669 pt Duo.
    let systemRail: CGFloat = 240
    let slots = Int((height - systemRail) / (Tokens.barIos + Tokens.fib8))
    let available = slots - documentTools - 1
    panelsInMenu = panels && available < 6
    tabsInMenu = available < (panelsInMenu ? 5 : 4)
    historyInMenu = available < 3
  }
}

// Keep one item in the navigation bar. Changing the item list morphs the glass at release.
private struct TabletBar<Tools: View>: View {
  let toolbar: NoteToolbar
  let tools: Tools

  var body: some View {
    let layout = toolbar.layout
    toolbar.motion.tabletBar(layout, toolbar.open.value) { left, right in
      HStack(spacing: 0) {
        if !toolbar.editing { GlassIsland { toolbar.history }.offset(x: max(0, left - 52 - layout.windowButtons)) }
        Spacer(minLength: 0)
        HStack(spacing: 0) {
          GlassIsland {
            tools
            if !toolbar.editing && toolbar.hasNote { toolbar.pen }
            if !toolbar.editing {
              toolbar.magnifier.popover(isPresented: toolbar.$searching, arrowEdge: .top, content: toolbar.searchView)
            }
            toolbar.toggle(.outline, "Outline", .panelRight, .panelRightFilled)
              .disabled(toolbar.tabs.current.document?.headings == nil)
          }
          if !toolbar.editing {
            CreateMenu(includeFolder: false, tabletBar: true).padding(.leading, Tokens.fib21)
          }
        }
        .offset(x: -right)
      }
      .padding(.leading, 5)
      .padding(.trailing, toolbar.editing ? -5 : 0)
    }
  }
}

struct MovingTabs: View {
  let toolbar: NoteToolbar

  var body: some View {
    let layout = toolbar.layout
    toolbar.motion.tabletBar(layout, toolbar.open.value) { left, right in
      tabs(layout, left: left, right: right)
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .ignoresSafeArea(.container)
  }

  private func tabs(_ layout: PanelLayout, left: CGFloat, right: CGFloat) -> some View {
    let width = layout.size.width - left - right
    let below = layout.stackedTabs(besides: toolbar.motion.panels(layout, Reveal(left / layout.width, right / layout.width)))
    let start = 66 + layout.windowButtons
    let inset = below ? Tokens.fib13 : max(14, start - left) + (toolbar.editing ? 0 : 108)
    let length = below ? width - 2 * Tokens.fib13 : width - 378 - start + min(start - 6, left) - toolbar.extraToolsWidth
    return TabletTabs(tabs: toolbar.tabs, actions: toolbar.actions)
      .frame(width: max(0, length))
      .offset(x: left + inset, y: layout.insets.top + (below ? 54 : 0))
  }
}

struct DuoBar: View {
  @Environment(\.panelReveal) private var reveal
  let toolbar: NoteToolbar

  var body: some View {
    HStack(spacing: 0) {
      GlassIsland(placement: .floating) { toolbar.history }
      Spacer(minLength: 0)
      GlassIsland(placement: .floating) { toolbar.tabButtons }
      CreateMenu(includeFolder: false).padding(.leading, 23)
    }
    .padding(.leading, 20 + 22 * reveal.first)
    .padding(.trailing, 31 + 22 * reveal.second)
    .padding(.bottom, 23)
  }
}
