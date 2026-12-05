import ImageIO
import SwiftUI

// The registry of DocumentBody (architecture §12.7): what the content area shows for each body the
// core describes. A new body fails this build until it is shown here.

/// What the content area needs from the shell around it: the image loader, where each visit was
/// left, a todo list's keyboard requests, a Base's covers, the graph's canvas and the image viewer.
struct DocumentFrame {
  let loadImage: (String) async -> UIImage?
  /// Where `visit` was last left on screen, or where the core restores it.
  let position: (UInt64) -> ViewPosition?
  /// Where `visit` is left now, once scrolling settles: the core keeps it for ← → and relaunch.
  let report: (UInt64, ViewPosition) -> Void
  /// Where on screen two taps in reading landed, so the editor they open keeps that line there.
  let anchor: (CGFloat) -> Void
  /// Where the last two taps in reading landed, for the editor they opened.
  let anchorY: CGFloat?
  /// ⌘F and ⌘N on a todo list, and whether one of its fields has the keyboard.
  let todoFocus: TodoFocus
  /// A pan of the shell moved the finger off the row it started on: the tap is not one.
  let touchMoved: () -> Bool
  /// A card's cover.
  let cover: (String) async -> UIImage?
  /// A Base's graph view, by its session's number (`App.graph()`).
  let graph: (UInt64) -> AnyView
  let image: () -> AnyView
}

/// The content area across visits and modes, never empty while something was shown: the previous
/// content stays until the next is read (`DocumentBody.loading`), and a note's reader stays mounted,
/// hidden, under its editor, so switching between reading and editing rebuilds nothing.
struct DocumentStage: View {
  let view: DocumentView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void
  /// The last content shown that was not `loading`.
  @State private var held: DocumentView?
  /// The last reader shown, kept under the editor of the same visit.
  @State private var reading: DocumentView?

  var body: some View {
    let shown = view.body.isLoading ? held ?? view : view
    let editing = shown.body.isEditingNote
    let reader: DocumentView? =
      if case .noteReading = shown.body { shown }
      else if editing, let reading, reading.visit == shown.visit { reading }
      else { nil }
    ZStack {
      if let reader {
        DocumentHost(view: reader, frame: frame, dispatch: dispatch).id(reader.visit)
          .opacity(editing ? 0 : 1).disabled(editing).accessibilityHidden(editing)
      }
      if reader == nil || editing {
        DocumentHost(view: shown, frame: frame, dispatch: dispatch).id(shown.visit)
      }
    }
    .onChange(of: view, initial: true) { _, view in
      if !view.body.isLoading { held = view }
      if case .noteReading = view.body { reading = view }
      if let reading, reading.visit != view.visit, !view.body.isLoading { self.reading = nil }
    }
  }
}

extension DocumentBody {
  /// The core is reading the content in.
  var isLoading: Bool {
    if case .loading = self { return true }
    return false
  }

  /// A note's text in the editor.
  var isEditingNote: Bool {
    if case .noteEditing = self { return true }
    return false
  }
}

/// The content of the file the core shows, or its empty state.
struct DocumentHost: View {
  let view: DocumentView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void

