import SwiftUI

struct OpenNotes: View {
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  let tabs: NoteTabs
  let layout: PanelLayout
  let select: (Int, CGRect) -> Void
  let close: (Int) -> Void
  let add: () -> Void

  var body: some View {
    let column = GridItem(.flexible(), spacing: Tokens.fib13)
    ScrollView {
      LazyVGrid(columns: [column, column], spacing: Tokens.fib13) {
        ForEach(tabs.tabs.enumerated(), id: \.element.id) { index, tab in
          card(tab.document, index: index)
            .modifier(SwipeTab { remove(index) })
        }
      }
      .padding(.horizontal, Tokens.fib13)
      .padding(.top, Tokens.fib34)
    }
    .safeAreaBar(edge: .bottom, alignment: .trailing, spacing: Tokens.fib8) {
      Button(action: add) { PixelIcon(.plus) }
        .buttonStyle(RoundControl(.floating, prominent: true))
        .accessibilityLabel("New Tab")
        .frame(maxWidth: .infinity, alignment: .trailing)
        .padding(.top, Tokens.marginIos)
        .padding(.bottom, layout.phone ? 0 : Tokens.marginIos)
        .padding(.trailing, layout.column && !layout.split ? Tokens.fib13 + Tokens.fib2 : Tokens.marginIos)
        .ignoresSafeArea(.container, edges: .trailing)
    }
    .presentationBackground(Colors.surface)
    .presentationDragIndicator(.visible)
  }

  private func remove(_ index: Int) {
    withAnimation(reduceMotion ? nil : .snappy(duration: 0.24)) { close(index) }
  }

  private func card(_ document: OpenDocument?, index: Int) -> some View {
    let active = index == tabs.selected
    let title = document?.entry.displayTitle ?? "Empty Tab"
    return Rectangle()
      .fill(Colors.surfaceSidebar)
      .aspectRatio(1, contentMode: .fit)
      .overlay {
        GeometryReader { proxy in
          Button { select(index, proxy.frame(in: .global)) } label: {
            VStack(alignment: .leading, spacing: Tokens.fib8) {
              HStack(spacing: Tokens.fib8) {
                PixelIcon(document.map { Icon(rawValue: $0.entry.icon) ?? .file } ?? .plus)
                Text(title).textStyle(.uiStrong).lineLimit(1)
              }
              .foregroundStyle(Colors.text)
              .padding(.trailing, Tokens.iconLg)
              if let document { preview(document) }
            }
            .padding(Tokens.fib13)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .contentShape(Rectangle())
          }
          .buttonStyle(TouchStyle(card: true))
          .accessibilityLabel(title)
          .accessibilityAddTraits(active ? .isSelected : [])
        }
      }
      .overlay(alignment: .topTrailing) {
        Button { remove(index) } label: {
          PixelIcon(.close, size: Tokens.iconSm)
            .foregroundStyle(Colors.textMuted)
            .frame(width: Tokens.rowIos, height: Tokens.rowIos)
            .contentShape(Rectangle())
        }
        .buttonStyle(TouchStyle())
        .accessibilityLabel("Close \(title)")
      }
      .overlay {
        Rectangle().strokeBorder(
          active ? Colors.accent : Colors.border, lineWidth: active ? Tokens.focusWidth : Tokens.borderWidth)
          .allowsHitTesting(false)
      }
  }

  @ViewBuilder private func preview(_ document: OpenDocument) -> some View {
    switch document.content {
    case .downloading: ProgressView()
    case .image(let image):
      if let image { Image(uiImage: image).resizable().scaledToFit() }
    case .text(let source):
      if document.entry.icon == "todo" {
        let list = tasks(source: source, filter: .all, priority: "", sort: .fileOrder, reverse: false, query: "")
        excerpt(list.rows.prefix(8).map(\.description).joined(separator: "\n"))
      } else {
        let names = source.split(whereSeparator: \.isNewline).compactMap { line in
          line.firstMatch(of: /^\s*(?:-\s*)?name:\s*(.+)$/).map {
            String($0.1).trimmingCharacters(in: CharacterSet(charactersIn: "\"' "))
          }
        }
        excerpt(names.prefix(8).joined(separator: "\n"))
      }
    case .note(let reading):
      excerpt(reading.paragraphs.lazy.map(\.previewText).filter { !$0.isEmpty }.prefix(8).joined(separator: "\n"))
    }
  }

