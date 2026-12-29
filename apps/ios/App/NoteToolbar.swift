import SwiftUI

struct NoteToolbar: ToolbarContent {
  @Environment(\.displayScale) private var scale
  let layout: PanelLayout
  let motion: PanelMotion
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
      tablet { EmptyView() }
    } else {
      phone
    }
  }

  private var outlineInset: CGFloat {
    let systemTrailingSpace: CGFloat = 134
    let gap: CGFloat = 10
    return panel == .outline ? max(0, layout.width(.outline) + gap - systemTrailingSpace) : 0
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
    if !layout.duoBar {
      ToolbarItemGroup(placement: column ? .topBarLeading : .bottomBar) { history }
    }
    if !editing { editTools }
    if layout.duoBar {
      ToolbarItem(placement: .topBarPinnedTrailing) {
        GlassIsland(size: 48) {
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
      if #available(iOS 27.1, *) {
        tabCount.axisBehavior(.verticalPreferred)
        create(.bottomBar).axisBehavior(.verticalPreferred)
      } else {
        tabCount
        create(.bottomBar)
      }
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
    if layout.phone { ToolbarSpacer(.flexible, placement: .bottomBar) }
    if hasNote {
      ToolbarItem(placement: column ? .topBarLeading : .topBarTrailing) { pen }
    }
  }

  @ToolbarContentBuilder private func create(_ placement: ToolbarItemPlacement) -> some ToolbarContent {
    ToolbarSpacer(.fixed, placement: placement)
    ToolbarItem(placement: placement) {
      CreateMenu(includeFolder: false, compactMenu: layout.tablet && layout.size.width < 440)
        .frame(height: CreateMenu.labelSize)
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
          .frame(width: layout.size.width - 76, height: Tokens.barIos)
          .buttonStyle(.plain)
      }.sharedBackgroundVisibility(.hidden)
    } else {
      ToolbarSpacer(.fixed, placement: .topBarLeading)
      if !editing { ToolbarItemGroup(placement: .topBarLeading) { history } }
      if !layout.stackedTabs(panel) {
        ToolbarItem(placement: .topBarLeading) {
          TabletTabs(tabs: tabs, actions: actions)
            .frame(width: layout.size.width - 444 - extraToolsWidth)
        }.sharedBackgroundVisibility(.hidden)
      }
      if !editing && hasNote {
        ToolbarItem(placement: .topBarTrailing) { pen }
      }
      if !editing { ToolbarItem(placement: .topBarTrailing) { magnifier } }
      outlineToggle(.topBarTrailing)
      if !editing { create(.topBarTrailing) }
    }
  }

  fileprivate var magnifier: some View {
    Button(action: search) { Label { Text("Search the Vault") } icon: { PixelIcon(.search) } }.accessibilityLabel("Search the Vault")
  }

  private var tabCount: some ToolbarContent {
    ToolbarItemGroup(placement: .bottomBar) { tabButtons }
  }

  @ViewBuilder fileprivate var tabButtons: some View {
    magnifier
    Button(action: showTabs) {
      if layout.duoBar { countLabel }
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
    return Image(uiImage: renderer.uiImage ?? UIImage()).renderingMode(.template)
  }

  fileprivate func toggle(_ side: Panel, _ name: LocalizedStringKey, _ icon: Icon, _ active: Icon) -> some View {
    Button { panel = layout.toggle(side, in: panel) } label: {
      Label { Text(name) } icon: { PixelIcon(panel?.shows(side) == true ? active : icon) }
    }
    .accessibilityLabel(name)
    .accessibilityAddTraits(panel?.shows(side) == true ? .isSelected : [])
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
  var size: CGFloat = Tokens.rowIos
  @ViewBuilder let content: Content

  var body: some View {
    HStack(spacing: 52 - size) { content }
      .labelStyle(.iconOnly)
      .menuStyle(.button)
      .buttonStyle(IslandButton(size: size))
      .glassEffect(.regular.interactive(), in: .capsule)
  }

  private struct IslandButton: ButtonStyle {
    @Environment(\.isEnabled) private var enabled
    let size: CGFloat

    func makeBody(configuration: Configuration) -> some View {
      configuration.label
        .frame(width: size, height: size)
        .contentShape(Rectangle())
        .opacity(enabled ? 1 : 0.3)
        .background(configuration.isPressed ? Colors.text.opacity(0.1) : .clear, in: Circle())
    }
  }
}

extension View {
  func documentTools<Tools: View>(_ layout: PanelLayout, _ toolbar: NoteToolbar?, @ViewBuilder tools: () -> Tools) -> some View {
    let controls = tools()
    return self.toolbar {
      if !layout.titlesAboveBar {
        ToolbarItemGroup(placement: layout.column ? .topBarLeading : .topBarTrailing) { controls }
      }
      if let toolbar { toolbar.tablet { controls } }
    }
  }
}

// Keep one item in the navigation bar. Changing the item list morphs the glass at release.
private struct TabletBar<Tools: View>: View {
  let toolbar: NoteToolbar
  let tools: Tools

  var body: some View {
    let layout = toolbar.layout
    toolbar.motion.tabletBar(layout, toolbar.panel) { left, right in
      HStack(spacing: 0) {
        if !toolbar.editing { GlassIsland { toolbar.history } }
        Spacer(minLength: 0)
        GlassIsland {
          tools
          if !toolbar.editing && toolbar.hasNote { toolbar.pen }
          if !toolbar.editing { toolbar.magnifier }
          toolbar.toggle(.outline, "Outline", .panelRight, .panelRightFilled)
            .disabled(toolbar.tabs.current.document?.headings == nil)
        }
        if !toolbar.editing {
          CreateMenu(includeFolder: false).padding(.leading, 22)
        }
      }
      .padding(.leading, 5 + max(0, left - 52))
      .padding(.trailing, toolbar.editing ? right - 5 : right)
    }
  }
}

struct MovingTabs: View {
  let toolbar: NoteToolbar

  var body: some View {
    let layout = toolbar.layout
    toolbar.motion.tabletBar(layout, toolbar.panel) { left, right in
      tabs(layout, width: layout.size.width - left - right, left: left)
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .ignoresSafeArea(.container)
  }

  private func tabs(_ layout: PanelLayout, width: CGFloat, left: CGFloat) -> some View {
    // Drop below the glass before expanding to fill the second row.
    let (drop, expand) = layout.tabRowProgress(documentWidth: width)
    let inset = max(14, 66 - left) + (toolbar.editing ? 0 : 108)
    let inline = width - 444 + min(60, left) - toolbar.extraToolsWidth
    let length = inline + (width - 2 * Tokens.fib13 - inline) * expand
    return TabletTabs(tabs: toolbar.tabs, actions: toolbar.actions)
      .frame(width: max(0, length))
      .offset(x: left + inset + (Tokens.fib13 - inset) * expand, y: layout.insets.top + 54 * drop)
  }
}

struct DuoBar: View {
  @Environment(\.panelReveal) private var reveal
  let toolbar: NoteToolbar

  var body: some View {
    HStack(spacing: 0) {
      GlassIsland(size: 48) { toolbar.history }
      Spacer(minLength: 0)
      GlassIsland(size: 48) { toolbar.tabButtons }
      CreateMenu(includeFolder: false).padding(.leading, 23)
    }
    .padding(.leading, 20 + 22 * reveal.first)
    .padding(.trailing, 31 + 22 * reveal.second)
    .padding(.bottom, 23)
  }
}
