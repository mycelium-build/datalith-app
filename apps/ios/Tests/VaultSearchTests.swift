import Foundation
import Testing
import UIKit

@testable import DatalithDuo

@Test func searchExcerptsKeepValuesAndCleanClippedMarkup() {
  let pairs = [
    ("…The orchard in June](Orchard%20in%20June.png) > Water", "…The orchard in June Water"),
    ("look at [the forecast](https://example…", "look at the forecast…"),
    ("![[photo.png|300]] légende", "légende"),
    ("…Balcon]], et la suite est dans [[Hiver]].", "…Balcon, et la suite est dans Hiver."),
    ("## Au jardin Voir [[Jardin]] et [[Basilic…", "Au jardin Voir Jardin et Basilic…"),
    ("…devient lourd. ### Ce qui a marché - Tomates - Basilic", "…devient lourd. Ce qui a marché - Tomates - Basilic"),
    ("…Fraise | 2 avril | 1,1 kg | | Basilic | 1 mai | ## Le potager ![Le potager…",
      "…Fraise · 2 avril · 1,1 kg · Basilic · 1 mai · Le potager Le potager…"),
    ("| Rent | -120 |", "Rent · -120"),
    ("| Plante | Poids | |---|:--:| | Basilic | 0,3 kg |", "Plante · Poids · Basilic · 0,3 kg"),
  ]
  for (raw, shown) in pairs { #expect(searchExcerpt(raw) == shown) }
  #expect(searchExcerpt("## Au jardin  Voir [[Jardin]] et [[Basilic…", terms: ["Balcon", "Basilic"])
    == "Au jardin Voir Jardin et Basilic… · Balcon")
  let values = "speed > 30, 2**10, #budget, 3 * 12, Paris - Lyon"
  #expect(searchExcerpt(values) == values)
  #expect(searchExcerpt("…téléphone (C) 2026-05-09 Prendre des tomates et du basilic +jardin", task: true)
    == "…téléphone · Prendre des tomates et du basilic +jardin")
  let dated = "(A) Call 2026-12-01 team about 2027-01-05 launch"
  #expect(searchExcerpt(dated, task: true) == dated)
  #expect(searchExcerpt("A | B") == "A | B")
  #expect(searchExcerpt("[Invoice](invoice-march.pdf)", terms: ["march"]).contains("march"))
}

@Test func incomingResultsKeepTheirReadingOrderAndRemoveDeletedFiles() {
  let files = fileTree(files: ["Almond.md", "Birch.md", "Cedar.md"], folders: [])
  let byPath = Dictionary(uniqueKeysWithValues: files.map { ($0.path, $0) })
  let rows = files.map { SearchRow(entry: $0) }
  let added = SearchRow.merge([rows[2], rows[0]], rows, files: byPath)
  #expect(added.map(\.id) == ["Cedar.md", "Almond.md", "Birch.md"])
  let kept = SearchRow.merge(added, [rows[1]], files: byPath.filter { $0.key != "Almond.md" })
  #expect(kept.map(\.id) == ["Cedar.md", "Birch.md"])
}

@Test func typingKeepsOnlyRowsThatStillMatch() throws {
  let file = try #require(fileTree(files: ["Orchard.md"], folders: []).first)
  let row = SearchRow(entry: file)
  #expect(row.stillMatches("orch"))
  #expect(!row.stillMatches("orchid"))
}

@MainActor @Test func completeSearchReplacesProvisionalNamesAfterScrolling() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let provider = try FolderProvider(root: root)
  try provider.create(path: "Chocolat.md", folder: false, data: Data("Goûter".utf8))
  try provider.create(path: "Carnet.md", folder: false, data: Data("Corail".utf8))
  try provider.create(path: "Port.md", folder: false, data: Data("Un récif de corail".utf8))
  let folder = try await OpenFolder(root: root, provider: provider)
  let files = folder.files
  let query = "co"
  var results = SearchResults()
  let names = searchNames(entries: Array(files.values), query: query).map { SearchRow(entry: $0) }
  results.show(names, for: query, partialFiles: files)
  results.scrolling(true)
  try await folder.prepareSearch(retry: false)
  let hits = try folder.catalog.search(query: query)
  try #require(hits.count == 2)
  let ranked = try await SearchRow.ranked(query: query, catalog: folder.catalog, partial: false,
    limit: searchLimits().defaultLimit, highlight: .blue)
  results.show(ranked, for: query)
  results.scrolling(true)
  #expect(results.showingPartial)
  #expect(results.submit(query)?.id == "Chocolat.md")
  #expect(results.visible(for: query).first?.id == "Chocolat.md")
  results.scrolling(false)
  #expect(!results.showingPartial)
  #expect(results.visible(for: query).map(\.hit) == hits.map(Optional.some))
  #expect(results.visible(for: query).map(\.entry) == hits.map(\.item))
  let first = try #require(results.visible(for: query).first)
  try FileManager.default.removeItem(at: root.appending(path: first.id))
  let navigation = ReaderNavigation()
  let action = NoteTabs.Action.result(first.entry, Passage(query, first.hit))
  navigation.navigate(action)
  await navigation.load(action, PanelLayout(insets: .init(), size: .zero), folder: folder)
  #expect(navigation.failed)
}

