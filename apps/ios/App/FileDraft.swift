import Foundation

/// Unsubmitted forms stay local to the app, separate from the vault and the share extension.
struct FileDraft<Value: Codable> {
  private let key: String

  init(_ folder: OpenFolder, _ entry: Entry) {
    key = "draft." + folder.root.standardizedFileURL.appending(path: entry.path).absoluteString
  }

  func read() -> Value? {
    guard let data = UserDefaults.standard.data(forKey: key) else { return nil }
    return try? PropertyListDecoder().decode(Value.self, from: data)
  }

  func save(_ value: Value) {
    if let data = try? PropertyListEncoder().encode(value) { UserDefaults.standard.set(data, forKey: key) }
  }

  func clear() { UserDefaults.standard.removeObject(forKey: key) }
}

struct StoredText: Codable {
  let original: String
  let text: String
}
