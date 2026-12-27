import SwiftUI

struct OpenDocument {
  enum Content {
    case note(Reading)
    case text(String)
    case image(UIImage)
  }

  let entry: Entry
  let content: Content
  let headings: [Heading]?
}

extension OpenDocument {
  init(entry: Entry, vault: MobileVault, provider: FolderProvider) throws {
    self.entry = entry
    switch entry.icon {
    case "image":
      guard let image = UIImage(data: try provider.read(path: entry.path)) else {
        throw VaultError.Unavailable
      }
      content = .image(image)
      headings = nil
    case "note":
      let reading = readNote(source: try vault.readText(path: entry.path))
      content = .note(reading)
      headings = reading.paragraphs.enumerated().compactMap { index, paragraph in
        guard paragraph.heading > 0 else { return nil }
        return Heading(id: index, level: paragraph.heading, title: paragraph.runs.map(\.value).joined())
      }
    default:
      content = .text(try vault.readText(path: entry.path))
      headings = nil
    }
  }
}

struct NoteScreen: View {
  let document: OpenDocument
  let layout: PanelLayout
  let initial: ReadingPlace
  let position: ScrollPosition
  let onScroll: (ScrollPosition) -> Void
  let onPlace: (ReadingPlace) -> Void

  var body: some View {
    let top = layout.insets.top + Tokens.fib13
    // Leave room to bring even the last heading to the top.
    let bottom = document.headings?.isEmpty == false
      ? layout.size.height - Tokens.rowIos : layout.insets.bottom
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
          ForEach(reading.paragraphs.indices, id: \.self) { index in
            ParagraphText(paragraph: reading.paragraphs[index])
              .onGeometryChange(for: CGFloat?.self) { proxy in
                let frame = proxy.frame(in: .scrollView)
                guard frame.minY <= top, frame.maxY + Tokens.fib13 > top else { return nil }
                // Lazy stacks estimate earlier rows. Restore the visible paragraph at its own anchor.
                let travel = layout.fullHeight - top - frame.height
                return travel > 0 ? frame.minY / travel : 0
              } action: { anchor in
                if let anchor { onPlace(.paragraph(index, anchor: anchor)) }
              }
          }
        case .text(let source):
          Text(source).textStyle(.body)
        case .image(let image):
          Image(uiImage: image).resizable().scaledToFit()
        }
      }
      .scrollTargetLayout()
      .foregroundStyle(Colors.text)
      .frame(maxWidth: Tokens.measure, alignment: .leading)
      .padding(.horizontal, Tokens.marginIos)
      .padding(.bottom, Tokens.fib13 + bottom)
    }
    .scrollPosition(Binding(get: { position }, set: onScroll), anchor: .top)
    .onAppear {
      if initial != .offset(0) { onScroll(initial.position) }
    }
    .onScrollGeometryChange(for: CGFloat.self) { geometry in
      max(0, geometry.contentOffset.y + geometry.contentInsets.top)
    } action: { _, offset in
      if offset == 0 || position.viewID(type: Int.self) == nil { onPlace(.offset(offset)) }
    }
    .onScrollGeometryChange(for: CGFloat.self) { $0.containerSize.width } action: { _, _ in
      if position.isPositionedByUser, let id = position.viewID(type: Int.self) {
        var anchored = position
        anchored.scrollTo(id: id, anchor: .top)
        onScroll(anchored)
      }
    }
    .contentMargins(.top, top, for: .scrollContent)
    .contentMargins(.top, layout.insets.top, for: .scrollIndicators)
    .contentMargins(.bottom, layout.insets.bottom, for: .scrollIndicators)
  }
}

private struct ParagraphText: View {
  let paragraph: Paragraph
  @Environment(\.dynamicTypeSize) private var textSize

  var body: some View {
    Text(text)
      .accessibilityAddTraits(paragraph.heading > 0 ? .isHeader : [])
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