@Test func changingTheQueryDiscardsADeferredRanking() {
  let entries = fileTree(files: ["Almond.md", "Birch.md"], folders: [])
  let rows = entries.map { SearchRow(entry: $0) }
  var results = SearchResults()
  results.show(rows, for: "a", partialFiles: Dictionary(uniqueKeysWithValues: entries.map { ($0.path, $0) }))
  results.scrolling(true)
  results.show([rows[0]], for: "a")
  results.show([rows[1]], for: "b")
  #expect(results.visible(for: "b").first?.id == "Birch.md")
  results.scrolling(false)
  #expect(results.visible(for: "b").map(\.id) == ["Birch.md"])
}

@MainActor @Test func imageSearchResultWithoutExcerptOpensTheImage() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let provider = try FolderProvider(root: root)
  let png = UIGraphicsImageRenderer(size: CGSize(width: 8, height: 8)).pngData { context in
    UIColor.systemOrange.setFill()
    context.fill(CGRect(x: 0, y: 0, width: 8, height: 8))
  }
  try provider.create(path: "Corail.png", folder: false, data: png)
  try provider.create(path: "Marine.md", folder: false, data: Data("Le corail".utf8))
  let folder = try await OpenFolder(root: root, provider: provider)
  let query = "Corail"
  let names = searchNames(entries: Array(folder.files.values), query: query)
  #expect(names.first?.path == "Corail.png")
  try await folder.prepareSearch(retry: false)
  let ranked = try await SearchRow.ranked(query: query, catalog: folder.catalog, partial: false,
    limit: searchLimits().defaultLimit, highlight: .blue)
  #expect(Set(ranked.map(\.id)) == ["Corail.png", "Marine.md"])
  let row = try #require(ranked.first { $0.id == "Corail.png" })
  #expect(row.excerpt == nil)
  let navigation = ReaderNavigation()
  let action = NoteTabs.Action.result(row.entry, Passage(query, row.hit))
  navigation.navigate(action)
  await navigation.load(action, PanelLayout(insets: .init(), size: .zero), folder: folder)
  #expect(navigation.document?.entry.path == "Corail.png")
  guard case .image(let image?) = navigation.document?.content else {
    Issue.record("Expected a decoded image")
    return
  }
  #expect(image.size.width > 0)
}

@Test func typingKeepsThePreviousRankingButReturnWaitsForTheNewOne() {
  let entries = fileTree(files: ["Kale.md", "Kiwi.md"], folders: [])
  let rows = entries.map { SearchRow(entry: $0) }
  let files = Dictionary(uniqueKeysWithValues: entries.map { ($0.path, $0) })
  var results = SearchResults()
  results.show(rows, for: "k")
  #expect(results.visible(for: "kiwi").map(\.id) == ["Kale.md", "Kiwi.md"])
  #expect(results.submit("kiwi") == nil)
  #expect(results.show([rows[1]], for: "kiwi")?.id == "Kiwi.md")
  #expect(results.show([rows[1]], for: "kiwi") == nil)

  results.show(rows, for: "k", partialFiles: files)
  #expect(results.visible(for: "kiwi").map(\.id) == ["Kiwi.md"])
  #expect(results.submit("kiwi") == nil)
  results.editing("kiwis")
  #expect(results.show([rows[1]], for: "kiwi") == nil)

  results.show(rows, for: "k")
  #expect(results.submit("kiwi") == nil)
  results.failed(for: "kiwi")
  #expect(results.visible(for: "kiwi").isEmpty)
  #expect(results.show([rows[1]], for: "kiwi") == nil)
}

@MainActor @Test func searchShowsTheChosenNumberOfResults() async throws {
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  for number in 1...30 {
    try Data("Corail".utf8).write(to: root.appending(path: "Note \(number).md"))
  }
  let folder = try await OpenFolder(root: root, provider: FolderProvider(root: root))
  try await folder.prepareSearch(retry: false)
  for (limit, count) in [(Int32(10), 10), (25, 25), (50, 30)] {
    for partial in [false, true] {
      let rows = try await SearchRow.ranked(query: "Corail", catalog: folder.catalog, partial: partial,
        limit: limit, highlight: .blue)
      #expect(rows.count == count)
    }
  }
}
