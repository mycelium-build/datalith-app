import SwiftUI

extension GraphTint {
  var uiColor: UIColor {
    UIColor(red: CGFloat(red), green: CGFloat(green), blue: CGFloat(blue), alpha: CGFloat(alpha))
  }
}

/// A Base's graph as the core runs it (architecture §2.1): the session, its model, and the frame
/// the display link pulled last. The core places nodes, labels and the camera; this draws them.
@MainActor
final class GraphScene {
  let session: GraphSession
  let model: GraphModel
  private(set) var frame: GraphFrame
  /// Whether `frame` asked for the next one.
  var active: Bool { frame.active }
  private var labelsMeasured: CGFloat = -1

  init(session: GraphSession) {
    self.session = session
    model = session.model()
    frame = session.frame(dt: 0)
  }

  func pull(dt: TimeInterval) {
    frame = session.frame(dt: Float(min(dt, 0.25)))
  }

  func resize(_ size: CGSize) {
    session.setViewport(width: Float(size.width), height: Float(size.height))
    pull(dt: 0)
  }

  /// The labels' sizes in the interface font: again when the text size changes.
  func measureLabels(_ font: UIFont) {
    guard labelsMeasured != font.pointSize else { return }
    labelsMeasured = font.pointSize
    let widths = model.nodes.map {
      Float(ceil(($0.label as NSString).size(withAttributes: [.font: font]).width))
    }
    session.setLabelSizes(widths: widths, height: Float(ceil(font.lineHeight)))
  }

  func center(_ index: Int) -> CGPoint {
    CGPoint(x: CGFloat(frame.centers[2 * index]), y: CGFloat(frame.centers[2 * index + 1]))
  }

  func radius(_ index: Int) -> CGFloat { CGFloat(frame.radii[index]) }

  /// A finger-sized target around a node.
  func hitFrame(_ index: Int) -> CGRect {
    guard 2 * index + 1 < frame.centers.count else { return .zero }
    let c = center(index)
    let reach = max(22, radius(index))
    return CGRect(x: c.x - reach, y: c.y - reach, width: 2 * reach, height: 2 * reach)
  }

  var selected: Int? { frame.selected.map(Int.init) }

  func draw(in context: CGContext, traits: UITraitCollection) {
    let count = model.nodes.count
    guard frame.radii.count == count else { return }
    let dimmed = frame.dimmed
    var role = [UInt8](repeating: 0, count: model.edges.count)
    for i in frame.outgoing { role[Int(i)] = 1 }
    for i in frame.incoming { role[Int(i)] = 2 }
    for i in frame.both { role[Int(i)] = 3 }
    let lines = (0..<4).map { _ in CGMutablePath() }
    let arrows = (0..<4).map { _ in CGMutablePath() }
    for (i, edge) in model.edges.enumerated() {
      let start = center(Int(edge.source))
      let end = center(Int(edge.target))
      let group = Int(role[i])
      lines[group].move(to: start)
      lines[group].addLine(to: end)
      if model.arrows {
        let angle = atan2(end.y - start.y, end.x - start.x)
        let transform = CGAffineTransform(translationX: end.x, y: end.y).rotated(by: angle)
          .translatedBy(x: -radius(Int(edge.target)), y: 0)
        let length = min(10, max(3, 6 * CGFloat(frame.zoom)))
        arrows[group].move(to: .zero, transform: transform)
        arrows[group].addLine(to: CGPoint(x: -length, y: length * 0.55), transform: transform)
        arrows[group].addLine(to: CGPoint(x: -length, y: -length * 0.55), transform: transform)
        arrows[group].closeSubpath()
      }
    }
    let zoom = CGFloat(frame.zoom)
    for (i, style) in [model.edge, model.outgoing, model.incoming, model.both].enumerated() {
      guard !lines[i].isEmpty else { continue }
      let fallback = i == 0 ? UIColor(Theme.border).withAlphaComponent(0.65) : Theme.info
      let color = style.color?.uiColor ?? fallback.resolvedColor(with: traits)
      context.setAlpha(frame.selected != nil && i == 0 ? 0.16 : 1)
      context.setLineWidth(max(0.35, CGFloat(style.width) * zoom))
      context.setStrokeColor(color.cgColor)
      context.addPath(lines[i])
      context.strokePath()
      if model.arrows {
        context.setFillColor(color.cgColor)
        context.addPath(arrows[i])
        context.fillPath()
      }
    }
    let hover = Theme.info.resolvedColor(with: traits)
    let primary = Theme.primary.resolvedColor(with: traits)
    let muted = UIColor(Theme.muted).resolvedColor(with: traits)
    for (i, node) in model.nodes.enumerated() {
      let active = selected == i
      let color = active ? (node.pressedColor?.uiColor ?? hover)
        : (node.color?.uiColor ?? (node.orphan ? muted : primary))
      let border = (active ? node.pressedBorder : node.border)?.uiColor ?? color
      let width = CGFloat(active ? node.pressedBorderWidth : node.borderWidth)
      let r = radius(i)
      let c = center(i)
      let circle = CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r)
      context.setAlpha(!dimmed.isEmpty && dimmed[i] ? 0.16 : 1)
      context.setFillColor(color.cgColor)
      context.fillEllipse(in: circle)
      if width > 0 {
        context.setStrokeColor(border.cgColor)
        context.setLineWidth(max(0.35, width * zoom))
        context.strokeEllipse(in: circle)
      }
    }
    let attributes: [NSAttributedString.Key: Any] = [
      .font: ThemeFonts.ui(.interface, .caption1, traits: traits),
      .foregroundColor: UIColor(Theme.ink),
    ]
    for label in frame.labels {
      let i = Int(label.node)
      context.setAlpha(!dimmed.isEmpty && dimmed[i] ? 0.16 : 1)
      (model.nodes[i].label as NSString).draw(
        at: CGPoint(x: CGFloat(label.x), y: CGFloat(label.y)), withAttributes: attributes)
    }
  }
}
