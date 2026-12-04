import Foundation

/// The core's words for this shell's own chrome (`shell_words`), in the device's language.
enum Words {
  static let shell = shellWords(locale: Locale.current.identifier(.bcp47))
}
