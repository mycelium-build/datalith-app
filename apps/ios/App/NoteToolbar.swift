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
    } else if !layout.column {
      phone
    }
  }

  private var outlineInset: CGFloat {
    let systemTrailingSpace: CGFloat = 134
    let gap: CGFloat = 10
    return open.value == .outline ? max(0, layout.width(.outline) + gap - systemTrailingSpace) : 0
  }

  @ToolbarContentBuilder private var phone: some ToolbarContent {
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
    ToolbarSpacer(.fixed, placement: placement)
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
      if layout.duoBar || layout.column { countLabel }
      else { Label { Text("Open Notes") } icon: { countIcon } }
    }
    .matchedTransitionSource(id: "tabs", in: tabZoom)
    .accessibilityLabel("Open Notes")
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
  func documentTools<Tools: View>(_ layout: PanelLayout, _ toolbar: NoteToolbar?, @ViewBuilder tools: () -> Tools) -> some View {
    let controls = tools()
    return self
      .preference(key: ColumnTools.self, value: layout.column ? AnyView(VStack(spacing: Tokens.fib2) { controls }) : nil)
      .toolbar {
        if !layout.column && !layout.titlesAboveBar {
          ToolbarItemGroup(placement: .topBarTrailing) { controls }
        }
        if let toolbar { toolbar.tablet { controls } }
      }
  }

  func columnBar(_ toolbar: NoteToolbar?) -> some View {
    let width = Tokens.barIos + 2 * Tokens.fib8
    return safeAreaInset(edge: .trailing, spacing: 0) {
      if toolbar != nil { Color.clear.frame(width: width).allowsHitTesting(false) }
    }
    .overlayPreferenceValue(ColumnTools.self) { tools in
      if let toolbar {
        GeometryReader { proxy in
          ColumnBar(toolbar: toolbar, tools: tools, height: proxy.size.height)
            .frame(width: width)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing)
        }
      }
    }
  }
}

private struct ColumnTools: PreferenceKey {
  static let defaultValue: AnyView? = nil
  static func reduce(value: inout AnyView?, nextValue: () -> AnyView?) { value = nextValue() ?? value }
}

struct ColumnBudget {
  let panelsInMenu: Bool
  let tabsInMenu: Bool
  let historyInMenu: Bool
  var hasMenu: Bool { panelsInMenu || tabsInMenu }

  // Reserve Create and every document control before allocating pairs. The
  // first collapsed pair also needs one slot for the single overflow button.
  init(height: CGFloat, panels: Bool, documentTools: Int) {
    let slots = Int((height - 2 * Tokens.fib13) / (Tokens.barIos + Tokens.fib8))
    let available = slots - documentTools - 1
    panelsInMenu = panels && available < 6
    tabsInMenu = available < (panelsInMenu ? 5 : 4)
    historyInMenu = available < 3
  }
}

// Keep the column outside the system toolbar so it cannot add a second menu.
private struct ColumnBar: View {
  let toolbar: NoteToolbar
  let tools: AnyView?
  let height: CGFloat

  var body: some View {
    let edit = toolbar.hasNote && !toolbar.editing
    let budget = ColumnBudget(height: height, panels: toolbar.layout.split, documentTools: tools != nil ? 2 : (edit ? 1 : 0))
    VStack(spacing: Tokens.fib8) {
      if budget.hasMenu {
        Menu {
          if budget.panelsInMenu { panels }
          if budget.tabsInMenu {
            Section {
              Button("Open Notes (\(toolbar.tabs.tabs.count))", action: toolbar.showTabs)
              toolbar.magnifier
            }
          }
          if budget.historyInMenu { Section { toolbar.history } }
        } label: { PixelIcon(.ellipsis) }
        .accessibilityLabel("More")
        .menuStyle(.button)
        .buttonStyle(RoundControl(.floating))
      } else if toolbar.layout.split {
        island { panels }
      }
      if !budget.historyInMenu { island { toolbar.history } }
      if let tools { island { tools } }
      if edit { island { toolbar.pen } }
      Spacer(minLength: 0)
      if !budget.tabsInMenu { island { toolbar.tabButtons } }
      CreateMenu(includeFolder: false)
    }
    .padding(.vertical, Tokens.fib13)
  }

  @ViewBuilder private var panels: some View {
    toolbar.toggle(.files, "Files", .panelLeft, .panelLeftFilled)
    toolbar.toggle(.outline, "Outline", .panelRight, .panelRightFilled)
      .disabled(toolbar.tabs.current.document?.headings == nil)
  }

  private func island(@ViewBuilder _ content: () -> some View) -> some View {
    VStack(spacing: Tokens.fib2) { content() }
      .labelStyle(.iconOnly)
      .menuStyle(.button)
      .buttonStyle(RoundControl(.floating, grouped: true))
      .glassEffect(.regular.interactive(), in: .capsule)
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
