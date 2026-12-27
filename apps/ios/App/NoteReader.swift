import SwiftUI

struct ReadingBlock: View {
  let paragraph: Paragraph
  var edit: ((Int, Int) -> Void)?

  var body: some View {
    HStack(alignment: .top, spacing: Tokens.fib8) {
      if let checked = paragraph.task {
        Rectangle()
          .fill(checked ? Colors.accent : .clear)
          .frame(width: Tokens.checkbox, height: Tokens.checkbox)
          .overlay { Rectangle().strokeBorder(Colors.textMuted, lineWidth: Tokens.checkboxBorder) }
          .overlay {
            if checked { PixelIcon(.check, size: Tokens.iconSm).foregroundStyle(Colors.textOnAccent) }
          }
          .accessibilityLabel(checked ? "Checked" : "Unchecked")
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
    .padding(.vertical, paragraph.task != nil ? Tokens.fib3 : 0)
    .foregroundStyle(muted ? Colors.textMuted : Colors.text)
  }

  private var muted: Bool {
    paragraph.heading > 4 || paragraph.quoteDepth > 0 || paragraph.task == true
  }

  @ViewBuilder private var content: some View {
    if paragraph.rule {
      Colors.border.frame(height: Tokens.borderWidth)
    } else if paragraph.code {
      codeBlock
    } else if !paragraph.table.isEmpty {
      MarkdownTable(rows: paragraph.table)
    } else {
      NoteText(runs: paragraph.runs, style: style, edit: edit)
        .strikethrough(paragraph.task == true)
        .accessibilityAddTraits(paragraph.heading > 0 ? .isHeader : [])
    }
  }

  private var codeBlock: some View {
    let source = paragraph.runs.map(\.value).joined()
    return HStack(alignment: .top, spacing: 0) {
      ScrollView(.horizontal) {
        Text(source.hasSuffix("\n") ? String(source.dropLast()) : source)
          .textStyle(.code)
          .padding(Tokens.fib13)
          .textSelection(.enabled)
      }
      Button { UIPasteboard.general.string = source } label: {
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
  let runs: [Run]
  let style: TypeStyle
  var edit: ((Int, Int) -> Void)?
  @Environment(\.dynamicTypeSize) private var textSize
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    if runs.contains(where: { $0.image != nil }) {
      let parts = parts
      VStack(alignment: .leading, spacing: Tokens.fib8) {
        ForEach(parts.indices, id: \.self) { index in
          let part = parts[index]
          if let run = part.first, let target = run.image {
            NoteImage(target: target, path: run.path, alt: run.value)
          } else {
            text(part)
          }
        }
      }
    } else {
      text(runs[...])
    }
  }

  private var parts: [ArraySlice<Run>] {
    var result: [ArraySlice<Run>] = []
    var start = runs.startIndex
    for i in runs.indices where runs[i].image != nil {
      if start < i { result.append(runs[start..<i]) }
      result.append(runs[i...i])
      start = i + 1
    }
    if start < runs.endIndex { result.append(runs[start...]) }
    return result
  }

  @ViewBuilder private func text(_ slice: ArraySlice<Run>) -> some View {
    let content = slice.reduce(into: AttributedString()) { string, run in
      var part = AttributedString(run.value)
      part.font = (run.code ? .code : style).font(at: textSize, bold: run.strong, italic: run.emphasis)
      if run.code { part.backgroundColor = Colors.codeSurface }
      if let target = run.link {
        let destination = destination(target, path: run.path)
        let missing = destination == nil
        let web = destination?.scheme == "https" || destination?.scheme == "http"
        if web { part += AttributedString("↗") }
        part.link = destination
        let mockBlue = Color(red: 22 / 255, green: 102 / 255, blue: 184 / 255)
        let blue = scheme == .light ? mockBlue : Colors.textLink
        part.foregroundColor = missing ? Colors.textMuted : blue
        part.underlineStyle = .init(pattern: missing ? .dot : .solid)
      }
      string += part
    }
    let body = Text(content).textStyle(style)
    if let edit {
      body.modifier(SourcePosition(runs: slice, edit: edit))
    } else {
      body
    }
  }

  private func destination(_ target: String, path: String?) -> URL? {
    if let url = URL(string: target), ["https", "http"].contains(url.scheme?.lowercased()), url.host != nil {
      return url
    }
    guard let path else { return nil }
    var url = URLComponents()
    url.scheme = "datalith-reader"
    url.path = "/" + path
    return url.url
  }
}

private struct MarkdownTable: View {
  let rows: [[[Run]]]

  var body: some View {
    ScrollView(.horizontal) {
      Grid(alignment: .topLeading, horizontalSpacing: Tokens.fib21, verticalSpacing: 0) {
        ForEach(rows.indices, id: \.self) { row in
          GridRow {
            ForEach(rows[row].indices, id: \.self) { column in
              NoteText(runs: rows[row][column], style: .ui)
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
  let properties: [Property]

  var body: some View {
    Grid(alignment: .leading, horizontalSpacing: Tokens.fib13, verticalSpacing: 0) {
      ForEach(properties.indices, id: \.self) { index in
        let property = properties[index]
        if index > 0 {
          Colors.hairline.frame(height: Tokens.borderWidth).gridCellUnsizedAxes(.horizontal)
        }
        if property.name.isEmpty {
          Text(property.value).foregroundStyle(Colors.danger)
        } else {
          GridRow {
            Text(property.name).foregroundStyle(Colors.textMuted)
              .frame(maxWidth: 130, alignment: .leading)
            values(property).frame(maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading)
          }
        }
      }
    }
    .textStyle(.ui)
    .padding(.vertical, Tokens.fib5)
    .padding(.horizontal, Tokens.fib13)
    .background(Colors.surfaceSunken)
  }

  @ViewBuilder private func values(_ property: Property) -> some View {
    if property.name.lowercased() == "tags" {
      ViewThatFits(in: .horizontal) {
        HStack(spacing: Tokens.fib5) { tags(property) }.fixedSize()
        VStack(alignment: .leading, spacing: Tokens.fib5) { tags(property) }
      }
    } else {
      VStack(alignment: .leading, spacing: Tokens.fib3) {
        ForEach(property.items.indices, id: \.self) { i in
          NoteText(runs: [property.items[i]], style: .ui)
        }
      }
    }
  }

  private func tags(_ property: Property) -> some View {
    ForEach(property.items.indices, id: \.self) { i in
      Text(property.items[i].value)
        .padding(.horizontal, Tokens.fib5).padding(.vertical, Tokens.fib2)
        .background(Colors.hairline)
    }
  }
}