  var body: some View {
    let content = ScreenContent.document(view, frame)
    switch view.body {
    case .empty:
      ScreenHost(screen: .empty, content: content, dispatch: dispatch)
    case .loading:
      // Read in a moment: nothing, rather than a flash of a spinner.
      Color.clear
    case .noteReading:
      ScreenHost(screen: .noteReading, content: content, dispatch: dispatch)
    case .noteEditing:
      ScreenHost(screen: .noteEditing, content: content, dispatch: dispatch)
    case .todo:
      ScreenHost(screen: .todo, content: content, dispatch: dispatch)
    case .base(let base):
      ScreenHost(screen: base.screen, content: content, dispatch: dispatch)
    case .baseDefinition:
      ScreenHost(screen: .baseDefinition, content: content, dispatch: dispatch)
    case .image:
      ScreenHost(screen: .image, content: content, dispatch: dispatch)
    case .unavailable(let text):
      Text(text).themeFont(.headings, .footnote, size: 13).foregroundStyle(Theme.muted)
        .multilineTextAlignment(.center).padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
  }
}

/// The keyboard requests of a todo list (⌘F, ⌘N) and whether one of its fields is typed in.
@Observable @MainActor
final class TodoFocus {
  var search = 0
  var add = 0
  var typing = false
}

/// A todo list (§11, decision 8): the progress, the "Search tasks…" field, the chips of the active
/// filters, the tasks, and the add field under the list in a writable vault. Everything the user
/// can trigger goes to the core; the fields' text stays here as typed.
struct TodoScreen: View {
  let view: DocumentView
  let todo: TodoView
  let frame: DocumentFrame
  let dispatch: (Action) -> Void
  @State private var query = ""
  @State private var top: UInt32?
  /// Where the visit was left has been restored (or there was nothing to restore).
  @State private var restored = false
  @FocusState private var searching: Bool
  @Environment(\.dynamicTypeSize) private var size
  @ScaledMetric private var checkboxSize: CGFloat = 17

  var body: some View {
    GeometryReader { geometry in
      VStack(alignment: .leading, spacing: 0) {
        let fraction = CGFloat(todo.done) / CGFloat(max(1, todo.total))
        Theme.border.frame(height: 6).overlay(alignment: .leading) {
          Color(uiColor: Theme.success).frame(width: geometry.size.width * fraction)
        }.accessibilityElement().accessibilityLabel(todo.progress)
        if let error = todo.error {
          Text(error).padding(8).frame(maxWidth: .infinity, alignment: .leading)
            .foregroundStyle(Color(uiColor: Theme.primaryForeground))
            .background(Color(uiColor: Theme.warning))
        }
        searchField
        if !todo.chips.isEmpty { chips }
        ScrollViewReader { proxy in
        ScrollView {
          LazyVStack(alignment: .leading, spacing: 0) {
            if let empty = todo.empty {
              VStack(spacing: 8) {
                Pixel(IconId.inbox.assetName, points: 32)
                Text(empty).multilineTextAlignment(.center)
              }.foregroundStyle(Theme.muted).padding().frame(maxWidth: .infinity)
            }
            ForEach(todo.rows, id: \.id) { row in
              VStack(alignment: .leading, spacing: 0) {
                task(row, width: geometry.size.width)
                Theme.border.opacity(0.3).frame(height: 1)
              }
            }
          }
          .scrollTargetLayout()
        }
        .scrollPosition(id: $top, anchor: .top)
        .onScrollPhaseChange { _, phase in
          guard phase == .idle, let top else { return }
          frame.report(view.visit, ViewPosition(encoded: Self.encode(top)))
        }
        // Where the visit was left, once its row is laid out: after a relaunch the rows and the
        // core's position can come after the list appears.
        .onAppear { restore(proxy) }
        .onChange(of: todo.rows.count) { restore(proxy) }
        .onChange(of: frame.position(view.visit)?.encoded) { restore(proxy) }
        .scrollDismissesKeyboard(.immediately)
        }
        if todo.canAdd {
          AddTodoField(placeholder: todo.labels.add, focus: frame.todoFocus) { text in
            dispatch(.todoAdded(text: text))
          }
          .frame(height: max(44, ThemeFonts.ui(.interface).lineHeight + 14))
          .padding(.horizontal, 12).padding(.bottom, 4)
        }
      }
    }
    .onAppear { query = todo.query }
    .onChange(of: frame.todoFocus.search) { searching = true }
    .onChange(of: searching) { frame.todoFocus.typing = searching }
  }

  /// Scrolls to where the visit was left, once, as soon as that task is in the list.
  private func restore(_ proxy: ScrollViewProxy) {
    guard !restored, let position = frame.position(view.visit) else { return }
    guard let id = Self.decode(position) else {
      restored = true
      return
    }
    guard todo.rows.contains(where: { $0.id == id }) else { return }
    restored = true
    top = id
    DispatchQueue.main.async { proxy.scrollTo(id, anchor: .top) }
  }

  /// This shell's encoding of where a todo list is left: the task at the top.
  static func encode(_ id: UInt32) -> String { "todo:\(id)" }