  private func excerpt(_ text: String) -> some View {
    Text(text)
      .textStyle(.caption)
      .multilineTextAlignment(.leading)
      .foregroundStyle(Colors.textMuted)
  }
}

private struct SwipeTab: ViewModifier {
  let close: () -> Void
  @Environment(\.accessibilityReduceMotion) private var reduced
  @State private var width: CGFloat = 1
  @State private var translation: CGFloat = 0
  @State private var start: CGFloat = 0

  func body(content: Content) -> some View {
    Motion(animatableData: translation) { x in
      content
        .disabled(x != 0)
        .opacity(max(0, 1 - abs(x) / width))
        .offset(x: x)
        .gesture(HorizontalPan { swipe($0, from: x) })
    }
      .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = max(1, $0) }
      .zIndex(translation == 0 ? 0 : 1)
      .transition(.asymmetric(insertion: .identity, removal: .opacity.combined(
        with: .offset(x: reduced || translation == 0 ? 0 : (translation < 0 ? -width : width)))))
  }

  private func swipe(_ pan: UIPanGestureRecognizer, from displayed: CGFloat) {
    if pan.state == .began { start = displayed }
    let x = start + pan.translation(in: nil).x
    let velocity = pan.velocity(in: nil).x
    let crossed = abs(translation) > width / 3
    switch pan.state {
    case .began, .changed:
      if crossed != (abs(x) > width / 3) { Feedback.tick() }
      translation = x
    case .ended where abs(x) > width / 3 || (abs(velocity) > 800 && velocity * x > 0):
      if !crossed { Feedback.tick() }
      close()
    default:
      let speed = abs(x) > 1 ? -velocity / x : 0
      let spring = Spring(duration: 0.24, bounce: 0.12)
      withAnimation(reduced ? nil : .interpolatingSpring(spring, initialVelocity: speed)) { translation = 0 }
    }
  }
}

struct EmptyTab: View {
  var body: some View {
    DatalithLogo(empty: true)
      .opacity(0.24)
      .accessibilityLabel("Empty Tab")
  }
}

struct DatalithLogo: View {
  var empty = false
  private static let rows: [Substring] = {
    guard let url = Bundle.main.url(forResource: "datalith", withExtension: "txt"),
      let logo = try? String(contentsOf: url, encoding: .utf8)
    else { return [] }
    return logo.split(separator: "\n")
  }()

  var body: some View {
    Canvas { context, size in
      let shades: [Character: Double] = ["M": 0.65, "1": 0.25, "2": 0.4, "I": 1, "0": 0.45]
      let colors: [Character: Color] = [
        "M": Colors.accent, "1": Color(red: 0.53, green: 0.72, blue: 0.9),
        "2": Color(red: 0.75, green: 0.85, blue: 0.94), "I": .white, "0": Color(red: 0.9, green: 0.94, blue: 1)
      ]
      let pixel = size.width / CGFloat(Self.rows.count)
      for (y, row) in Self.rows.enumerated() {
        for (x, cell) in row.enumerated() {
          guard let shade = shades[cell] else { continue }
          let rect = CGRect(x: CGFloat(x) * pixel, y: CGFloat(y) * pixel, width: pixel, height: pixel)
          context.fill(Path(rect), with: .color(empty ? Colors.text.opacity(shade) : colors[cell] ?? .clear))
        }
      }
    }
    .frame(width: empty ? 224 : 96, height: empty ? 224 : 96)
  }
}

