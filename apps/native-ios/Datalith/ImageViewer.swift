import SwiftUI

struct ImageViewer: View {
  let path: String
  /// The core's words when the bytes are no image.
  let unavailable: String
  @State private var bitmap: UIImage?
  @State private var failed = false

  var body: some View {
    Group {
      if let bitmap { ImageViewport(bitmap: bitmap, filename: (path as NSString).lastPathComponent) }
      else if failed { Text(unavailable).foregroundStyle(Theme.muted) }
      else { ProgressView() }
    }.frame(maxWidth: .infinity, maxHeight: .infinity)
      .task {
        bitmap = await Pictures.image(path)
        failed = bitmap == nil
      }
  }
}

private struct ImageViewport: UIViewRepresentable {
  let bitmap: UIImage
  let filename: String

  func makeUIView(context: Context) -> ImageScrollView {
    ImageScrollView(bitmap: bitmap, filename: filename)
  }
  func updateUIView(_ view: ImageScrollView, context: Context) {}
}

final class ImageScrollView: UIScrollView, UIScrollViewDelegate {
  private let picture: UIImageView
  private var viewport = CGSize.zero

  init(bitmap: UIImage, filename: String) {
    picture = UIImageView(image: bitmap)
    super.init(frame: .zero)
    delegate = self
    contentInsetAdjustmentBehavior = .never
    maximumZoomScale = 8
    bouncesZoom = false
    bounces = false
    showsHorizontalScrollIndicator = false
    showsVerticalScrollIndicator = false
    addSubview(picture)
    let tap = UITapGestureRecognizer(target: self, action: #selector(doubleTap(_:))) // parity-allow: image-double-tap-zoom
    tap.numberOfTapsRequired = 2
    addGestureRecognizer(tap)
    isAccessibilityElement = true
    accessibilityLabel = filename
    accessibilityTraits = [.image, .adjustable]
    accessibilityIdentifier = "imageViewer"
  }
  required init?(coder: NSCoder) { nil }

  override func layoutSubviews() {
    super.layoutSubviews()
    // The native toolbar can resize the viewport during a pan on Duo. Keep
    // the zoomed canvas stable and recompute its fitted size on return to 1×.
    guard zoomScale == minimumZoomScale, viewport != bounds.size,
      bounds.width > 0, bounds.height > 0,
      let size = picture.image?.size, size.width > 0, size.height > 0 else { return }
    viewport = bounds.size
    let fit = min(bounds.width / size.width, bounds.height / size.height)
    picture.frame = CGRect(origin: .zero, size: CGSize(width: size.width * fit, height: size.height * fit))
    contentSize = picture.frame.size
    centerPicture()
    contentOffset = CGPoint(x: -contentInset.left, y: -contentInset.top)
  }

  func viewForZooming(in scrollView: UIScrollView) -> UIView? { picture }
  func scrollViewDidZoom(_ scrollView: UIScrollView) { centerPicture() }

  private func centerPicture() {
    let x = max(0, (bounds.width - picture.frame.width) / 2)
    let y = max(0, (bounds.height - picture.frame.height) / 2)
    contentInset = UIEdgeInsets(top: y, left: x, bottom: y, right: x)
    accessibilityValue = Double(zoomScale).formatted(.percent.precision(.fractionLength(0)))
  }

  @objc private func doubleTap(_ tap: UITapGestureRecognizer) {
    guard zoomScale <= 1 else { setZoomScale(1, animated: true); return }
    let point = tap.location(in: picture)
    let size = CGSize(width: bounds.width / 2.5, height: bounds.height / 2.5)
    zoom(to: CGRect(x: point.x - size.width / 2, y: point.y - size.height / 2,
                    width: size.width, height: size.height), animated: true)
  }

  override func accessibilityIncrement() { setZoomScale(min(zoomScale * 2, 8), animated: true) }
  override func accessibilityDecrement() { setZoomScale(max(zoomScale / 2, 1), animated: true) }
}
