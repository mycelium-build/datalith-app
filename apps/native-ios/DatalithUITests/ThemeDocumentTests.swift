import XCTest

final class ThemeDocumentTests: XCTestCase {
  func testSlotsAreIndependentAndFallbackWhenStoredNameHasWrongMode() throws {
    let variants = [
      ThemeVariant(name: "Solar Light", mode: .light, colors: [:], fonts: [:]),
      ThemeVariant(name: "Solar Night", mode: .dark, colors: [:], fonts: [:]),
    ]
    let index = Dictionary(uniqueKeysWithValues: variants.map { ($0.name, $0) })
    var slots = ThemeSlots()
    slots.apply(variants[1])
    XCTAssertEqual(slots.resolve(.light, in: index).name, "Datalith Light")
    slots.apply(variants[0])
    XCTAssertEqual(slots.resolve(.dark, in: index).name, "Solar Night")
    XCTAssertEqual(slots.resolve(.light, in: index).name, "Solar Light")
    slots.dark = "Solar Light"
    XCTAssertEqual(slots.resolve(.dark, in: index).name, "Datalith Dark")
    XCTAssertEqual(AppearancePreference.system.resolve(system: .dark), .dark)
    XCTAssertEqual(AppearancePreference.light.resolve(system: .dark), .light)
  }
}
