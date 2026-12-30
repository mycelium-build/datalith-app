import SwiftUI

// A new width or another tab row must not redraw the text. Its closures only depend on the document.
struct ReadingBlock: View, @MainActor Equatable {
  static func == (old: Self, new: Self) -> Bool { old.document == new.document && old.index == new.index }

  @Environment(\.readingMarks) private var marks
  @Environment(\.fileCommands) private var commands
  let document: UUID
  let index: Int
  let paragraph: ReadingRow
  /// The first footnote has a line above it.
  var ruled = false
  var edit: ((Int, Int) -> Void)?
  let toggle: (UInt32) -> Void
  let follow: (Footnote) -> Void

  var body: some View {
    if ruled {
      VStack(alignment: .leading, spacing: Tokens.fib13) { rule; row }
    } else {
      row
    }
  }

  private var rule: some View { Colors.border.frame(height: Tokens.borderWidth) }

  private var row: some View {
    HStack(alignment: .top, spacing: Tokens.fib8) {
      if let box = paragraph.checkbox {
        Button { toggle(box.offset) } label: {
          CheckMark(checked: box.checked)
            .padding(Tokens.fib8).contentShape(Rectangle())
        }
        .buttonStyle(TouchStyle())
        .padding(-Tokens.fib8)
      } else if !paragraph.prefix.isEmpty {
        Text(paragraph.prefix.trimmingCharacters(in: .whitespaces)).textStyle(.body)
      }
      content
    }
    .padding(.leading, CGFloat(max(0, Int(paragraph.listDepth) - 1)) * Tokens.fib21)
    .padding(.leading, CGFloat(paragraph.quoteDepth) * Tokens.fib13)
    .overlay(alignment: .leading) {
      if paragraph.quoteDepth > 0 { Colors.border.frame(width: Tokens.fib3) }
    }
    .padding(.vertical, paragraph.checkbox?.checked != nil ? Tokens.fib3 : 0)
    .foregroundStyle(muted ? Colors.textMuted : Colors.text)
  }

  private var muted: Bool {
    paragraph.heading > 4 || paragraph.quoteDepth > 0 || paragraph.checkbox?.checked == true
  }

  @ViewBuilder private var content: some View {
    switch paragraph.block.content {
    case .rule:
      rule
    case .code(_, let value):
      codeBlock(value)
    case .table(let headers, let rows):
      MarkdownTable(rows: [headers] + rows, follow: follow)
    default:
      NoteText(runs: paragraph.runs, style: style, edit: edit, follow: follow)
        .strikethrough(paragraph.checkbox?.checked == true)
        .accessibilityAddTraits(paragraph.heading > 0 ? .isHeader : [])
    }
  }

  private func codeBlock(_ source: String) -> some View {
    return HStack(alignment: .top, spacing: 0) {
      ScrollView(.horizontal) {
        Text(marks.text(source.hasSuffix("\n") ? String(source.dropLast()) : source))
          .textStyle(.code)
          .padding(Tokens.fib13)
          .textSelection(.enabled)
      }
      Button { commands?.perform(.copyCode(source)) } label: {
        PixelIcon(.copy).frame(width: Tokens.rowIos, height: Tokens.rowIos)
      }
      .buttonStyle(.plain)
      .accessibilityLabel("Copy Code")
    }
    .background(Colors.codeSurface)
  }

  private var style: TypeStyle {
    switch paragraph.heading {
    case 0: .body
    case 1: .h1
    case 2: .h2
    case 3: .h3
    default: .h4
    }
  }
}

struct NoteText: View {
  @Environment(\.readingMarks) private var marks
  let runs: [NoteSpan]
  var row = 0
  var column = 0
  let style: TypeStyle
  var edit: ((Int, Int) -> Void)?
  var follow: ((Footnote) -> Void)?
  @Environment(\.dynamicTypeSize) private var textSize
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    if runs.contains(where: { $0.media != nil }) {
      let parts = parts
      VStack(alignment: .leading, spacing: Tokens.fib8) {
        ForEach(parts.indices, id: \.self) { index in
          let part = parts[index]
          if let run = part.first, let media = run.media {
            if case .loading = media {
              ProgressView()
            } else {
              NoteImage(target: run.target ?? run.value, source: media, alt: run.value)
                .id(media)
            }
          } else {
            text(part)
          }
        }
      }
    } else {
      text(runs[...])
    }
  }

  private var parts: [ArraySlice<NoteSpan>] {
    var result: [ArraySlice<NoteSpan>] = []
    var start = runs.startIndex
    for i in runs.indices where runs[i].media != nil {
      if start < i { result.append(runs[start..<i]) }
      result.append(runs[i...i])
      start = i + 1
    }
    if start < runs.endIndex { result.append(runs[start...]) }
    return result
  }

  @ViewBuilder private func text(_ slice: ArraySlice<NoteSpan>) -> some View {
    let content = slice.reduce(into: AttributedString()) { string, run in
      var part = AttributedString(run.value)
      part.font = (run.styles.contains(.code) ? .code : style).font(at: textSize, bold: run.styles.contains(.strong), italic: run.styles.contains(.emphasis))
      if run.styles.contains(.code) { part.backgroundColor = Colors.codeSurface }
      if let link = run.link {
        let destination = link.url(target: run.target)
        let missing = destination == nil
        if run.showsLinkArrow { part += AttributedString("↗") }
        part.link = destination
        part.foregroundColor = missing ? Colors.textMuted : linkColor
        part.underlineStyle = .init(pattern: missing ? .dot : .solid)
      }
      if run.footnote != nil { part.foregroundColor = linkColor }
      string += part
    }
    let offset = runs[..<slice.startIndex].visibleText.utf16.count
    let body = Text(marks.marked(content, row: row, column: column, offset: offset)).textStyle(style)
    body.modifier(SourcePosition(runs: slice, edit: edit, follow: follow))
  }

  private var linkColor: Color {
    let mockBlue = Color(red: 22 / 255, green: 102 / 255, blue: 184 / 255)
    let standard = Preferences.shared.light?.variant.family == "Datalith"
    return scheme == .light && standard ? mockBlue : Colors.textLink
  }

}

