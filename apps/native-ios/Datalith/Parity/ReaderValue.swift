import SwiftUI

// The registry of ReaderValue (architecture §12.7): how each kind of property value is drawn in
// the properties card of a note in reading. A new kind fails this build until it is drawn here.

/// The front matter as the desktop shows it, inside the reader's text: a tinted band, bold keys in
/// a left column and muted values beside them; the key goes above its values when the column is
/// too narrow (the largest text sizes). One tap on a link value follows it; two taps on any
/// property edit at its line, in a writable vault.
final class PropertiesAttachment: NSTextAttachment {
  let card: UIView

  @MainActor init(
    reader: ReaderView, width: CGFloat, font: UIFont, codeFont: UIFont, stacked: Bool,
    dispatch: @escaping (Action) -> Void
  ) {
    let content = PropertiesCard(
      reader: reader, font: font, keyFont: font.withTraits(.traitBold), codeFont: codeFont,
      width: width, stacked: stacked, dispatch: dispatch)
    card = UIHostingConfiguration { content }.margins(.all, 0).makeContentView()
    card.accessibilityIdentifier = "reader.properties"
    super.init(data: nil, ofType: nil)
    let size = card.systemLayoutSizeFitting(
      CGSize(width: width, height: 0),
      withHorizontalFittingPriority: .required, verticalFittingPriority: .fittingSizeLevel)
    bounds = CGRect(x: 0, y: 0, width: width, height: ceil(size.height))
    image = UIGraphicsImageRenderer(size: CGSize(width: 1, height: 1)).image { _ in }
  }

  required init?(coder: NSCoder) { nil }
}

private struct PropertiesCard: View {
  let reader: ReaderView
  let font: UIFont
  let keyFont: UIFont
  /// The front matter as written, when it cannot be read.
  let codeFont: UIFont
  let width: CGFloat
  /// The accessibility text sizes: each key sits above its values.
  let stacked: Bool
  let dispatch: (Action) -> Void

  /// The keys' column, or none: each key then sits above its values.
  private var keyWidth: CGFloat? {
    guard !stacked else { return nil }
    let widest = reader.properties.map {
      ($0.key as NSString).size(withAttributes: [.font: keyFont]).width
    }.max() ?? 0
    let column = min(width * 0.4, ceil(widest))
    return width - column < 160 ? nil : column
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 6) {
      if let error = reader.propertiesError {
        Text(error).foregroundStyle(Theme.danger).fixedSize(horizontal: false, vertical: true)
      }
      if let source = reader.propertiesSource {
        // The front matter as written: code, as the old Android app drew it.
        ScrollView(.horizontal, showsIndicators: false) {
          Text(source).font(Font(codeFont)).foregroundStyle(Theme.ink)
            .fixedSize(horizontal: true, vertical: true)
            .padding(8)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.mutedSurface, in: RoundedRectangle(cornerRadius: 4))
        .accessibilityIdentifier("reader.properties.source")
      }
      ForEach(Array(reader.properties.enumerated()), id: \.offset) { index, property in
        if let keyWidth {
          HStack(alignment: .firstTextBaseline, spacing: 10) {
            key(index, property).frame(width: keyWidth, alignment: .leading)
            values(index, property)
          }
        } else {
          VStack(alignment: .leading, spacing: 2) {
            key(index, property)
            values(index, property)
          }
        }
      }
    }
    .font(Font(font)).foregroundStyle(Theme.muted)
    .padding(10).frame(width: width, alignment: .leading)
    .background(Theme.mutedSurface, in: RoundedRectangle(cornerRadius: 6))
  }

  /// Two taps edit at the property's line, when the vault is writable.
  private func edits(_ index: Int, _ value: Int?) -> some Gesture {
    TapGesture(count: 2).onEnded {
      dispatch(.propertyTapped(property: UInt32(index), value: value.map(UInt32.init), count: 2))
    }
  }

  private func key(_ index: Int, _ property: ReaderProperty) -> some View {
    Text(property.key).font(Font(keyFont)).foregroundStyle(Theme.ink)
      .fixedSize(horizontal: false, vertical: true)
      .gesture(edits(index, nil), isEnabled: reader.editAction != nil)
  }

  private func values(_ index: Int, _ property: ReaderProperty) -> some View {
    VStack(alignment: .leading, spacing: 2) {
      ForEach(Array(property.values.enumerated()), id: \.offset) { at, value in
        switch value {
        case .text(let text):
          Text(text).fixedSize(horizontal: false, vertical: true)
            .gesture(edits(index, at), isEnabled: reader.editAction != nil)
        case .boolean(let checked):
          // A checkbox that cannot be changed in reading, as on the desktop.
          TaskCheckbox(checked: checked, size: font.pointSize)
            .accessibilityAddTraits(.isToggle)
            .accessibilityValue(String(checked ? 1 : 0))
            .gesture(edits(index, at), isEnabled: reader.editAction != nil)
        case .link(let label):
          Text(label).foregroundStyle(Color(uiColor: Theme.link)).underline()
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
            .gesture(edits(index, at), isEnabled: reader.editAction != nil)
            // Declared after the two taps: one tap waits for them to fail.
            .onTapGesture {
              dispatch(.propertyTapped(property: UInt32(index), value: UInt32(at), count: 1))
            }
            .accessibilityAddTraits(.isLink)
            .accessibilityAction {
              dispatch(.propertyTapped(property: UInt32(index), value: UInt32(at), count: 1))
            }
        }
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }
}
