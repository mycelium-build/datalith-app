import Foundation

/// UITextView selections count UTF-16 code units, including for non-BMP characters.
struct EmphasisEdit {
  let range: NSRange
  let text: String
  let selection: NSRange

  init(source: NSString, selection selected: NSRange, marker: String) {
    let count = marker.utf16.count
    let matches = Self.emphasis.matches(
      in: source as String, range: source.lineRange(for: selected))
    for match in matches {
      let inner = match.range(at: 2)
      let stars = match.range(at: 1).length
      let containsCaret =
        selected.length == 0 && selected.location >= inner.location
        && selected.location <= NSMaxRange(inner)
      guard selected == inner || selected == match.range || containsCaret else { continue }
      let active = count == 2 ? stars >= 2 : !stars.isMultiple(of: 2)
      let remaining = active ? stars - count : stars + count
      let delimiters = String(repeating: "*", count: remaining)
      range = match.range
      text = delimiters + source.substring(with: inner) + delimiters
      selection = NSRange(
        location: range.location + remaining
          + (containsCaret ? selected.location - inner.location : 0),
        length: containsCaret ? 0 : inner.length)
      return
    }
    range = selected
    text = marker + source.substring(with: selected) + marker
    selection = NSRange(location: selected.location + count, length: selected.length)
  }

  private static let emphasis = try! NSRegularExpression(
    pattern: #"(?<!\*)(\*{1,3})(?!\*)([^*\r\n]+?)\1(?!\*)"#)
}
