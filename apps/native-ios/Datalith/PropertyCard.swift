import SwiftUI

final class PropertyAttachment: NSTextAttachment {
  let card: UIView

  @MainActor init(
    block: Block, width: CGFloat, bodySize: CGFloat, unresolved: Set<String>,
    edit: @escaping (Int) -> Void, follow: @escaping (String) -> Void
  ) {
    let pointSize = bodySize * 0.75
    let font = ThemeFonts.ui(.reading).withSize(pointSize)
    let keyFont = font.withTraits(.traitBold)
    let keyWidth = min(
      width * 0.4,
      ceil(
        block.properties.map {
          ($0.key as NSString).size(withAttributes: [.font: keyFont]).width
        }.max() ?? 0))
    let content = VStack(alignment: .leading, spacing: 4) {
      if let error = block.propertyError { Text(error).foregroundStyle(Theme.danger) }
      Grid(alignment: .topLeading, horizontalSpacing: 10, verticalSpacing: 4) {
        ForEach(Array(block.properties.enumerated()), id: \.offset) { _, property in
          GridRow {
            Text(property.key).bold().foregroundStyle(Theme.ink)
              .frame(width: keyWidth, alignment: .leading)
            VStack(alignment: .leading, spacing: 2) {
              ForEach(Array(property.values.enumerated()), id: \.offset) { _, value in
                switch value {
                case .boolean(let checked):
                  TaskCheckbox(checked: checked, size: pointSize)
                    .accessibilityLabel(checked ? "Checked" : "Unchecked").disabled(true)
                case .text(let text): Text(text)
                case .link(let label, let target):
                  Button {
                    follow(target)
                  } label: {
                    Text(label).frame(maxWidth: .infinity, alignment: .leading)
                      .contentShape(Rectangle())
                  }.buttonStyle(.plain)
                    .foregroundStyle(unresolved.contains(target) ? Theme.muted : Color(uiColor: Theme.link))
                    .accessibilityAddTraits(.isLink)
                }
              }
            }.frame(maxWidth: .infinity, alignment: .leading)
          }.contentShape(Rectangle()).onTapGesture { edit(Int(property.sourceOffset)) }
        }
      }
    }
    .font(Font(font)).foregroundStyle(Theme.muted)
    .padding(10).frame(width: width, alignment: .leading)
    .background(
      Color(uiColor: Theme.ui("muted.background", fallback: .secondarySystemFill)),
      in: RoundedRectangle(cornerRadius: 6)
    )
    .contentShape(Rectangle()).onTapGesture { edit(0) }
    card = UIHostingConfiguration { content }.margins(.all, 0).makeContentView()
    super.init(data: nil, ofType: nil)
    let size = card.systemLayoutSizeFitting(
      CGSize(width: width, height: 0),
      withHorizontalFittingPriority: .required, verticalFittingPriority: .fittingSizeLevel)
    bounds = CGRect(x: 0, y: 0, width: width, height: ceil(size.height))
    image = UIGraphicsImageRenderer(size: CGSize(width: 1, height: 1)).image { _ in }
  }

  required init?(coder: NSCoder) { nil }
}