private struct MarkdownTable: View {
  let rows: [[[NoteSpan]]]
  let follow: (Footnote) -> Void

  var body: some View {
    ScrollView(.horizontal) {
      Grid(alignment: .topLeading, horizontalSpacing: Tokens.fib21, verticalSpacing: 0) {
        ForEach(rows.indices, id: \.self) { row in
          GridRow {
            ForEach(rows[row].indices, id: \.self) { column in
              NoteText(runs: rows[row][column], row: row, column: column, style: .ui, follow: follow)
                .foregroundStyle(row == 0 ? Colors.textMuted : Colors.text)
                .padding(.vertical, Tokens.fib8)
                .accessibilityAddTraits(row == 0 ? .isHeader : [])
            }
          }
          Colors.hairline.frame(height: Tokens.borderWidth).gridCellUnsizedAxes(.horizontal)
        }
      }
    }
  }
}

struct PropertyCard: View {
  @Environment(\.readingMarks) private var marks
  let properties: [NoteProperty]

  var body: some View {
    Grid(alignment: .leading, horizontalSpacing: Tokens.fib13, verticalSpacing: 0) {
      ForEach(properties.indices, id: \.self) { index in
        let property = properties[index]
        if index > 0 {
          Colors.hairline.frame(height: Tokens.borderWidth).gridCellUnsizedAxes(.horizontal)
        }
        GridRow {
          Text(marks.text(property.name, row: index, column: -1)).foregroundStyle(Colors.textMuted)
            .frame(maxWidth: 130, alignment: .leading)
          values(property, row: index).frame(maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading)
        }
      }
    }
    .textStyle(.ui)
    .padding(.vertical, Tokens.fib5)
    .padding(.horizontal, Tokens.fib13)
    .background(Colors.surfaceSunken)
  }

  @ViewBuilder private func values(_ property: NoteProperty, row: Int) -> some View {
    if property.name.lowercased() == "tags" {
      TagRows {
        ForEach(property.values.indices, id: \.self) { i in
          value(property.values[i], row: row, column: i)
            .padding(.horizontal, Tokens.fib8).padding(.vertical, Tokens.fib2)
            .background(Colors.hairline)
        }
      }
      .padding(.vertical, Tokens.fib8)
    } else {
      VStack(alignment: .leading, spacing: Tokens.fib3) {
        ForEach(property.values.indices, id: \.self) { i in
          value(property.values[i], row: row, column: i)
        }
      }
    }
  }

  @ViewBuilder private func value(_ item: NoteValue, row: Int, column: Int) -> some View {
    let label = Text(marks.text(item.displayText, row: row, column: column))
    if case .link(_, let destination) = item {
      if let url = destination.url(target: nil) {
        label.underline().foregroundStyle(Colors.textSelected)
          .modifier(ReadingLink(destination: destination, url: url, label: item.displayText))
      } else {
        label.underline(pattern: .dot).foregroundStyle(Colors.textMuted)
          .modifier(ReadingLink(destination: destination, url: nil, label: item.displayText))
      }
    } else {
      label
    }
  }
}

private struct TagRows: Layout {
  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    arrange(subviews, width: proposal.width ?? .infinity)
  }

  func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
    _ = arrange(subviews, width: bounds.width, origin: bounds.origin)
  }

  private func arrange(_ tags: Subviews, width: CGFloat, origin: CGPoint? = nil) -> CGSize {
    var size = CGSize.zero
    var x: CGFloat = 0
    var y: CGFloat = 0
    let proposal = ProposedViewSize(width: width.isFinite ? width : nil, height: nil)
    for tag in tags {
      let tagSize = tag.sizeThatFits(proposal)
      if x > 0 && x + tagSize.width > width {
        x = 0
        y = size.height + Tokens.fib8
      }
      if let origin {
        tag.place(at: CGPoint(x: origin.x + x, y: origin.y + y), anchor: .topLeading, proposal: proposal)
      }
      size.width = max(size.width, x + tagSize.width)
      size.height = max(size.height, y + tagSize.height)
      x += tagSize.width + Tokens.fib8
    }
    return size
  }
}

struct CheckMark: View {
  let checked: Bool
  var size = Tokens.checkbox
  @Environment(\.accessibilityReduceMotion) private var reduced
  var body: some View {
    Rectangle()
      .fill(checked ? Colors.accent : .clear)
      .frame(width: size, height: size)
      .overlay { Rectangle().strokeBorder(Colors.textMuted, lineWidth: Tokens.checkboxBorder) }
      .overlay {
        PixelIcon(.check, size: Tokens.iconSm).foregroundStyle(Colors.textOnAccent)
          .mask(alignment: .leading) { Rectangle().scaleEffect(x: checked ? 1 : 0, anchor: .leading) }
      }
      .animation(reduced ? nil : Feedback.quick, value: checked)
      .accessibilityLabel(checked ? "Checked" : "Unchecked")
  }
}
