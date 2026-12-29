import Foundation
import Testing

@testable import DatalithDuo

@Test func aConflictWaitsForVerifiedBytesAndOnlyResolvesTheChosenVersion() throws {
  let here = Data("Here".utf8)
  let other = Data("Other".utf8)
  var disk = here
  var pending = [1, 2]
  let first = FileConflict(version: 1, current: here, other: other)
  func replace(_ write: (Data) throws -> Void) throws {
    try first.resolve(replacing: true, unresolved: pending, read: { disk }, write: write,
      markResolved: { selected in pending.removeAll { $0 == selected } })
  }

  #expect(throws: VaultError.Unavailable) { try replace { _ in throw VaultError.Unavailable } }
  #expect(throws: VaultError.Unavailable) {
    try replace { bytes in disk = bytes == other ? Data("Truncated".utf8) : bytes }
  }
  #expect(disk == here && pending == [1, 2])

  disk = Data("Later".utf8)
  #expect(throws: VaultError.Conflict) { try replace { disk = $0 } }
  #expect(disk == Data("Later".utf8) && pending == [1, 2])
  #expect(!first.matches(draft: "Still writing"))

  disk = here
  try replace { disk = $0 }
  #expect(disk == other && pending == [2])
  let second = FileConflict(version: 2, current: disk, other: other)
  try second.resolve(replacing: false, unresolved: pending, read: { disk },
    write: { _ in Issue.record("Identical versions must not be written again") },
    markResolved: { selected in pending.removeAll { $0 == selected } })
  #expect(pending.isEmpty)
}

@Test func conflictPassagesReachTheFirstDifferenceAfterALongSharedStart() {
  let start = String(repeating: "Same paragraph\n", count: 100)
  let end = "\nNext\nAnother\nLast"
  let pair = FileConflict(version: 1, current: Data((start + "🍐" + end).utf8),
    other: Data((start + "🍎" + end).utf8))
  let (current, other) = pair.passages
  #expect(current == "…🍐\nNext\nAnother…")
  #expect(other == "…🍎\nNext\nAnother…")
}
