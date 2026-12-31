import Foundation
import Testing

@testable import DatalithDuo

@Test func backRestoresTheReadingPlaceInTheOriginalTab() throws {
  let catalog = try documentationCatalog()
  func note(_ title: String) -> OpenDocument {
    let entry = Entry(
      path: title + ".md", parent: "", title: title, icon: "note", folder: false, readable: true)
    let content = NoteSource(title + "\n\nSecond paragraph.", path: entry.path, catalog: catalog, editable: false)
    return OpenDocument(entry: entry, content: .note(content), headings: [])
  }

  let first = note("Monday")
  let second = note("Tuesday")
  let place = ReadingPlace.paragraph(1, anchor: 0.1)
  var tabs = NoteTabs()
  tabs.open(first, for: .open(first.entry))
  tabs.save(place)
  tabs.open(second, for: .open(second.entry))
  tabs.open(first, for: .newTab(first.entry))
  #expect(tabs.current.destination(.back) == nil)

  tabs.select(0)
  #expect(tabs.current.destination(.back) == first.entry)
  tabs.open(first, for: .back)
  #expect(tabs.current.place == place)
  #expect(tabs.current.destination(.forward) == second.entry)
}

@Test func aHyphenatedLinkFindsTheParagraphAfterANestedList() throws {
  let entry = Entry(path: "Plan.md", parent: "", title: "Plan", icon: "note", folder: false, readable: true)
  let source = "3. First\n    - [x] Child\n4. Last\n\n## Mon été"
  let note = NoteSource(source, path: entry.path, catalog: try documentationCatalog(), editable: false)
  #expect(note.paragraphs.map(\.prefix) == ["3.", "•", "4.", ""])
  #expect(note.paragraphs.map(\.listDepth) == [1, 2, 1, 0])
  #expect(note.paragraphs.compactMap(\.checkbox).map(\.checked) == [true])
  var tabs = NoteTabs()
  tabs.open(OpenDocument(entry: entry, content: .note(note), headings: note.headings),
    for: .heading(entry, "mon-été"))
  #expect(tabs.current.place == .paragraph(3, anchor: 0))
}

@MainActor @Test func reopeningRestoresTheActiveNoteAndItsReadingPlace() async throws {
  let folder = try await OpenFolder.documentation()
  let entry = try #require(folder.files["Welcome.md"])
  var tabs = NoteTabs()
  tabs.open(try OpenDocument(entry: entry, folder: folder), for: .newTab(entry))
  let navigation = ReaderNavigation(tabs: tabs)
  let place = ReadingPlace.paragraph(2, anchor: 0.05)
  navigation.remember(place)
  navigation.hideBars(true)

  let data = try PropertyListEncoder().encode(navigation.session(in: folder))
  let session = try PropertyListDecoder().decode(NoteTabs.Session.self, from: data)
  let reader = ReaderNavigation(tabs: session.restore(in: folder), barsHidden: session.barsHidden)
  #expect(reader.tabs.tabs.count == 2)
  #expect(reader.tabs.selected == 1)
  #expect(reader.document?.entry == entry)
  #expect(reader.tabs.current.place == place)
  #expect(reader.barsHidden)
}

@Test func pendingChecksOnlyFlipTheirOwnRowUntilTheSaveFinishes() throws {
  let catalog = try documentationCatalog()
  let note = NoteSource("- [ ] First\n- [x] Second", path: "Plan.md", catalog: catalog, editable: true)
  let first = try #require(note.paragraphs.first)
  let second = try #require(note.paragraphs.last)
  let a = try #require(first.checkbox?.offset)
  let b = try #require(second.checkbox?.offset)
  #expect(first.checked(pending: [a]))
  #expect(second.checked(pending: [a]))
  #expect(!first.checked(pending: [a, b, a]))
  #expect(!second.checked(pending: [a, b, a]))
  #expect(!first.checked(pending: []))
  let saved = try #require(toggleCheckbox(source: note.text, offset: a))
  let row = try #require(NoteSource(saved, path: "Plan.md", catalog: catalog, editable: true).paragraphs.first)
  #expect(row.checked(pending: []))
  #expect(!row.checked(pending: [a]))
}
