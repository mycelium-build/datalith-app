import SwiftUI

enum Face: String, CaseIterable {
  case plex = "IBM Plex Sans"
  case mono = "JetBrains Mono"
  case literata = "Literata"
  case ibm = "IBM Plex Serif"
  case news = "Newsreader"
  case source = "Source Serif 4"
  case spectral = "Spectral"

  static let serifs: [Self] = [.literata, .ibm, .news, .source, .spectral]

  func postScriptName(bold: Bool) -> String {
    let base = self == .news ? "Newsreader16pt" : rawValue.replacingOccurrences(of: " ", with: "")
    let suffix = bold ? "-Bold" : (self == .plex ? "" : "-Regular")
    return base + suffix
  }
  func font(_ points: CGFloat = 17, bold: Bool = false, style: Font.TextStyle = .body) -> Font {
    .custom(postScriptName(bold: bold), size: points, relativeTo: style)
  }
}

@Observable final class Typography {
  private var values: [String: String] = [:]
  var error: String?

  init() {
    do { values = try readSettings() }
    catch { self.error = text(key: .unavailable) }
  }

  private func store(_ key: String, _ value: String) {
    do {
      try setSetting(key: key, expected: values[key], value: value)
      values[key] = value
    } catch {
      self.error = text(key: (error as? VaultError) == .Conflict ? .conflict : .unavailable)
    }
  }

  private func face(_ key: String, _ fallback: Face) -> Face {
    Face(rawValue: values[key] ?? UserDefaults.standard.string(forKey: key) ?? "") ?? fallback
  }

  var serifTitle: Bool {
    get { values["serifTitle"].flatMap(Bool.init) ?? UserDefaults.standard.bool(forKey: "serifTitle") }
    set { store("serifTitle", String(newValue)) }
  }
  var serifHeadings: Bool {
    get {
      values["serifHeadings"].flatMap(Bool.init) ?? UserDefaults.standard.bool(forKey: "serifHeadings")
    }
    set { store("serifHeadings", String(newValue)) }
  }
  var title: Face {
    get { face("title", .literata) }
    set { store("title", newValue.rawValue) }
  }
  var interface: Face {
    get { face("interface", .plex) }
    set { store("interface", newValue.rawValue) }
  }
  var reading: Face {
    get { face("reading", .plex) }
    set { store("reading", newValue.rawValue) }
  }
  var code: Face {
    get { face("code", .mono) }
    set { store("code", newValue.rawValue) }
  }
}

struct Heading: View {
  @Environment(Typography.self) private var fonts
  @Environment(\.displayScale) private var scale
  @ScaledMetric(relativeTo: .body) private var bodyPoints: CGFloat = 17
  @State private var width: CGFloat = 0
  let value: AttributedString
  var level: UInt32
  var brand: Bool
  var centered = false
  var singleLine = false

  var write: ((Int, CGFloat) -> Void)?

  init(
    _ value: AttributedString, level: UInt32 = 0, brand: Bool = false, centered: Bool = false,
    singleLine: Bool = false,
    write: ((Int, CGFloat) -> Void)? = nil
  ) {
    self.write = write
    self.centered = centered
    self.singleLine = singleLine
    self.value = value
    self.level = level
    self.brand = brand
  }

  var body: some View {
    let serif = !brand && (level == 0 ? fonts.serifTitle : fonts.serifHeadings)
    let available = width > 0 ? width : Tokens.measure
    let chunks = singleLine ? [value] : Self.words(value)
    let font = Self.fittedFont(
      fonts, serif: serif, scale: scale, bodyPoints: bodyPoints, chunks: chunks, width: width,
      level: level)
    let lines = wrap(chunks, font: font, available: available)
    let heading = Text(lines.text).font(Font(font))
      .lineHeight(serif ? nil : .exact(points: font.pointSize / 9 * (lines.wrapped ? 13 : 11)))
      .fixedSize(horizontal: true, vertical: true)
      .writeOnTap(String(lines.text.characters), write.map { action in
        { hit, y in
          let display = String(lines.text.characters)
          let original = String(value.characters)
          if let offset = NoteAnchor.sourceOffset(
            in: original, start: 0, end: UInt32(original.utf16.count), display: display, hit: hit)
          {
            action(offset, y)
          }
        }
      })
    if singleLine {
      heading
    } else {
      Group {
        if lines.overflow {
          ScrollView(.horizontal) { heading }
        } else {
          heading
        }
      }
      .frame(minWidth: 0, maxWidth: .infinity, alignment: centered ? .center : .leading)
      .onGeometryChange(for: CGFloat.self) {
        $0.size.width
      } action: {
        width = $0
      }
    }
  }

  // Keep the separator with its word, preserving links and emphasis across line breaks.
  static func words(_ value: AttributedString) -> [AttributedString] {
    var start = value.startIndex
    var result: [AttributedString] = []
    for i in value.characters.indices where " .-_".contains(value.characters[i]) {
      let end = value.characters.index(after: i)
      result.append(AttributedString(value[start..<end]))
      start = end
    }
    if start < value.endIndex { result.append(AttributedString(value[start...])) }
    return result
  }

