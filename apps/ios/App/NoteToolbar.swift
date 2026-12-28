import SwiftUI

struct NoteToolbar: ToolbarContent {
  @Environment(\.fileCommands) private var commands
  @Environment(\.displayScale) private var scale
  let layout: PanelLayout
  @Binding var panel: Panel?
  let tabs: NoteTabs
  let actions: TabActions
  let navigate: (NoteTabs.Action) -> Void
  let tabZoom: Namespace.ID
  let showTabs: () -> Void
  let search: () -> Void
  let edit: () -> Void
  let editing: Bool

  var body: some ToolbarContent {
    if layout.tablet {
      tablet
    } else {
      phone
    }
  }

  @ToolbarContentBuilder private var phone: some ToolbarContent {
    let column = layout.column
    if layout.split {
      ToolbarItem(placement: .topBarLeading) {
        toggle(.files, "Files", .panelLeft, .panelLeftFilled)
      }
      if column { outlineToggle(.topBarLeading) }
      if column { ToolbarSpacer(.fixed, placement: .topBarLeading) }
    }
    if !column && layout.split && panel == .files {
      panelSpace
    }
    ToolbarItemGroup(placement: column ? .topBarLeading : .bottomBar) {
      history
    }
    if !editing { editTools }
    if layout.split && !column { outlineToggle(.topBarPinnedTrailing) }
    if #available(iOS 27.1, *) {
      tabCount.axisBehavior(.verticalPreferred)
      create(.bottomBar).axisBehavior(.verticalPreferred)
    } else {
      tabCount
      create(.bottomBar)
    }
    if !column && layout.split && panel == .outline {
      panelSpace
    }
  }

  @ToolbarContentBuilder private func outlineToggle(_ placement: ToolbarItemPlacement) -> some ToolbarContent {
    ToolbarItem(placement: placement) {
      toggle(.outline, "Outline", .panelRight, .panelRightFilled)
        .disabled(tabs.current.document?.headings == nil)
    }
  }

  @ToolbarContentBuilder private var editTools: some ToolbarContent {
    let column = layout.column
    if !column { ToolbarSpacer(.flexible, placement: .bottomBar) }
    if hasNote {
      ToolbarItem(placement: column ? .topBarLeading : .topBarTrailing) { pen }
    }
  }

  @ToolbarContentBuilder private func create(_ placement: ToolbarItemPlacement) -> some ToolbarContent {
    ToolbarSpacer(.fixed, placement: placement)
    ToolbarItem(placement: placement) {
      CreateMenu(includeFolder: false, compactMenu: layout.tablet && layout.size.width < 440)
    }.sharedBackgroundVisibility(.hidden)
  }

  private var hasNote: Bool {
    if case .note = tabs.current.document?.content { return true }
    return false
  }

  private var pen: some View {
    Button {
      if commands?.readOnly == true { commands?.perform(.readOnly) } else { edit() }
    } label: { Label { Text("Edit Note") } icon: { PixelIcon(.pen) } }.accessibilityLabel("Edit Note")
  }

  @ViewBuilder private var history: some View {
    Button { navigate(.back) } label: { Label { Text("Back") } icon: { PixelIcon(.chevronLeft) } }
      .accessibilityLabel("Back")
      .disabled(tabs.current.past.isEmpty)
    Button { navigate(.forward) } label: { Label { Text("Forward") } icon: { PixelIcon(.chevronRight) } }
      .accessibilityLabel("Forward")
      .disabled(tabs.current.future.isEmpty)
  }

  @ToolbarContentBuilder private var tablet: some ToolbarContent {
    let files = layout.split && panel?.shows(.files) == true
    let outline = layout.split && panel?.shows(.outline) == true
    ToolbarItem(placement: .topBarLeading) {
      toggle(.files, "Files", .panelLeft, .panelLeftFilled)
    }
    if files {
      ToolbarItem(placement: .topBarLeading) {
        Color.clear.frame(width: layout.width - 64, height: 1).accessibilityHidden(true)
      }.sharedBackgroundVisibility(.hidden)
    } else {
      ToolbarSpacer(.fixed, placement: .topBarLeading)
    }
    if !editing { ToolbarItemGroup(placement: .topBarLeading) { history } }
    if !layout.stackedTabs(panel) {
      let extraTools: CGFloat = if case .text = tabs.current.document?.content { 64 } else { 0 }
      ToolbarItem(placement: .topBarLeading) {
        TabletTabs(tabs: tabs, actions: actions)
          .frame(width: layout.documentWidth(panel) - (files ? 384 : 444) - extraTools)
      }.sharedBackgroundVisibility(.hidden)
    }
    if !editing && hasNote {
      ToolbarItem(placement: .topBarTrailing) { pen }
    }
    if !editing { ToolbarItem(placement: .topBarPinnedTrailing) { magnifier } }
    outlineToggle(.topBarTrailing)
    if !editing { create(.topBarTrailing) }
    if outline {
      ToolbarItem(placement: .topBarTrailing) {
        Color.clear.frame(width: layout.width - Tokens.fib13, height: 1).accessibilityHidden(true)
      }.sharedBackgroundVisibility(.hidden)
    }
  }

  private var magnifier: some View {
    Button(action: search) { Label { Text("Search the Vault") } icon: { PixelIcon(.search) } }.accessibilityLabel("Search the Vault")
  }

  private var tabCount: some ToolbarContent {
    ToolbarItemGroup(placement: .bottomBar) {
      magnifier
      Button(action: showTabs) {
        Label { Text("Open Notes") } icon: { countIcon }
      }
      .matchedTransitionSource(id: "tabs", in: tabZoom)
      .accessibilityLabel("Open Notes")
      .accessibilityValue(Text(tabs.tabs.count.formatted()))
    }
  }

  private var countIcon: Image {
    let count = Text(tabs.tabs.count.formatted())
      .textStyle(.caption)
      .minimumScaleFactor(0.5)
      .frame(width: Tokens.iconMd, height: Tokens.iconMd)
      .overlay(Rectangle().strokeBorder(lineWidth: Tokens.focusWidth))
    let renderer = ImageRenderer(content: count)
    renderer.scale = scale
    return Image(uiImage: renderer.uiImage ?? UIImage()).renderingMode(.template)
  }

  private var panelSpace: some ToolbarContent {
    ToolbarItem(placement: .bottomBar) {
      Color.clear.frame(width: layout.width, height: 1).accessibilityHidden(true)
    }
    .sharedBackgroundVisibility(.hidden)
  }

  private func toggle(_ side: Panel, _ name: LocalizedStringKey, _ icon: Icon, _ active: Icon) -> some View {
    Button { panel = layout.toggle(side, in: panel) } label: {
      Label { Text(name) } icon: { PixelIcon(panel?.shows(side) == true ? active : icon) }
    }
    .accessibilityLabel(name)
    .accessibilityAddTraits(panel?.shows(side) == true ? .isSelected : [])
  }
}
