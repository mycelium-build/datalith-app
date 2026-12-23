import SwiftUI

struct Reader: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Environment(\.dynamicTypeSize) private var typeSize
  let reading: Reading
  @Binding var visible: String
  init(source: String, visible: Binding<String>) {
    reading = readNote(source: source)
    self._visible = visible
  }

  var body: some View {
    LazyVStack(alignment: .leading, spacing: Tokens.space4) {
      if !reading.properties.isEmpty {
        VStack(spacing: 0) {
          ForEach(reading.properties, id: \.name) { property in
            let layout =
              typeSize.isAccessibilitySize
              ? AnyLayout(VStackLayout(alignment: .leading))
              : AnyLayout(HStackLayout(alignment: .firstTextBaseline))
            layout {
              Text(property.name).foregroundStyle(.secondary)
              if !typeSize.isAccessibilitySize { Spacer() }
              Text(property.value).multilineTextAlignment(
                typeSize.isAccessibilitySize ? .leading : .trailing)
            }.frame(maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading)
          }
        }.padding(.horizontal, Tokens.space4).font(fonts.interface.font(15)).background(
          Color(rgba: colors.surfaceSunken))
      }
      ForEach(Array(reading.paragraphs.enumerated()), id: \.offset) { index, paragraph in
        Group {
          if paragraph.heading > 0 {
            Heading(formatted(paragraph), level: paragraph.heading)
          } else {
            Text(formatted(paragraph)).font(fonts.reading.font()).lineSpacing(Tokens.space1)
          }
        }
        .onScrollVisibilityChange { shown in
          if shown, let value = paragraph.runs.first?.value { visible = value }
        }
        .textSelection(.enabled)
        .padding(paragraph.code ? Tokens.space3 : 0)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(paragraph.code ? Color(rgba: colors.surfaceSunken) : .clear)
        .id(UInt64(index))
      }
    }
    .scrollTargetLayout()
    .tint(Color(rgba: colors.textLink))
    .environment(
      \.openURL,
      OpenURLAction { url in
        if url.scheme == "https" || url.scheme == "http" { return .systemAction }
        guard url.scheme == "vault" else { return .discarded }
        vault.follow(
          String(url.absoluteString.dropFirst("vault:".count)).removingPercentEncoding ?? "")
        return .handled
      })
  }

  private func formatted(_ paragraph: Paragraph) -> AttributedString {
    var result = AttributedString(paragraph.prefix)
    for run in paragraph.runs {
      var part = AttributedString(run.value)
      if run.strong { part.inlinePresentationIntent = .stronglyEmphasized }
      if run.emphasis { part.inlinePresentationIntent = .emphasized }
      if run.code {
        part.font = fonts.code.font(15)
        part.backgroundColor = Color(rgba: colors.surfaceSunken)
      }
      if let link = run.link {
        part.link = URL(
          string: link.hasPrefix("https://") || link.hasPrefix("http://") ? link : "vault:" + link)
        part.underlineStyle = .single
      }
      result.append(part)
    }
    return result
  }
}