  private static func measure(_ part: AttributedString, _ font: UIFont) -> CGFloat {
    (String(part.characters) as NSString).size(withAttributes: [.font: font]).width
  }

  static func fittedFont(
    _ fonts: Typography, serif: Bool, scale: CGFloat, bodyPoints: CGFloat,
    chunks: [AttributedString], width: CGFloat, level: UInt32 = 0
  ) -> UIFont {
    let base: CGFloat = level == 0 ? 36 : (level == 1 ? 27 : 18)
    let unit = 9 / scale
    let minimum = ceil(max(18, bodyPoints) / unit)
    let scaled = base * bodyPoints / 17
    let name = serif ? fonts.title.postScriptName(bold: true) : "PixeloidSans-Bold"
    let available = width > 0 ? width : Tokens.measure
    var steps = max(minimum, (scaled / unit).rounded())
    while true {
      let points = steps * unit
      let font = UIFont(name: name, size: points) ?? UIFont.boldSystemFont(ofSize: points)
      if steps <= minimum || chunks.allSatisfy({ measure($0, font) <= available }) { return font }
      steps -= 1
    }
  }

  private func wrap(_ chunks: [AttributedString], font: UIFont, available: CGFloat) -> (
    text: AttributedString, wrapped: Bool, overflow: Bool
  ) {
    var result = AttributedString()
    var used: CGFloat = 0
    var wrapped = false
    var overflow = false
    for part in chunks {
      let length = Self.measure(part, font)
      if used > 0 && used + length > available {
        if result.characters.last == " " { result.characters.removeLast() }
        result += AttributedString("\n")
        used = 0
        wrapped = true
      }
      result += part
      used += length
      overflow = overflow || length > available
    }
    return (result, wrapped, overflow)
  }
}

struct Settings: View {
  @Environment(Typography.self) var fonts
  var body: some View {
    List {
      NavigationLink {
        FontSettings()
      } label: {
        HStack {
          Pixel("variables")
          Text(text(key: .fonts)).font(fonts.interface.font())
        }
      }
    }
    .listStyle(.plain)
    .navigationTitle(text(key: .settings)).navigationBarTitleDisplayMode(.inline)
  }
}

private struct FontSettings: View {
  @Environment(Vault.self) var vault
  @Environment(\.colors) var colors
  @Environment(Typography.self) var fonts
  var body: some View {
    @Bindable var fonts = fonts
    ScrollView {
      VStack(alignment: .leading, spacing: Tokens.space4) {
        selector(.title, $fonts.serifTitle)
        selector(.headings, $fonts.serifHeadings)
        if fonts.serifTitle || fonts.serifHeadings {
          row(.serifFont, $fonts.title, choices: Face.serifs)
        }
        row(.interface, $fonts.interface)
        row(.reading, $fonts.reading)
        row(.code, $fonts.code)
        preview
      }.font(fonts.interface.font()).padding(Tokens.space6)
    }.navigationTitle(text(key: .fonts)).navigationBarTitleDisplayMode(.inline)
  }
  @ViewBuilder private func selector(_ key: TextKey, _ binding: Binding<Bool>) -> some View {
    Text(text(key: key)).bold()
    Picker(text(key: key), selection: binding) {
      Text(text(key: .pixel)).tag(false)
      Text(text(key: .serif)).tag(true)
    }.pickerStyle(.segmented)
  }

  private var preview: some View {
    VStack(alignment: .leading, spacing: Tokens.space3) {
      Heading(AttributedString(vault.current?.title ?? text(key: .title)))
      Heading(AttributedString(text(key: .previewHeading)), level: 1)
      Text(text(key: .previewBody)).font(fonts.reading.font())
    }.padding(.top, Tokens.space4)
  }

  func row(_ key: TextKey, _ face: Binding<Face>, choices: [Face] = Face.allCases) -> some View {
    NavigationLink {
      List {
        ForEach(choices, id: \.self) { item in
          Button {
            face.wrappedValue = item
          } label: {
            HStack {
              Text(item.rawValue).font(item.font(key == .serifFont ? 21 : 17)).foregroundStyle(
                .primary)
              Spacer()
              if item == face.wrappedValue {
                Pixel("check", Tokens.iconSm).foregroundStyle(Color(rgba: colors.accent))
              }
            }.frame(minHeight: Tokens.rowIos)
          }.accessibilityAddTraits(item == face.wrappedValue ? .isSelected : [])
            .listRowSeparator(.hidden)
        }
        if key == .serifFont { preview.listRowSeparator(.hidden) }
      }.listStyle(.plain).navigationTitle(text(key: key))
    } label: {
      HStack {
        VStack(alignment: .leading) {
          Text(text(key: key)).foregroundStyle(.secondary)
          Text(face.wrappedValue.rawValue).font(face.wrappedValue.font())
        }
        Spacer()
        Pixel("chevron-right", Tokens.iconSm).foregroundStyle(.secondary)
      }.padding(.vertical, Tokens.space2).contentShape(Rectangle())
    }.buttonStyle(.plain)
  }
}
