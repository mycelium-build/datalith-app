import AVFoundation
import PencilKit
import PhotosUI
import SwiftUI
import VisionKit

enum AttachmentKind: String, Identifiable {
  case drawing, scan, camera, photo
  var id: String { rawValue }
}

struct AttachmentMenu: View {
  let choose: (AttachmentKind) -> Void

  var body: some View {
    Menu {
      Button("Drawing", systemImage: "pencil.tip") { choose(.drawing) }
      if VNDocumentCameraViewController.isSupported {
        Button("Scan", systemImage: "doc.viewfinder") { choose(.scan) }
      }
      if UIImagePickerController.isSourceTypeAvailable(.camera) {
        Button("Camera", systemImage: "camera") { choose(.camera) }
      }
      Button("Photo", systemImage: "photo") { choose(.photo) }
    } label: {
      PixelIcon(.paperclip)
        .frame(maxWidth: .infinity, minHeight: Tokens.rowIos)
        .contentShape(Rectangle())
    }
    .accessibilityLabel("Attach")
  }
}

struct AttachmentPicker: ViewModifier {
  @Binding var kind: AttachmentKind?
  let draft: NoteDraft
  let controls: EditorControls
  @State private var selection: PhotosPickerItem?
  @State private var error: String?
  @State private var saving = false
  @State private var sheet: AttachmentKind?
  @State private var photos = false

  func body(content: Content) -> some View {
    content
      .disabled(saving)
      .overlay { if saving { ProgressView() } }
      .onChange(of: kind) { _, choice in
        if let choice { present(choice) }
      }
      .photosPicker(isPresented: $photos, selection: $selection, matching: .images)
      .onChange(of: photos) { _, visible in
        if !visible { kind = nil }
      }
      .onChange(of: selection) { _, item in
        guard let item else { return }
        selection = nil
        add {
          guard let data = try await item.loadTransferable(type: Data.self),
            let image = UIImage(data: data) else { throw VaultError.Unavailable }
          if data.starts(with: [0x89, 0x50, 0x4e, 0x47]) { return [("Photo.png", data)] }
          return [("Photo.jpg", try jpeg(image))]
        }
      }
      .fullScreenCover(item: $sheet, onDismiss: { kind = nil; controls.focus() }) { choice in
        switch choice {
        case .drawing:
          DrawingSheet { data in
            sheet = nil
            add { [("Drawing.png", data)] }
          }
        case .scan, .camera:
          Capture(scan: choice == .scan) { result in
            sheet = nil
            guard let result else { return }
            add {
              let name = choice == .scan ? "Scan.jpg" : "Photo.jpg"
              return try result.get().map { (name, try jpeg($0)) }
            }
          }
          .ignoresSafeArea()
        case .photo:
          EmptyView()
        }
      }
      .alert("Couldn’t Attach Image", isPresented: Binding(
        get: { error != nil }, set: { if !$0 { error = nil } }
      )) {} message: { Text(error ?? "") }
  }

  private func present(_ choice: AttachmentKind) {
    switch choice {
    case .photo: photos = true
    case .drawing: sheet = choice
    case .camera, .scan:
      Task {
        if await AVCaptureDevice.requestAccess(for: .video) { sheet = choice }
        else {
          error = "Allow camera access in Settings to take a photo or scan a document."
          kind = nil
        }
      }
    }
  }

  private func jpeg(_ image: UIImage) throws -> Data {
    guard let bytes = image.jpegData(compressionQuality: 0.9) else { throw VaultError.Unavailable }
    return bytes
  }

  private func add(_ load: @escaping () async throws -> [(String, Data)]) {
    saving = true
    Task {
      var links: [String] = []
      do {
        for (name, data) in try await load() {
          links.append(try await draft.attach(name, data: data))
        }
      } catch {
        self.error = (error as? VaultError ?? .Unavailable).message
      }
      saving = false
      if !links.isEmpty { controls.insert(links.joined(separator: "\n")) }
      controls.focus()
    }
  }
}

private struct DrawingSheet: View {
  let insert: (Data) -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var canvas = PKCanvasView()
  @State private var empty = true

