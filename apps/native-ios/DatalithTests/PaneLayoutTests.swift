import XCTest

@testable import Datalith

/// The panes per posture and window (PaneLayout), as the GPUI port laid them out: iPad sizes, a
/// phone, and the iPhone Duo's five postures (closed, half-open book, half-open tabletop, open
/// upright, open sideways). The hinge is given as the window's division, as UIKit reports it.
final class PaneLayoutTests: XCTestCase {
  /// The body size at the default text size, and at the largest accessibility size.
  private let rem: CGFloat = 17
  private let largest: CGFloat = 53

  private func layout(
    _ width: CGFloat, _ height: CGFloat, rem: CGFloat = 17, hidden: Bool = false,
    fold: FoldState = .unavailable, division: CGRect? = nil, typing: Bool = false,
    keyboardTop: CGFloat? = nil, editorBar: Bool = false
  ) -> PaneLayout {
    PaneLayout(
      size: CGSize(width: width, height: height), window: CGSize(width: width, height: height),
      rem: rem, hidden: hidden, typing: typing, keyboardTop: keyboardTop, editorBar: editorBar,
      fold: fold, division: division)
  }

  func testAnIPadDocksTheSidebarAtEveryTextSizeAndHidesItOnTheToggle() {
    // iPad Pro 11" upright and sideways, iPad mini upright, half of an iPad sideways.
    for (width, height) in [(834, 1194), (1194, 834), (744, 1133), (590, 834)] as [(CGFloat, CGFloat)] {
      for rem in [rem, 24, largest] {
        let panes = layout(width, height, rem: rem)
        XCTAssertEqual(panes.posture, .columns, "\(width)×\(height) at \(rem)")
        XCTAssertTrue(panes.hideable)
        XCTAssertEqual(panes.sidebar.minX, 0)
        XCTAssertEqual(panes.sidebar.maxX, panes.content.minX)
        XCTAssertEqual(panes.content.maxX, width)
        // 17 body sizes wide, at most 40% of the window: it narrows as the text grows, never
        // under its toolbar's 280 points.
        XCTAssertEqual(panes.sidebar.width, max(min(17 * rem, 0.4 * width), 280).rounded())
        XCTAssertGreaterThanOrEqual(panes.sidebar.width, 280)
        XCTAssertNil(panes.presentationPane)
        let hidden = layout(width, height, rem: rem, hidden: true)
        XCTAssertEqual(hidden.posture, .columns)
        XCTAssertTrue(hidden.sidebar.isEmpty)
        XCTAssertEqual(hidden.content, CGRect(x: 0, y: 0, width: width, height: height))
      }
    }
  }

  func testNarrowWindowsAndPhonesUseTheDrawer() {
    // Slide Over and a third of an iPad; a phone upright; a Duo closed upright.
    for (width, height) in [(320, 1194), (375, 834), (402, 874), (466, 1000)] as [(CGFloat, CGFloat)] {
      let panes = layout(width, height)
      XCTAssertEqual(panes.posture, .drawer, "\(width)×\(height)")
      XCTAssertFalse(panes.hideable)
      XCTAssertEqual(panes.content, CGRect(x: 0, y: 0, width: width, height: height))
      XCTAssertEqual(panes.sidebar.width, min(320, width * 0.85))
    }
  }

  func testAPhoneSidewaysDocksWhileItsTextLeavesRoomForTwoColumns() {
    XCTAssertEqual(layout(874, 402).posture, .columns)
    XCTAssertEqual(layout(874, 402, rem: 30).posture, .drawer)
    // A Duo closed, sideways: the same rule, the fold reported closed.
    XCTAssertEqual(layout(1000, 466, fold: .closed).posture, .columns)
    XCTAssertEqual(layout(1000, 466, rem: largest, fold: .closed).posture, .drawer)
  }

  func testTheDuoOpenFlatIsOneSurfaceWithACollapsibleSidebar() {
    // Upright (the fold level) and sideways (the fold upright): nothing is pinned to a half.
    let upright = CGRect(x: 0, y: 470, width: 669, height: 11)
    let sideways = CGRect(x: 470, y: 0, width: 11, height: 669)
    for (width, height, division) in [(669, 951, upright), (951, 669, sideways)]
      as [(CGFloat, CGFloat, CGRect)]
    {
      let panes = layout(width, height, fold: .flat, division: division)
      XCTAssertEqual(panes.posture, .columns, "\(width)×\(height)")
      XCTAssertTrue(panes.hideable)
      XCTAssertEqual(panes.sidebar.width, max(min(17 * rem, 0.4 * width), 280).rounded())
      let hidden = layout(width, height, hidden: true, fold: .flat, division: division)
      XCTAssertTrue(hidden.sidebar.isEmpty)
      XCTAssertEqual(hidden.content.width, width)
    }
  }

