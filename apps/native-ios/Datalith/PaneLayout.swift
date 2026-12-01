import CoreGraphics

enum FoldState { case unavailable, closed, partial, flat }
enum PanePosture { case drawer, columns, book, tabletop, flatVertical, flatHorizontal }

/// Rectangles are in the shell's safe-area coordinate space. The reported division
/// includes the system margins for interactive content.
struct PaneLayout {
  let posture: PanePosture
  let content: CGRect
  let sidebar: CGRect
  let band: CGRect

  var wide: Bool { posture != .drawer }

  var presentationPane: CGRect? {
    switch posture {
    case .tabletop, .book, .flatVertical: content
    case .flatHorizontal:
      CGRect(x: content.minX, y: content.minY, width: content.width, height: band.minY - content.minY)
    case .columns, .drawer: nil
    }
  }

  init(size: CGSize, regular: Bool, accessible: Bool, docked: Bool, editing: Bool,
       fold: FoldState, division: CGRect?) {
    let bounds = CGRect(origin: .zero, size: size)
    let regularWidth = accessible ? min(400, size.width * 0.46) : min(320, size.width * 0.85)
    var content = bounds
    var sidebar = CGRect.zero
    var band = CGRect.null
    if fold != .closed, let divider = division, bounds.intersects(divider) {
      let hinge = bounds.intersection(divider)
      if hinge.height > hinge.width {
        posture = fold == .flat ? .flatVertical : .book
        sidebar = CGRect(x: 0, y: 0, width: hinge.minX, height: bounds.height)
        content.origin.x = hinge.maxX
        content.size.width = bounds.width - hinge.maxX
      } else if fold == .flat {
        posture = .flatHorizontal
        band = hinge
        if docked {
          sidebar = CGRect(x: 0, y: 0, width: regularWidth, height: size.height)
          content.origin.x = regularWidth
          content.size.width -= regularWidth
        }
      } else {
        posture = .tabletop
        content.size.height = hinge.minY
        if !editing {
          sidebar = CGRect(x: 0, y: hinge.maxY, width: size.width, height: size.height - hinge.maxY)
        }
      }
      if !docked { sidebar = .zero }
    } else if fold != .closed && regular && size.width >= 700 {
      posture = .columns
      if docked {
        sidebar = CGRect(x: 0, y: 0, width: regularWidth, height: size.height)
        content.origin.x = regularWidth
        content.size.width -= regularWidth
      }
    } else {
      posture = .drawer
      sidebar = CGRect(x: 0, y: 0, width: min(320, size.width * 0.85), height: size.height)
    }
    self.content = content
    self.sidebar = sidebar
    self.band = band
  }
}
