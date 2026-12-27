import SwiftUI

/// Shows one note, parsed by the core.
struct NoteScreen: View {
  let vault: MobileVault
  let path: String
  let title: String
  let inICloud: Bool

  @State private var reading: Reading?
  @State private var failed = false

  var body: some View {
    ScrollView {
      if let reading {
        LazyVStack(alignment: .leading, spacing: 12) {
          // Its own stack: both lists number their rows from 0, and a lazy stack drops repeats.
          VStack {
            ForEach(Array(reading.properties.enumerated()), id: \.offset) { _, property in
              LabeledContent {
                Text(property.value).foregroundStyle(Colors.text)
              } label: {
                Text(property.name).foregroundStyle(Colors.textMuted)
              }
            }
          }
          ForEach(Array(reading.paragraphs.enumerated()), id: \.offset) { _, paragraph in
            ParagraphText(paragraph: paragraph)
          }
        }
        .padding()
        .textStyle(.body)
      }
    }
    .background(Colors.surface)
    .overlay {
      if failed {
        ContentUnavailableView {
          Label {
            Text("This Note Could Not Be Opened").textStyle(.uiSection).foregroundStyle(Colors.text)
          } icon: {
            PixelIcon(.file, size: Tokens.iconLg).foregroundStyle(Colors.textMuted)
          }
        }
      } else if reading == nil {
        if inICloud { ProgressView("Loading from iCloud…") } else { ProgressView() }
      }
    }
    .navigationTitle(title)
    .navigationBarTitleDisplayMode(.inline)
    .task { await load() }
  }

  private func load() async {
    do {
      reading = try await Task.detached { [vault, path] in
        readNote(source: try vault.readText(path: path))
      }.value
    } catch {
      failed = true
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
