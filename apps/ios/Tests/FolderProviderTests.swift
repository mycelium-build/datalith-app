import Foundation
import Testing

@testable import DatalithDuo

@Test func savingDoesNotReplaceAnExternalChange() throws {
  let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
  try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
  defer { try? FileManager.default.removeItem(at: root) }
  let provider = try FolderProvider(root: root)
  let original = Data("First version".utf8)
  let other = Data("Changed elsewhere".utf8)
  try provider.create(path: "Note.md", folder: false, data: original)
  try other.write(to: root.appending(path: "Note.md"), options: .atomic)
  #expect(throws: VaultError.Conflict) {
    try provider.write(path: "Note.md", expected: original, data: Data("Local draft".utf8))
  }
  #expect(try provider.read(path: "Note.md") == other)
}

@Test func aSavedFolderCanMoveButMustNotOpenInTheTrash() throws {
  let manager = FileManager.default
  let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
  let folder = root.appending(path: "Plants")
  let moved = root.appending(path: "Garden")
  let trash = root.appending(path: ".Trash")
  try manager.createDirectory(at: folder, withIntermediateDirectories: true)
  defer { try? manager.removeItem(at: root) }
  let saved = try SavedFolder(folder, cloud: false)
  try manager.moveItem(at: folder, to: moved)
  #expect(try saved.resolve().lastPathComponent == "Garden")
  try manager.createDirectory(at: trash, withIntermediateDirectories: false)
  try manager.moveItem(at: moved, to: trash.appending(path: "Garden"))
  #expect(throws: CocoaError.self) { try saved.resolve() }
}
