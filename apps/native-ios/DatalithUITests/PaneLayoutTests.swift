import XCTest

final class PaneLayoutTests: XCTestCase {
  let size = CGSize(width: 940, height: 650)
  let vertical = CGRect(x: 412, y: 0, width: 18, height: 650)
  let horizontal = CGRect(x: 0, y: 301, width: 940, height: 12)

  func testClosedAndResizedWindows() {
    func layout(_ width: CGFloat, _ state: FoldState) -> PaneLayout {
      PaneLayout(size: CGSize(width: width, height: 650), regular: true, accessible: false,
                 docked: true, editing: false, fold: state, division: nil)
    }
    XCTAssertEqual(layout(940, .closed).posture, .drawer)
    for width: CGFloat in [320, 398, 597, 699] {
      XCTAssertEqual(layout(width, .unavailable).posture, .drawer)
      XCTAssertEqual(layout(width, .unavailable).content.width, width)
    }
    for width: CGFloat in [700, 796, 940, 1194] {
      let panes = layout(width, .unavailable)
      XCTAssertEqual(panes.posture, .columns)
      XCTAssertEqual(panes.sidebar.maxX, panes.content.minX)
      XCTAssertEqual(panes.content.maxX, width)
    }
  }

  func testOpenAndPartialPanesAvoidOffCenterDivisions() {
    for state: FoldState in [.partial, .flat] {
      let panes = PaneLayout(size: size, regular: false, accessible: false, docked: true,
                             editing: false, fold: state, division: vertical)
      XCTAssertEqual(panes.posture, state == .flat ? .flatVertical : .book)
      XCTAssertEqual(panes.sidebar.maxX, vertical.minX)
      XCTAssertEqual(panes.content.minX, vertical.maxX)
    }
    for editing in [false, true] {
      let panes = PaneLayout(size: size, regular: false, accessible: false, docked: true,
                             editing: editing, fold: .partial, division: horizontal)
      XCTAssertEqual(panes.posture, .tabletop)
      XCTAssertEqual(panes.content.maxY, horizontal.minY)
      if editing { XCTAssertTrue(panes.sidebar.isEmpty) }
      else { XCTAssertEqual(panes.sidebar.minY, horizontal.maxY) }
    }
    let flat = PaneLayout(size: size, regular: false, accessible: false, docked: true,
                          editing: false, fold: .flat, division: horizontal)
    XCTAssertEqual(flat.posture, .flatHorizontal)
    XCTAssertEqual(flat.band, horizontal)
    XCTAssertEqual(flat.sidebar.maxX, flat.content.minX)
  }
}