  var body: some View {
    NavigationStack {
      DrawingCanvas(canvas: canvas, empty: $empty)
        .navigationTitle("Drawing")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
          ToolbarItem(placement: .cancellationAction) {
            Button { dismiss() } label: { PixelIcon(.close) }.accessibilityLabel("Close")
          }
          ToolbarItem(placement: .confirmationAction) {
            Button(action: save) { PixelIcon(.check) }
              .accessibilityLabel("Insert Drawing")
              .disabled(empty)
          }
        }
    }
    .preferredColorScheme(.light)
  }

  private func save() {
    let drawing = canvas.drawing
    let bounds = drawing.bounds.insetBy(dx: -16, dy: -16)
    guard !bounds.isEmpty, !bounds.isInfinite else { return }
    UITraitCollection(userInterfaceStyle: .light).performAsCurrent {
      let rendered = drawing.image(from: bounds, scale: 2)
      let format = UIGraphicsImageRendererFormat()
      format.scale = 2
      format.opaque = true
      let image = UIGraphicsImageRenderer(size: bounds.size, format: format).image { context in
        let rect = CGRect(origin: .zero, size: bounds.size)
        UIColor.white.setFill()
        context.fill(rect)
        rendered.draw(in: rect)
      }
      if let data = image.pngData() { insert(data) }
    }
  }
}

private struct DrawingCanvas: UIViewRepresentable {
  let canvas: PKCanvasView
  @Binding var empty: Bool

  func makeCoordinator() -> Coordinator { Coordinator(empty: $empty) }

  func makeUIView(context: Context) -> PKCanvasView {
    canvas.drawingPolicy = .anyInput
    canvas.delegate = context.coordinator
    let palette = context.coordinator.palette
    palette.addObserver(canvas)
    palette.setVisible(true, forFirstResponder: canvas)
    DispatchQueue.main.async { canvas.becomeFirstResponder() }
    return canvas
  }

  func updateUIView(_ uiView: PKCanvasView, context: Context) {}

  static func dismantleUIView(_ uiView: PKCanvasView, coordinator: Coordinator) {
    coordinator.palette.setVisible(false, forFirstResponder: uiView)
    coordinator.palette.removeObserver(uiView)
  }

  final class Coordinator: NSObject, PKCanvasViewDelegate {
    let palette = PKToolPicker()
    @Binding var empty: Bool
    init(empty: Binding<Bool>) { _empty = empty }

    func canvasViewDrawingDidChange(_ canvasView: PKCanvasView) {
      empty = canvasView.drawing.strokes.isEmpty
    }
  }
}

private struct Capture: UIViewControllerRepresentable {
  let scan: Bool
  let finish: (Result<[UIImage], Error>?) -> Void

  func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

  func makeUIViewController(context: Context) -> UIViewController {
    if scan {
      let controller = VNDocumentCameraViewController()
      controller.delegate = context.coordinator
      return controller
    }
    let controller = UIImagePickerController()
    controller.sourceType = .camera
    controller.delegate = context.coordinator
    return controller
  }
  func updateUIViewController(_ controller: UIViewController, context: Context) {}

  final class Coordinator: NSObject, UINavigationControllerDelegate, UIImagePickerControllerDelegate,
    VNDocumentCameraViewControllerDelegate {
    let parent: Capture
    init(parent: Capture) { self.parent = parent }

    func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { parent.finish(nil) }
    func imagePickerController(_ picker: UIImagePickerController,
      didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
      guard let image = info[.originalImage] as? UIImage else {
        parent.finish(.failure(VaultError.Unavailable))
        return
      }
      parent.finish(.success([image]))
    }

    func documentCameraViewControllerDidCancel(_ controller: VNDocumentCameraViewController) { parent.finish(nil) }
    func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFailWithError error: Error) {
      parent.finish(.failure(error))
    }
    func documentCameraViewController(_ controller: VNDocumentCameraViewController,
      didFinishWith scan: VNDocumentCameraScan) {
      parent.finish(.success((0..<scan.pageCount).map { scan.imageOfPage(at: $0) }))
    }
  }
}
