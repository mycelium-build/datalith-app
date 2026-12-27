import SwiftUI

struct OpenDocument {
  enum Content {
    case note(Reading)
    case text(String)
    case image(UIImage)
  }

  let entry: Entry
  let content: Content

  init(entry: Entry, vault: MobileVault, provider: FolderProvider) throws {
    self.entry = entry
    switch entry.icon {
    case "image":
      guard let image = UIImage(data: try provider.read(path: entry.path)) else {
        throw VaultError.Unavailable
      }
      content = .image(image)
    case "note":
      content = .note(readNote(source: try vault.readText(path: entry.path)))
    default:
      content = .text(try vault.readText(path: entry.path))
    }
  }
}

struct NoteScreen: View {
  let document: OpenDocument

  var body: some View {
    ScrollView {
      LazyVStack(alignment: .leading, spacing: Tokens.fib13) {
        Text(document.entry.title).textStyle(.noteTitle)
        switch document.content {
        case .note(let reading):
          if !reading.properties.isEmpty {
            VStack(spacing: 0) {
              ForEach(Array(reading.properties.enumerated()), id: \.offset) { _, property in
                LabeledContent {
                  Text(property.value)
                } label: {
                  Text(property.name).foregroundStyle(Colors.textMuted)
                }
                .frame(minHeight: Tokens.rowIos)
              }
            }
            .textStyle(.ui)
            .padding(.horizontal, Tokens.fib13)
            .background(Colors.surfaceSunken)
          }
          ForEach(Array(reading.paragraphs.enumerated()), id: \.offset) { _, paragraph in
            ParagraphText(paragraph: paragraph)
          }
        case .text(let source):
          Text(source).textStyle(.body)
        case .image(let image):
          Image(uiImage: image).resizable().scaledToFit()
        }
      }
      .foregroundStyle(Colors.text)
      .frame(maxWidth: Tokens.measure, alignment: .leading)
      .padding(.horizontal, Tokens.marginIos)
      .padding(.vertical, Tokens.fib13)
    }
  }
}

private struct ParagraphText: View {
  let paragraph: Paragraph
  @Environment(\.dynamicTypeSize) private var textSize

  var body: some View {
    Text(text)
      .textStyle(style)
      .foregroundStyle(paragraph.heading > 4 ? Colors.textMuted : Colors.text)
  }

  private var text: AttributedString {
    paragraph.runs.reduce(into: AttributedString(paragraph.prefix)) { text, run in
      var part = AttributedString(run.value)
      part.font = (run.code ? .code : style).font(
        at: textSize, bold: run.strong, italic: run.emphasis)
      text += part
    }
  }

  private var style: TypeStyle {
    switch paragraph.heading {
    case 0: paragraph.code ? .code : .body
    case 1: .h1
    case 2: .h2
    case 3: .h3
    default: .h4
    }
  }
}