struct TabActions {
  let select: (Int) -> Void
  let close: (Int) -> Void
  let add: () -> Void
  let newWindow: (String) -> Void
}

struct TabletTabs: View {
  let tabs: NoteTabs
  let actions: TabActions
  @Environment(\.supportsMultipleWindows) private var windows
  @State private var moreLeft = false
  @State private var moreRight = false

  var body: some View {
    HStack(spacing: Tokens.fib8) {
      GeometryReader { proxy in
        let width = max(184, (proxy.size.width - 4) / CGFloat(tabs.tabs.count))
        ScrollViewReader { reader in
          ScrollView(.horizontal) {
            HStack(spacing: 0) {
              ForEach(tabs.tabs.enumerated(), id: \.element.id) { index, tab in
                tabView(tab, index: index).frame(width: width).id(tab.id)
              }
            }
            .padding(.horizontal, Tokens.fib2)
          }
          .scrollEdgeEffectHidden(true, for: .vertical)
          .scrollIndicators(.hidden)
          .onScrollGeometryChange(for: [Bool].self) { geometry in
            [geometry.contentOffset.x > 1, geometry.visibleRect.maxX + 1 < geometry.contentSize.width]
          } action: { _, edges in
            moreLeft = edges[0]
            moreRight = edges[1]
          }
          .mask {
            HStack(spacing: 0) {
              if moreLeft { fade }
              Color.black
              if moreRight { fade.rotationEffect(.degrees(180)) }
            }
          }
          .onChange(of: tabs.current.id, initial: true) { _, id in reader.scrollTo(id) }
          .onChange(of: proxy.size.width) { reader.scrollTo(tabs.current.id) }
        }
        .background { Capsule().fill(Colors.surfaceControl).frame(height: Tokens.barIpad) }
      }.frame(height: Tokens.rowIos)
      Button(action: actions.add) {
        PixelIcon(.plus, size: Tokens.iconSm)
          .frame(width: Tokens.barIpad, height: Tokens.barIpad)
          .background(Colors.surfaceControl, in: Circle())
          .frame(width: Tokens.rowIos, height: Tokens.rowIos)
          .contentShape(Rectangle())
      }
      .buttonStyle(TouchStyle())
      .accessibilityLabel("New Tab")
    }.frame(height: Tokens.rowIos)
  }

  private var fade: some View {
    LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing)
      .frame(width: Tokens.fib21)
  }

  private func tabView(_ tab: NoteTabs.Tab, index: Int) -> some View {
    let active = index == tabs.selected
    let title = tab.document?.entry.displayTitle ?? "Empty Tab"
    return Button { actions.select(index) } label: {
      Text(title).textStyle(.uiSecondary).lineLimit(1).truncationMode(.middle)
        .padding(.horizontal, Tokens.fib34)
        .frame(maxWidth: .infinity, minHeight: Tokens.rowIos)
        .contentShape(Capsule())
    }
    .buttonStyle(TouchStyle())
    .foregroundStyle(active ? Colors.text : Colors.textMuted)
    .background {
      if active { Capsule().fill(Colors.surfaceBar).frame(height: Tokens.barIpad - 2 * Tokens.fib2) }
    }
    .accessibilityAddTraits(active ? .isSelected : [])
    .overlay(alignment: .leading) {
      if active {
        Button { actions.close(index) } label: {
          PixelIcon(.close, size: Tokens.iconSm).frame(width: Tokens.rowIos, height: Tokens.rowIos)
            .contentShape(Rectangle())
        }
        .accessibilityLabel("Close \(title)")
        .buttonStyle(.plain)
      }
    }
    .contextMenu {
      if windows, let path = tab.document?.entry.path {
        Button("Open in New Window") { actions.newWindow(path) }
      }
      Button("Close Tab") { actions.close(index) }
    }
  }
}
