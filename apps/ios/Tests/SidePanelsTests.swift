import SwiftUI
import Testing

@testable import DatalithDuo

@Test func directionChoosesThePanelUntilOneIsVisible() {
  let layout = PanelLayout(insets: EdgeInsets(), size: CGSize(width: 951, height: 669))
  let left = layout.fullWidth / 4
  let right = layout.fullWidth - left

  #expect(layout.side(startX: right, velocityX: 1, visible: .zero, hasOutline: true) == .files)
  #expect(layout.side(startX: left, velocityX: -1, visible: .zero, hasOutline: true) == .outline)
  #expect(layout.side(startX: right, velocityX: 1, visible: Reveal(0, 1), hasOutline: true) == .outline)
  #expect(layout.side(startX: left, velocityX: -1, visible: Reveal(1, 0), hasOutline: true) == .files)
  #expect(layout.side(startX: right, velocityX: -1, visible: .zero, hasOutline: false) == .files)
}

// A view can redraw as soon as the change is announced, and nothing tells it again afterwards.
@MainActor @Test func theNewPanelIsReadableWhenItsChangeIsAnnounced() {
  let layout = PanelLayout(insets: EdgeInsets(), size: CGSize(width: 1210, height: 834), tablet: true)
  let navigation = ReaderNavigation()
  nonisolated(unsafe) var announced = navigation.panel(layout)
  #expect(announced == .files)

  withObservationTracking {
    _ = navigation.panel(layout)
  } onChange: {
    announced = MainActor.assumeIsolated { navigation.panel(layout) }
  }
  navigation.show(nil, layout)

  #expect(announced == nil)
}

// No panel may cover a line, on either side of a movement.
@MainActor @Test(arguments: [(1210.0, 834.0), (834.0, 1210.0)]) func aMovingPanelNeverCoversTheNote(_ window: (Double, Double)) {
  let layout = PanelLayout(insets: EdgeInsets(), size: CGSize(width: window.0, height: window.1), tablet: true)
  for resting in layout.independent ? [0.0, 1.0] : [0.0] {
    for step in 0...100 {
      let moving = Double(step) / 100
      let visible = layout.size.width - layout.width * (resting + moving)
      let panels = layout.steadyPanels(Reveal(resting, moving))
      let column = layout.column(besides: panels, visible: visible)
      // CGFloat on both sides: #expect finds a CGFloat and a Double different even when they are equal.
      #expect(panels == CGFloat(step == 0 ? resting : resting + 1))
      #expect(layout.stackedTabs(besides: panels) == (window.0 < window.1 && step > 0))
      let text = min(column.width, Tokens.measure + 2 * Tokens.marginIos)
      #expect(column.shift + (column.width + text) / 2 <= visible + 0.01)
    }
  }
}

@MainActor @Test func theButtonsOfAFloatingWindowTakeTheirRoomFromTheBar() {
  func layout(_ width: CGFloat) -> PanelLayout {
    PanelLayout(insets: EdgeInsets(), size: CGSize(width: width, height: 834), tablet: true, windowButtons: 66)
  }
  #expect(!layout(705).split)
  #expect(layout(706).split)
  #expect(layout(705).stackedTabs(besides: 0))
  #expect(!layout(706).stackedTabs(besides: 0))
}

@MainActor @Test func theTreeShowsNewFilesAfterItRevealsARenamedOne() async throws {
  func tree(_ files: [String], reveal: String?) -> FileTree {
    FileTree(rows: fileTree(files: files, folders: []).map { .init(entry: $0, depth: 0) }, downloads: nil,
      bottomInset: 0, expanded: .constant([]), reveal: reveal, selected: nil, pick: { _ in },
      folderName: "Vault", openFolder: {}, settings: {})
  }
  func height(_ view: UIView) -> CGFloat? {
    (view as? UIScrollView)?.contentSize.height ?? view.subviews.lazy.compactMap(height).first
  }
  let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
  let window = UIWindow(windowScene: scene)
  let host = UIHostingController(rootView: tree(["Apple.md"], reveal: nil))
  window.rootViewController = host
  window.makeKeyAndVisible()
  defer { window.isHidden = true }
  try await Task.sleep(for: .milliseconds(300))
  host.rootView = tree(["Pear.md"], reveal: "Pear.md")
  try await Task.sleep(for: .seconds(1))
  let before = try #require(height(host.view))
  host.rootView = tree(["Pear.md", "Plum.md"], reveal: "Pear.md")
  try await Task.sleep(for: .milliseconds(500))
  #expect(height(host.view) == before + Tokens.rowDrawer)
}
