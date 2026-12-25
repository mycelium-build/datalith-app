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
              LabeledContent(property.name, value: property.value)
            }
          }
          ForEach(Array(reading.paragraphs.enumerated()), id: \.offset) { _, paragraph in
            Text(paragraph.text).font(paragraph.font)
          }
        }
        .padding()
      }
    }
    .overlay {
      if failed {
        ContentUnavailableView("This Note Could Not Be Opened", systemImage: "doc")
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

extension Paragraph {
  fileprivate var text: AttributedString {
    runs.reduce(into: AttributedString(prefix)) { text, run in
      var part = AttributedString(run.value)
      var intent: InlinePresentationIntent = []
      if run.strong { intent.insert(.stronglyEmphasized) }
      if run.emphasis { intent.insert(.emphasized) }
      if run.code { intent.insert(.code) }
      part.inlinePresentationIntent = intent
      text += part
    }
  }

  fileprivate var font: Font {
    switch heading {
    case 0: .body
    case 1: .title.bold()
    case 2: .title2.bold()
    default: .headline
    }
  }
}