  static func decode(_ position: ViewPosition) -> UInt32? {
    position.encoded.hasPrefix("todo:") ? UInt32(position.encoded.dropFirst(5)) : nil
  }

  private var searchField: some View {
    HStack(spacing: 8) {
      Pixel(IconId.search.assetName).foregroundStyle(Theme.muted)
      TextField(todo.labels.search, text: $query).focused($searching)
        .autocorrectionDisabled().textInputAutocapitalization(.never)
        .accessibilityIdentifier("todo.search")
        .onChange(of: query) { dispatch(.todoQueryChanged(query: query)) }
      if !query.isEmpty {
        Button {
          query = String()
        } label: {
          Pixel(IconId.close.assetName).foregroundStyle(Theme.muted)
            .frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityLabel(todo.labels.clearSearch)
      }
    }
    .padding(.horizontal, 12).frame(minHeight: 44)
  }

  private var chips: some View {
    ScrollView(.horizontal) {
      HStack {
        ForEach(todo.chips, id: \.key) { chip in
          Button {
            dispatch(.todoChipCleared(key: chip.key))
          } label: {
            HStack(spacing: 4) {
              Text(chip.label)
              Pixel(IconId.close.assetName)
            }.padding(.horizontal, 8).padding(.vertical, 4)
              .background(Theme.accent.opacity(0.15), in: RoundedRectangle(cornerRadius: 4))
              .frame(minHeight: 44)
          }.buttonStyle(.plain).accessibilityLabel(chip.clearLabel)
            .accessibilityIdentifier("todo.chip." + chip.key)
        }
      }.padding(.horizontal, 12)
    }.scrollIndicators(.hidden)
  }

  private func tint(_ rgb: UInt32?) -> Color {
    guard let rgb else { return Theme.muted }
    return Color(
      red: Double(rgb >> 16) / 255, green: Double((rgb >> 8) & 255) / 255,
      blue: Double(rgb & 255) / 255)
  }

  private func pill(_ text: String, priority: Color? = nil) -> some View {
    let color = priority ?? Theme.muted
    return Text(text).themeFont(.interface, .caption1).fontWeight(priority == nil ? .regular : .bold)
      .foregroundStyle(color)
      .fixedSize(horizontal: false, vertical: true)
      .padding(.horizontal, 6).padding(.vertical, 3)
      .background(color.opacity(priority == nil ? 0.1 : 0.15), in: RoundedRectangle(cornerRadius: 4))
  }

  private func task(_ row: TodoRow, width: CGFloat) -> some View {
    let wide = width >= 480 && !size.isAccessibilitySize
    let indent = min(CGFloat(row.depth) * 20, max(0, width - 260))
    let layout =
      wide
      ? AnyLayout(HStackLayout(alignment: .top))
      : AnyLayout(VStackLayout(alignment: .leading, spacing: 0))
    let open = {
      if !frame.touchMoved() { dispatch(.todoOpened(id: row.id)) }
    }
    return HStack(alignment: .top, spacing: 0) {
      if row.hasChildren {
        Button {
          guard !frame.touchMoved() else { return }
          dispatch(.todoCollapsed(id: row.id))
        } label: {
          Pixel((row.collapsed ? IconId.chevronRight : IconId.chevronDown).assetName)
            .frame(width: 44, height: 44).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityLabel(todo.labels.subtasks)
          .accessibilityValue(row.collapsed ? todo.labels.collapsed : todo.labels.expanded)
      } else {
        Color.clear.frame(width: 44, height: 1).accessibilityHidden(true)
      }
      Button {
        guard !frame.touchMoved() else { return }
        dispatch(.todoToggled(id: row.id))
      } label: {
        TaskCheckbox(checked: row.done, size: checkboxSize)
          .frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
      }.buttonStyle(.plain).disabled(!todo.canToggle)
        .accessibilityLabel(row.done ? todo.labels.incomplete : todo.labels.complete)
        .accessibilityValue(row.description).accessibilityIdentifier("todo.check.\(row.id)")
      layout {
        Button(action: open) {
          let heading =
            size.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 3))
            : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 6))
          heading {
            if let p = row.priority {
              pill("(\(p))", priority: row.done ? Theme.muted : tint(row.tint))
            }
            Text(row.description).foregroundStyle(row.done ? Theme.muted : Theme.ink)
              .strikethrough(row.done)
              .fixedSize(horizontal: false, vertical: true)
          }.frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).contentShape(Rectangle())
        }.buttonStyle(.plain).pointerHighlight().accessibilityIdentifier("todo.row.\(row.id)")
        if row.date != nil || !row.tags.isEmpty {
          TodoWrap {
            if let date = row.date {
              Text(date).themeFont(.interface, .caption1).foregroundStyle(Theme.muted)
                .onTapGesture(perform: open)
            }
            ForEach(row.tags, id: \.self) { tag in
              Button {
                guard !frame.touchMoved() else { return }
                dispatch(.todoTagTapped(tag: tag))
              } label: {
                pill(tag).frame(minHeight: 44).contentShape(Rectangle())
              }.buttonStyle(.plain)
            }
          }.frame(maxWidth: wide ? 180 : .infinity, alignment: wide ? .trailing : .leading)
        }
      }
    }.padding(.leading, 6 + indent).padding(.trailing, 12)
      .padding(.vertical, 3).multilineTextAlignment(.leading)
      .background {
        Color.clear.contentShape(Rectangle()).onTapGesture(perform: open)
          .accessibilityHidden(true)
      }
  }
}

