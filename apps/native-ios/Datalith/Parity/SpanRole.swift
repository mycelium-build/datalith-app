import UIKit

// The registry of SpanRole (architecture §12.7): how each role of a span in reading looks, and
// whether a tap on it is one the core follows. A new role fails this build until it is drawn here.

extension SpanRole {
  /// Whether a tap on a span of this role does something: it is a link the text view offers
  /// (a tap follows it, a long press opens the core's link sheet, `VoiceOver` lists it).
  var followable: Bool {
    switch self {
    case .text: false
    case .link: true
    case .wikilink: true
    // A wiki link to no file: a tap says it is not found, as on the desktop.
    case .unresolvedWikilink: true
    // An image is an attachment: its tap is the reader's own (`ReaderBlockKind`).
    case .image: false
    case .tag: false
    }
  }

  /// The colour and underline of this role, as on the desktop: links accent and underlined, a
  /// link to no file muted with a dashed underline.
  @MainActor func attributes() -> [NSAttributedString.Key: Any] {
    let link = Theme.link
    let muted = Theme.ui("muted.foreground", fallback: .secondaryLabel)
    switch self {
    case .text:
      return [:]
    case .link:
      return [.foregroundColor: link, .underlineStyle: NSUnderlineStyle.single.rawValue]
    case .wikilink:
      return [.foregroundColor: link, .underlineStyle: NSUnderlineStyle.single.rawValue]
    case .unresolvedWikilink:
      return [
        .foregroundColor: muted,
        .underlineStyle: NSUnderlineStyle.patternDash.rawValue | NSUnderlineStyle.single.rawValue,
      ]
    case .image:
      // An image's alternative text, shown when the image cannot be.
      return [
        .foregroundColor: muted,
        .backgroundColor: Theme.ui("muted.background", fallback: .secondarySystemFill),
      ]
    case .tag:
      // A #tag: the accent, as the old Android reader drew it.
      return [.foregroundColor: link]
    }
  }
}

extension ReaderSpan {
  /// The span's font: the block's `font` with its emphasis, struck through when it is; code in
  /// the code font, tinted.
  @MainActor func attributes(
    font: UIFont, style: UIFont.TextStyle, traits: UITraitCollection
  ) -> [NSAttributedString.Key: Any] {
    var face = code ? ThemeFonts.ui(.code, style, traits: traits) : font
    if bold { face = face.withTraits(.traitBold) }
    if italic { face = face.withTraits(.traitItalic) }
    var attributes = role.attributes()
    attributes[.font] = face
    if strikethrough {
      attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
    }
    if code, attributes[.backgroundColor] == nil {
      attributes[.backgroundColor] = Theme.ui("muted.background", fallback: .secondarySystemFill)
    }
    return attributes
  }
}

extension UIFont {
  func withTraits(_ traits: UIFontDescriptor.SymbolicTraits) -> UIFont {
    guard
      let descriptor = fontDescriptor.withSymbolicTraits(
        fontDescriptor.symbolicTraits.union(traits))
    else { return self }
    return UIFont(descriptor: descriptor, size: 0)
  }
}
