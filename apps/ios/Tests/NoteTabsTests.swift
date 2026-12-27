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
