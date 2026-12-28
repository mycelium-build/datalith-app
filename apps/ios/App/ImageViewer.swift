import SwiftUI

/// Only the dimensions live as long as the folder. The bitmaps are released with their rows.
final class ImageSizes {
  @MainActor private var sizes: [String: CGSize] = [:]
  @MainActor subscript(_ path: String) -> CGSize? {
    get { sizes[path] }
    set { sizes[path] = newValue }
  }
}

extension EnvironmentValues {
  @Entry var imagePreview: Binding<ImagePreview?> = .constant(nil)
  @Entry var imageSizes: ImageSizes?
  @Entry var noteProvider: FolderProvider?
}

struct NoteImage: View {
  let target: String
  let path: String?
  let alt: String
  @Environment(\.noteProvider) private var provider
  @Environment(\.imageSizes) private var imageSizes
  @State private var bitmap: UIImage?
  @State private var failed = false
  var body: some View {
    if let bitmap {
      ZoomableImage(bitmap: bitmap, label: alt.isEmpty ? target : alt)
    } else if failed {
      MissingImage(target: target)
    } else {
      placeholder.task(id: path) {
        let data = await Task.detached { [provider, path] in
          guard let path else { return Data() }
          return (try? provider?.read(path: path)) ?? Data()
        }.value
        guard !Task.isCancelled else { return }
        bitmap = UIImage(data: data)
        if let path, let bitmap { imageSizes?[path] = bitmap.size }
        failed = bitmap == nil
      }
    }
  }

  @ViewBuilder private var placeholder: some View {
    if let path, let size = imageSizes?[path] {
      Color.clear.aspectRatio(size, contentMode: .fit).frame(maxWidth: size.width)
    } else {
      ProgressView()
    }
  }
}

struct MissingImage: View {
  let target: String
  var body: some View {
    HStack(spacing: Tokens.fib13) {
      PixelIcon(.image)
      VStack(alignment: .leading) {
        Text("Image unavailable").textStyle(.uiStrong)
        Text(target).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
      }
    }
    .padding(Tokens.fib13).frame(maxWidth: .infinity, alignment: .leading)
    .background(Colors.surfaceSunken)
  }
}

struct ZoomableImage: View {
  let bitmap: UIImage
  let label: String
  @Environment(\.imagePreview) private var preview

  var body: some View {
    Button { preview.wrappedValue = ImagePreview(bitmap: bitmap, filename: label) } label: {
      Image(uiImage: bitmap).resizable().scaledToFit().frame(maxWidth: bitmap.size.width)
    }
    .buttonStyle(.plain)
    .accessibilityLabel(label)
  }
}

struct ImagePreview {
  let bitmap: UIImage
  let filename: String
}

struct ImageViewport: UIViewRepresentable {
  let preview: ImagePreview
  let close: () -> Void

  func makeUIView(context: Context) -> ImageScrollView {
    ImageScrollView(bitmap: preview.bitmap, filename: preview.filename, close: close)
  }
  func updateUIView(_ view: ImageScrollView, context: Context) {}
}

final class ImageScrollView: UIScrollView, UIScrollViewDelegate {
  private let picture: UIImageView
  private var viewport = CGSize.zero

  private let close: () -> Void
  private lazy var pull = UIPanGestureRecognizer(target: self, action: #selector(pullDown))

  init(bitmap: UIImage, filename: String, close: @escaping () -> Void) {
    self.close = close
    picture = UIImageView(image: bitmap)
    super.init(frame: .zero)
    delegate = self
    backgroundColor = .black
    pull.maximumNumberOfTouches = 1
    addGestureRecognizer(pull)
    contentInsetAdjustmentBehavior = .never
    maximumZoomScale = 8
    bouncesZoom = false
    bounces = false
    showsHorizontalScrollIndicator = false
    showsVerticalScrollIndicator = false
    addSubview(picture)
    let tap = UITapGestureRecognizer(target: self, action: #selector(doubleTap(_:)))
    tap.numberOfTapsRequired = 2
    addGestureRecognizer(tap)
    isAccessibilityElement = true
    accessibilityLabel = filename
    accessibilityTraits = [.image, .adjustable]
    accessibilityIdentifier = "imageViewer"
  }
  required init?(coder: NSCoder) { nil }

  override func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
    guard gesture === pull else { return super.gestureRecognizerShouldBegin(gesture) }
    let velocity = pull.velocity(in: self)
    return zoomScale == minimumZoomScale && velocity.y > abs(velocity.x)
  }

  @objc private func pullDown() {
    let y = max(0, pull.translation(in: self).y)
    if pull.state == .ended && y > 90 { close(); return }
    if pull.state == .changed || pull.state == .began {
      layer.sublayerTransform = CATransform3DMakeTranslation(0, y, 0)
      backgroundColor = UIColor.black.withAlphaComponent(max(0.35, 1 - y / 400))
    } else {
      UIView.animate(withDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.22,
                     delay: 0, options: [.curveEaseOut, .beginFromCurrentState]) {
        self.layer.sublayerTransform = CATransform3DIdentity
        self.backgroundColor = .black
      }
    }
  }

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
  func scrollViewDidZoom(_ scrollView: UIScrollView) {
    pull.isEnabled = zoomScale == minimumZoomScale
    centerPicture()
  }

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