/// The add field: Return adds the task and keeps the keyboard for the next one; ⌘N focuses it.
private struct AddTodoField: UIViewRepresentable {
  let placeholder: String
  let focus: TodoFocus
  let submit: (String) -> Void
  final class Coordinator: NSObject, UITextFieldDelegate {
    var owner: AddTodoField
    var request: Int
    init(_ owner: AddTodoField) {
      self.owner = owner
      request = owner.focus.add
    }
    func textFieldShouldReturn(_ field: UITextField) -> Bool {
      if let text = field.text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
        owner.submit(text)
        field.text = nil
      }
      return false
    }
    func textFieldDidBeginEditing(_ textField: UITextField) { owner.focus.typing = true }
    func textFieldDidEndEditing(_ textField: UITextField) { owner.focus.typing = false }
  }
  func makeCoordinator() -> Coordinator { Coordinator(self) }
  func makeUIView(context: Context) -> UITextField {
    let field = UITextField()
    field.borderStyle = .roundedRect
    field.accessibilityIdentifier = "todo.add"
    field.adjustsFontForContentSizeCategory = true
    field.returnKeyType = .next
    field.delegate = context.coordinator
    return field
  }
  func updateUIView(_ field: UITextField, context: Context) {
    field.placeholder = placeholder
    field.font = ThemeFonts.ui(.interface, traits: field.traitCollection)
    field.backgroundColor = UIColor(Theme.mutedSurface)
    field.textColor = UIColor(Theme.ink)
    context.coordinator.owner = self
    if context.coordinator.request != focus.add {
      context.coordinator.request = focus.add
      field.becomeFirstResponder()
    }
  }
}

/// Images of the open vault, their bytes through the core's data plane (`App.fileBytes`).
enum Pictures {
  /// The bytes of `path`, read off the main thread.
  @MainActor static func bytes(_ path: String) async -> Data? {
    let app = Core.shared.app
    return await Task.detached { app.fileBytes(path: path) }.value
  }

  @MainActor static func image(_ path: String) async -> UIImage? {
    guard let bytes = await bytes(path) else { return nil }
    return await Task.detached { UIImage(data: bytes) }.value
  }

  /// At most `side` pixels on its longer side: the reader's images (1400), a card's cover (720).
  @MainActor static func thumbnail(_ path: String, side: Int) async -> UIImage? {
    guard let bytes = await bytes(path) else { return nil }
    return await Task.detached {
      guard let source = CGImageSourceCreateWithData(bytes as CFData, nil) else { return nil }
      let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: side,
      ]
      return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map {
        UIImage(cgImage: $0)
      }
    }.value
  }
}
