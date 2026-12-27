import SwiftUI

struct NoteToolbar: ToolbarContent {
  let layout: PanelLayout
  @Binding var panel: Panel?
  let tabs: NoteTabs
  let navigate: (NoteTabs.Action) -> Void
  let showTabs: () -> Void

  var body: some ToolbarContent {
    let column = layout.insets.leading > 0 || layout.insets.trailing > 0
    if layout.split {
      ToolbarItem(placement: .topBarLeading) {
        toggle(.files, "Files", .panelLeft, .panelLeftFilled)
      }
      ToolbarItem(placement: column ? .topBarLeading : .topBarTrailing) {
        toggle(.outline, "Outline", .panelRight, .panelRightFilled)
          .disabled(tabs.current.document?.headings == nil)
      }
      if column { ToolbarSpacer(.fixed, placement: .topBarLeading) }
    }
    if !column && layout.split && panel == .files {
      panelSpace
    }
    ToolbarItemGroup(placement: column ? .topBarLeading : .bottomBar) {
      Button { navigate(.back) } label: { PixelIcon(.chevronLeft) }
        .accessibilityLabel("Back")
        .disabled(tabs.current.past.isEmpty)
      Button { navigate(.forward) } label: { PixelIcon(.chevronRight) }
        .accessibilityLabel("Forward")
        .disabled(tabs.current.future.isEmpty)
    }
    if !column { ToolbarSpacer(.flexible, placement: .bottomBar) }
    if #available(iOS 27.1, *) {
      tabCount.axisBehavior(.verticalPreferred)
    } else {
      tabCount
    }
    if !column && layout.split && panel == .outline {
      panelSpace
    }
  }

  private var tabCount: some ToolbarContent {
    ToolbarItem(placement: .bottomBar) {
      Button(action: showTabs) {
        Text(tabs.tabs.count.formatted())
          .textStyle(.caption)
          .minimumScaleFactor(0.5)
          .frame(width: Tokens.iconMd, height: Tokens.iconMd)
          .overlay(Rectangle().strokeBorder(lineWidth: Tokens.focusWidth))
      }
      .accessibilityLabel("Open Notes")
      .accessibilityValue(Text(tabs.tabs.count.formatted()))
    }
  }

  private var panelSpace: some ToolbarContent {
    ToolbarItem(placement: .bottomBar) {
      Color.clear.frame(width: layout.width, height: 1).accessibilityHidden(true)
    }
    .sharedBackgroundVisibility(.hidden)
  }

  private func toggle(_ side: Panel, _ name: LocalizedStringKey, _ icon: Icon, _ active: Icon) -> some View {
    Button { panel = panel == side ? nil : side } label: {
      PixelIcon(panel == side ? active : icon)
    }
    .accessibilityLabel(name)
    .accessibilityAddTraits(panel == side ? .isSelected : [])
  }
}