  func testHalfOpenLikeABookEachPaneKeepsItsHalf() {
    let hinge = CGRect(x: 470, y: 0, width: 11, height: 669)
    for hidden in [false, true] {
      for rem in [rem, largest] {
        let panes = layout(951, 669, rem: rem, hidden: hidden, fold: .partial, division: hinge)
        XCTAssertEqual(panes.posture, .book)
        // No toggle: the sidebar keeps the left half, hidden or not, at every text size.
        XCTAssertFalse(panes.hideable)
        XCTAssertEqual(panes.sidebar, CGRect(x: 0, y: 0, width: 470, height: 669))
        XCTAssertEqual(panes.content, CGRect(x: 481, y: 0, width: 470, height: 669))
        XCTAssertEqual(panes.presentationPane, panes.content)
        XCTAssertNil(panes.keyboardBar)
      }
    }
    // The keyboard spans both halves, under the book: the panes stay.
    let typing = layout(951, 669, fold: .partial, division: hinge, typing: true, keyboardTop: 380,
                        editorBar: true)
    XCTAssertEqual(typing.sidebar.width, 470)
    XCTAssertNil(typing.keyboardBar)
  }

  func testHalfOpenOnATableTheNoteIsAboveAndTheKeyboardAndItsKeysBelow() {
    let hinge = CGRect(x: 0, y: 470, width: 669, height: 11)
    // Reading: the content above the fold, the sidebar below it.
    let reading = layout(669, 951, hidden: true, fold: .partial, division: hinge)
    XCTAssertEqual(reading.posture, .tabletop)
    XCTAssertFalse(reading.hideable)
    XCTAssertEqual(reading.content, CGRect(x: 0, y: 0, width: 669, height: 470))
    XCTAssertEqual(reading.sidebar, CGRect(x: 0, y: 481, width: 669, height: 470))
    XCTAssertEqual(reading.presentationPane, reading.content)
    XCTAssertNil(reading.keyboardBar)
    // Typing in a field (search, a task): the lower half is the keyboard's, the content stays above.
    let field = layout(669, 951, fold: .partial, division: hinge, typing: true, keyboardTop: 640)
    XCTAssertTrue(field.sidebar.isEmpty)
    XCTAssertEqual(field.content.height, 470)
    XCTAssertNil(field.keyboardBar)
    // Editing a note: its keys sit on the lower half right above the keyboard.
    let editing = layout(669, 951, fold: .partial, division: hinge, typing: true, keyboardTop: 640,
                         editorBar: true)
    XCTAssertEqual(editing.content, CGRect(x: 0, y: 0, width: 669, height: 470))
    XCTAssertEqual(editing.keyboardBar, CGRect(x: 0, y: 592, width: 669, height: 48))
    // A keyboard taller than the lower half: the keys stay right above it, and the note ends
    // where they start.
    let tall = layout(669, 951, fold: .partial, division: hinge, typing: true, keyboardTop: 470,
                      editorBar: true)
    XCTAssertEqual(tall.keyboardBar?.minY, 422)
    XCTAssertEqual(tall.content.height, 422)
    // A hardware keyboard (no software one over the shell): the keys at the bottom.
    let hardware = layout(669, 951, fold: .partial, division: hinge, typing: true, editorBar: true)
    XCTAssertEqual(hardware.keyboardBar?.maxY, 951)
  }

  func testHalfOpenWithNoDivisionFoldsAcrossTheMiddleOfTheLongerSide() {
    // What a simulator with an injected posture gets: no reserved region.
    let tabletop = layout(402, 874, fold: .partial)
    XCTAssertEqual(tabletop.posture, .tabletop)
    XCTAssertEqual(tabletop.content.height, 437)
    XCTAssertEqual(tabletop.sidebar.minY, 437)
    let book = layout(874, 402, fold: .partial)
    XCTAssertEqual(book.posture, .book)
    XCTAssertEqual(book.sidebar.width, 437)
    XCTAssertEqual(book.content.minX, 437)
  }

  func testTheKeyboardShrinkingTheSafeAreaKeepsTheFoldWhereTheWindowFolds() {
    // An upright window with no division: the keyboard leaves a safe area wider than tall, yet
    // the fold still runs level across the window's middle.
    let panes = PaneLayout(
      size: CGSize(width: 466, height: 300), window: CGSize(width: 466, height: 700),
      origin: CGPoint(x: 0, y: -20), rem: rem, hidden: false, typing: true, keyboardTop: 300,
      editorBar: true, fold: .partial, division: nil)
    XCTAssertEqual(panes.posture, .tabletop)
    XCTAssertEqual(panes.keyboardBar?.minY, 252)
    XCTAssertEqual(panes.content.height, 252)
  }

  func testADivisionOutsideTheWindowIsNoFold() {
    // A window beside another (iPad multitasking) that the hinge does not cross.
    let panes = layout(834, 1194, fold: .partial, division: CGRect(x: 2000, y: 0, width: 11, height: 1194))
    XCTAssertEqual(panes.posture, .columns)
  }

  func testTheParityWalkSetsTheWideLayoutWhateverTheWindow() {
    let panes = PaneLayout(
      size: CGSize(width: 402, height: 874), window: CGSize(width: 402, height: 874), rem: rem,
      hidden: false, fold: .unavailable, division: nil, columns: true)
    XCTAssertEqual(panes.posture, .columns)
  }
}
