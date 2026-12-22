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

  func font(_ points: CGFloat = 17, bold: Bool = false, style: Font.TextStyle = .body) -> Font {
    let base = self == .news ? "Newsreader16pt" : rawValue.replacingOccurrences(of: " ", with: "")
    let suffix = bold ? "-Bold" : (self == .plex ? "" : "-Regular")
    return .custom(base + suffix, size: points, relativeTo: style)
  }
}

@Observable final class Typography {
  private static func face(_ key: String, _ fallback: Face) -> Face {
    Face(rawValue: UserDefaults.standard.string(forKey: key) ?? "") ?? fallback
  }
  var serif = UserDefaults.standard.bool(forKey: "serif") {
    didSet { UserDefaults.standard.set(serif, forKey: "serif") }
  }
  var title = face("title", .literata) { didSet { store(title, "title") } }
  var interface = face("interface", .plex) { didSet { store(interface, "interface") } }
  var reading = face("reading", .plex) { didSet { store(reading, "reading") } }
  var code = face("code", .mono) { didSet { store(code, "code") } }
  private func store(_ face: Face, _ key: String) {
    UserDefaults.standard.set(face.rawValue, forKey: key)
  }

  var bodyPoints: CGFloat = 17

  func heading(_ level: UInt32 = 0, brand: Bool = false) -> Font {
    let gain = max(0, bodyPoints - 17)
    // The font is relative to body. Compensate for that scaling after snapping to the pixel grid.
    let scale = bodyPoints / 17
    if serif && !brand {
      let base: CGFloat = level == 0 ? 34 : (level == 1 ? 26 : 17)
      return title.font(max(bodyPoints, base + gain) / scale, bold: true)
    }
    let base: CGFloat = level == 0 ? 36 : (level == 1 ? 27 : 18)
    let points = max(base + min(27, (gain / 9).rounded() * 9), ceil(bodyPoints / 9) * 9)
    return .custom("PixeloidSans-Bold", size: points / scale, relativeTo: .body)
  }
}

struct Settings: View {
  @Environment(Typography.self) var fonts
  @Environment(\.dismiss) var dismiss
  var body: some View {
    NavigationStack {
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
      .toolbar {
        Button {
          dismiss()
        } label: {
          Pixel("close")
        }.accessibilityLabel(text(key: .close))
      }
    }
  }
}

private struct FontSettings: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  var body: some View {
    @Bindable var fonts = fonts
    ScrollView {
      VStack(alignment: .leading, spacing: Tokens.space4) {
        Text(text(key: .headings)).bold()
        Picker(text(key: .headings), selection: $fonts.serif) {
          Text(text(key: .pixel)).tag(false)
          Text(text(key: .serif)).tag(true)
        }.pickerStyle(.segmented)
        if fonts.serif { row(.serifFont, $fonts.title, choices: Face.serifs) }
        row(.interface, $fonts.interface)
        row(.reading, $fonts.reading)
        row(.code, $fonts.code)
        preview
      }.font(fonts.interface.font()).padding(Tokens.space6)
    }.navigationTitle(text(key: .fonts)).navigationBarTitleDisplayMode(.inline)
  }
  private var preview: some View {
    VStack(alignment: .leading, spacing: Tokens.space3) {
      Text(vault.current?.title ?? vault.name).font(fonts.heading())
      Text(text(key: .previewHeading)).font(fonts.heading(1))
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
              if item == face.wrappedValue { Pixel("check", Tokens.iconSm).foregroundStyle(.tint) }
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
