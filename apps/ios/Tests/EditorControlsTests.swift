import Testing
import UIKit

@testable import DatalithDuo

@MainActor @Test func undoReplaceAllRestoresTheInsertionPoint() throws {
  let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
  let window = UIWindow(windowScene: scene)
  let root = UIViewController()
  window.rootViewController = root
  window.makeKeyAndVisible()
  defer { window.isHidden = true }
  let editor = UITextView(frame: root.view.bounds)
  root.view.addSubview(editor)
  let original = "A pear and a pear. 🍐"
  editor.text = original
  editor.becomeFirstResponder()
  let cursor = NSRange(location: 2, length: 0)
  editor.selectedRange = cursor
  let controls = EditorControls(path: "Fruit.md", catalog: try documentationCatalog())
  controls.connect(editor)
  controls.replaceAll("pear", with: "plum", matches: TextMatches("pear", in: original).ranges)
  #expect(editor.text == "A plum and a plum. 🍐")
  controls.history(redo: false)
  #expect(editor.text == original)
  #expect(editor.selectedRange == cursor)
  editor.insertText("X")
  #expect(editor.text == "A Xpear and a pear. 🍐")
}

@MainActor @Test func movingLinesKeepsBothEmoji() throws {
  let editor = UITextView()
  editor.text = "- 🍎 Apples\n- 🍞 Bread"
  let controls = EditorControls(path: "Food.md", catalog: try documentationCatalog())
  controls.connect(editor)
  editor.selectedRange = NSRange(location: 17, length: 0)
  controls.format(.moveUp)
  #expect(editor.text == "- 🍞 Bread\n- 🍎 Apples")
}

@MainActor @Test func selectionEdgesKeepTheLastCharacterWhole() throws {
  let editor = UITextView()
  editor.text = "a🍎b"
  let controls = EditorControls(path: "Fruit.md", catalog: try documentationCatalog())
  controls.connect(editor)
  editor.selectedRange = NSRange(location: 1, length: 0)
  controls.toggleSelection()
  controls.move(.left, edge: .start)
  controls.move(.right, edge: .end)
  #expect(editor.selectedRange == NSRange(location: 0, length: 3))
  controls.move(.right, edge: .start)
  controls.move(.right, edge: .start)
  controls.move(.left, edge: .end)
  #expect(editor.selectedRange == NSRange(location: 1, length: 2))
}

@MainActor @Test func scrollingAGroupedTablePinsBothEdgesWithoutLayingOutTheWholeFile() throws {
  let layout = BaseTableLayout()
  layout.columns = 20
  layout.append(heading: 80)
  layout.append(heading: 46)
  layout.append(heading: 50)
  layout.append(heading: 50, rows: 5_000)
  let view = UICollectionView(frame: CGRect(x: 0, y: 0, width: 410, height: 300), collectionViewLayout: layout)
  let origin = CGPoint(x: 3 * layout.otherWidth, y: 226 + 200 * layout.rowHeight)
  view.bounds.origin = origin
  let visible = try #require(layout.layoutAttributesForElements(in: view.bounds))
  let corner = try #require(visible.first { $0.indexPath == IndexPath(item: 0, section: 1) })
  let name = try #require(visible.first { $0.indexPath == IndexPath(item: 1 + 201 * layout.columns, section: 3) })
  #expect(corner.frame.origin == origin)
  #expect(name.frame.minX == origin.x)
  #expect(name.frame.minY == origin.y + layout.rowHeight)
  #expect(corner.zIndex > name.zIndex)
  #expect(visible.count < 60)
  #expect(visible.allSatisfy { $0.indexPath.section == 1 || $0.indexPath.section == 3 })
}

@MainActor @Test func openingViewOptionsBuildsOneDeferredListPerColumnAndNoFilterValues() async throws {
  let catalog = try documentationCatalog()
  let source = "views:\n  - type: table\n    name: Notes\n    order: [file.name, file.folder]\n"
  let request = catalog.baseView(source: source, selectedName: nil)
  while request.state() == .loading { try await Task.sleep(for: .milliseconds(5)) }
  let data = try #require(BaseSnapshot(request))
  #expect(!data.rows.isEmpty)
  let place = BasePlace()
  let menu = BaseMenu(data: data, options: place.settings, menu: .constant(BaseMenuPresentation()),
    find: {}, yaml: {}, writable: false, popover: true)
  let filters = menu.filters
  #expect(filters.map(\.name) == data.info.columns.map(\.label))
  let deferred = filters.map(\.load)
  #expect(deferred.count == 2)
  let folder = try #require(filters.last)
  let choices = folder.load()
  #expect(choices == request.filterChoices(column: 1))
  let choice = try #require(choices.last)
  folder.selected = choice
  #expect(place.options.filters == [1: choice])
  #expect(menu.filters.last?.selected == choice)
  folder.selected = nil
  #expect(!place.options.active)
}

@MainActor @Test func literalFindKeepsOriginalUTF16RangesAndReplacesOnlyEditorHits() throws {
  let editor = UITextView()
  let source = "🍎Été e\u{301}té ete 👋"
  editor.text = source
  let controls = EditorControls(path: "Find.md", catalog: try documentationCatalog())
  controls.connect(editor)
  let hits = TextMatches("ÉTÉ", in: source)
  #expect(hits.ranges == [NSRange(location: 2, length: 3), NSRange(location: 6, length: 4)])
  #expect(TextMatches("ete", in: source, options: [.caseInsensitive, .diacriticInsensitive]).ranges.count == 3)
  controls.replaceAll("ÉTÉ", with: "🌻", matches: hits.ranges)
  #expect(editor.text == "🍎🌻 🌻 ete 👋")
  #expect(editor.selectedRange == NSRange(location: 4, length: 0))
}

@Test func closingBaseOptionsFromAChildReopensAtTheRoot() {
  var menu = BaseMenuPresentation()
  for page in [BaseMenuPresentation.Page.filter(1), .columns, .filter(0)] {
    menu.showing = true
    #expect(menu.path.isEmpty)
    menu.path.append(page)
    #expect(menu.showing)
    let edit = menu.dismissed()
    #expect(!edit)
    #expect(!menu.showing)
  }
  menu.showing = true
  menu.path.append(.filter(0))
  menu.showing = false
  #expect(menu.path.isEmpty)
  menu.showing = true
  menu.editAfterDismiss = true
  let edit = menu.dismissed()
  let repeated = menu.dismissed()
  #expect(edit && !repeated)
}

@Test func librarySummaryValuesKeepTheDisplayedClockAndOnlyShortenDates() {
  func summary(_ title: String, _ text: String) -> BaseSummary {
    BaseSummary(source: "file.mtime", label: "Updated", title: title, text: text)
  }
  for date in ["2026-12-29 13:00:00", "2026-12-29T13:00:00.123Z", "2026-12-29T13:00+02:00"] {
    #expect(summary("Latest", date).summaryValue == "29 Dec · 13:00")
  }
  #expect(summary("Earliest", "2026-12-29").summaryValue == "29 Dec")
  for raw in ["545", "2026-02-31", "2026-12-29 draft", "2026-12-29 27:00:00"] {
    #expect(summary("Max", raw).summaryValue == raw)
  }
  #expect(summary("Sum", "545").symbol == "Σ")
  #expect(summary("roundedAverage", "4").symbol == "x̄")
  #expect(summary("Latest", "").operationIcon == "calendar")
}
