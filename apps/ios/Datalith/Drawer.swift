import SwiftUI

extension RecoveryCopy {
  var exportURL: URL { URL(filePath: backupPath) }
}

struct Drawer: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Binding var switching: Bool
  @Binding var settings: Bool
  @Environment(\.dynamicTypeSize) private var typeSize
  @Environment(\.verticalSizeClass) private var heightClass
  @State private var kind: TextKey = .newNote
  @State private var creating = false
  @State private var name = ""
  @State private var parent = ""
  @State private var renaming: Entry?
  @State private var moving: Entry?

  private func create(_ key: TextKey, at folder: String) {
    if key == .newNote {
      vault.perform(.create(key, folder, text(key: key)))
    } else {
      renaming = nil
      parent = folder
      kind = key
      name = ""
      creating = true
    }
  }

  @ViewBuilder private func actions(_ entry: Entry) -> some View {
    if !vault.readOnly && !vault.composing {
      let folder = entry.folder ? entry.path : entry.parent
      Button {
        create(.newNote, at: folder)
      } label: {
        commandLabel(.newNote, "note")
      }
      Button {
        create(.newFolder, at: folder)
      } label: {
        commandLabel(.newFolder, "folder-plus")
      }
      Divider()
      Button {
        renaming = entry
        name =
          entry.folder
          ? entry.title
          : ((entry.path as NSString).lastPathComponent as NSString).deletingPathExtension
        creating = true
      } label: {
        commandLabel(.rename, "pen")
      }
      Button {
        moving = entry
      } label: {
        commandLabel(.moveTo, "folder")
      }
      Button {
        vault.perform(.duplicate(entry))
      } label: {
        commandLabel(.duplicate, "copy")
      }
      Button {
        UIPasteboard.general.string = (vault.rootPath as NSString?)?.appendingPathComponent(
          entry.path)
      } label: {
        commandLabel(.copyPath, "link")
      }
      if let url = vault.shareURL(entry) {
        ShareLink(item: url) { commandLabel(.share, "share") }
      }
      Divider()
      Button(role: .destructive) {
        vault.perform(.delete(entry))
      } label: {
        commandLabel(.delete, "trash")
      }
    }
  }

  private func rows(_ parent: String) -> [Entry] {
    vault.entries.filter { $0.parent == parent }.flatMap { item in
      [item] + (vault.expanded.contains(item.path) ? rows(item.path) : [])
    }
  }

  var body: some View {
    let large = typeSize.isAccessibilitySize
    let stack = large && heightClass != .compact
    let footer = stack ? AnyLayout(VStackLayout(spacing: 0)) : AnyLayout(HStackLayout(spacing: 0))
    VStack(alignment: .leading, spacing: 0) {
      Heading(AttributedString(text(key: .files)), brand: true).padding(.vertical, Tokens.space6)
      @Bindable var vault = vault
      ScrollViewReader { proxy in
        ScrollView {
          LazyVStack(spacing: 0) {
            if vault.entries.isEmpty { Text(text(key: .emptyVault)).foregroundStyle(.secondary) }
            if !vault.recoveryCopies.isEmpty {
              DisclosureGroup(text(key: .recoveryCopies)) {
                ForEach(vault.recoveryCopies, id: \.backupPath) { copy in
                  ShareLink(item: copy.exportURL) {
                    HStack {
                      Text(copy.originalPath)
                      Spacer()
                      Pixel("share")
                    }.frame(minHeight: Tokens.rowIos)
                  }.accessibilityLabel(text(key: .share) + " " + copy.originalPath)
                }
              }
            }
            if vault.indexState == .error {
              Text(text(key: .unavailable))
            } else if !vault.skipped.isEmpty {
              DisclosureGroup(text(key: .unavailable)) {
                ForEach(vault.skipped, id: \.self) { Text($0) }
              }
            }
            ForEach(rows(""), id: \.path) { item in
              let open = vault.expanded.contains(item.path)
              let selected = item == vault.current
              Button {
                if item.folder {
                  if open {
                    vault.expanded.remove(item.path)
                  } else {
                    vault.expanded.insert(item.path)
                  }
                } else {
                  vault.select(item)
                }
              } label: {
                HStack(spacing: large ? Tokens.space1 : Tokens.space3) {
                  Pixel(open ? "folder-open" : item.icon)
                  Text(item.title)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.vertical, Tokens.space2)
                    .foregroundStyle(
                      Color(
                        rgba: selected
                          ? colors.textLink
                          : item.folder || item.canOpen ? colors.text : colors.textMuted))
                  if item.folder {
                    Pixel(open ? "chevron-down" : "chevron-right", Tokens.iconSm)
                  }
                }.padding(.leading, CGFloat(item.path.filter { $0 == "/" }.count) * Tokens.iconMd)
                  .padding(.horizontal, large ? Tokens.space1 : Tokens.space3).frame(
                    minHeight: Tokens.space12 + Tokens.space1
                  )
                  .background(selected ? Color(rgba: colors.selection) : .clear).contentShape(
                    Rectangle())
              }.contextMenu { actions(item) }.menuOrder(.fixed)
            }
          }.scrollTargetLayout()
        }.scrollPosition($vault.filesPosition)
          .onChange(of: vault.drawer, initial: true) {
            guard vault.drawer, let path = vault.current?.path, path != vault.lastDrawerFile else {
              return
            }
            vault.lastDrawerFile = path
            proxy.scrollTo(path)
          }
      }
      Divider()
      footer {
        Button {
          switching = true
        } label: {
          HStack {
            Pixel("folder")
            Text(vault.name).lineLimit(stack ? 2 : 1).multilineTextAlignment(.leading).truncationMode(.middle)
            Spacer()
            VStack {
              Pixel("chevron-up", Tokens.iconSm)
              Pixel("chevron-down", Tokens.iconSm)
            }
          }.frame(minHeight: Tokens.rowIos).contentShape(Rectangle())
        }
        HStack(spacing: 0) {
          if stack { Spacer() }
          if !vault.readOnly && !vault.editing {
            Menu {
              ForEach([TextKey.newNote, .newFolder, .newTasks, .newBase], id: \.self) { key in
                Button {
                  create(key, at: "")
                } label: {
                  Label {
                    Text(text(key: key))
                  } icon: {
                    Pixel(
                      key == .newFolder
                        ? "folder" : key == .newBase ? "base" : key == .newTasks ? "todo" : "note"
                    ).image
                  }
                }
              }
              if let newest = vault.undoOptions.first {
                Divider()
                Button {
                  vault.perform(.restore(newest.id))
                } label: {
                  Label {
                    Text(text(key: .undo) + " " + newest.path)
                  } icon: {
                    Pixel("undo").image
                  }
                }
                if vault.undoOptions.count > 1 || newest.obstacle != nil {
                  Menu(text(key: .undoOptions)) {
                    ForEach(vault.undoOptions, id: \.id) { item in
                      Button {
                        vault.perform(.restore(item.id))
                      } label: {
                        Text(item.path)
                        if let reason = item.obstacle { Text(reason) }
                      }
                    }
                  }.menuOrder(.fixed)
                }
              }
            } label: {
              Pixel("plus").frame(width: Tokens.rowIos, height: Tokens.rowIos)
            }
            .menuOrder(.fixed).accessibilityLabel(text(key: .create))
          }
          Button {
            vault.drawer = false
            settings = true
          } label: {
            Pixel("gear").frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(Rectangle())
          }
          .accessibilityLabel(text(key: .settings))
        }
      }.disabled(vault.editing).padding(.vertical, Tokens.space2)
    }.padding(.horizontal, large ? Tokens.space2 : Tokens.space4).background(Color(rgba: colors.surface).ignoresSafeArea())
      .font(fonts.interface.font()).buttonStyle(.plain)
      .sheet(item: $moving) { MoveSheet(entry: $0) }
      .alert(text(key: renaming == nil ? kind : .rename), isPresented: $creating) {
        TextField(text(key: .name), text: $name)
        Button(text(key: renaming == nil ? .create : .rename)) {
          if let renaming {
            vault.perform(.rename(renaming, name))
          } else {
            vault.perform(.create(kind, parent, name))
          }
        }.disabled(childName(kind: .newFolder, input: name) == nil)
        Button(text(key: .cancel), role: .cancel) {}
      }
  }
}

private final class DrawerFrame {
  var x: CGFloat?
}

private struct DrawerOffset: AnimatableModifier {
  var x: CGFloat
  let frame: DrawerFrame
  var animatableData: CGFloat {
    get { x }
    set {
      x = newValue
      frame.x = x
    }
  }
  func body(content: Content) -> some View {
    content.offset(x: x)
  }
}

struct FixedColumnFrame: PreferenceKey {
  static let defaultValue = CGRect.null
  static func reduce(value: inout CGRect, nextValue: () -> CGRect) {
    value = value.union(nextValue())
  }
}

struct SlidingDrawer: View {
  @State private var fixedColumn = CGRect.null
  static func opens(position: CGFloat, velocity: CGFloat, width: CGFloat) -> Bool {
    abs(velocity) >= 70 ? velocity > 0 : position > width / 2
  }

  @State private var displayed = DrawerFrame()
  @State private var origin: CGFloat?
  @State private var drag: CGFloat?

  @Environment(Vault.self) var vault
  @Environment(\.accessibilityReduceMotion) var reduceMotion
  @Binding var picking: Bool
  @Environment(\.horizontalSizeClass) private var sizeClass
  @AppStorage("showFiles") private var showFiles = true
  @State private var compactColumn = NavigationSplitViewColumn.detail
  @State private var settings = false
  @State private var switching = false
  @State private var importAfterDismiss = false
  private var compact: Bool { sizeClass == .compact }

  private var columns: Binding<NavigationSplitViewVisibility> {
    Binding(
      get: { !compact && showFiles ? .all : .detailOnly },
      set: { value in
        if !compact { showFiles = value != .detailOnly }
      })
  }

  var body: some View {
    GeometryReader { geo in
      let fold = geo.divider
      let sidebar = fold?.midX ?? min(geo.size.width * 0.36, Tokens.measure * 0.4)
      let width = min(geo.size.width * 0.86, Tokens.measure / 2)
      let start = vault.drawer ? width : 0
      let position = drag ?? start
      let fade = reduceMotion && drag == nil
      ZStack(alignment: .leading) {
        Group {
          if vault.name.isEmpty {
            VaultChooser(home: true) { picking = true }.frame(width: fold?.minX)
          } else {
            NavigationSplitView(
              columnVisibility: columns, preferredCompactColumn: $compactColumn
            ) {
              if !compact {
                Drawer(switching: $switching, settings: $settings)
                  .disabled(vault.cell != nil || vault.adding || vault.newTitle != nil || settings)
                  .navigationSplitViewColumnWidth(
                    min: fold?.midX ?? Tokens.measure / 3, ideal: sidebar,
                    max: fold?.midX ?? Tokens.measure / 2
                  )
              }
            } detail: {
              NavigationStack {
                Document().id(vault.current?.path)
                  .navigationBarBackButtonHidden(compact)
                  .navigationDestination(isPresented: $settings) { Settings() }
              }
              .padding(.leading, !showFiles ? fold?.maxX ?? 0 : 0)
              .navigationSplitViewColumnWidth(min: Tokens.measure / 2, ideal: Tokens.measure)
            }.navigationSplitViewStyle(.balanced)
          }
        }.accessibilityHidden(compact && vault.drawer)
        if compact {
          Color(rgba: palette(dark: false).text).opacity(0.35 * position / width).ignoresSafeArea()
            .onTapGesture { vault.drawer = false }.accessibilityHidden(true)
          Group {
            if vault.name.isEmpty {
              VaultChooser { picking = true }
            } else {
              Drawer(switching: $switching, settings: $settings)
            }
          }
          .frame(width: width)
          .modifier(DrawerOffset(x: fade ? 0 : position - width, frame: displayed))
          .opacity(fade && !vault.drawer ? 0 : 1)
          .allowsHitTesting(vault.drawer)
          .accessibilityElement(children: .contain)
          .accessibilityAddTraits(vault.drawer ? .isModal : [])
          .accessibilityHidden(!vault.drawer)
          .accessibilityAction(.escape) { vault.drawer = false }
        }
      }
      .animation(drag == nil ? .smooth(duration: 0.28) : nil, value: position)
      .onPreferenceChange(FixedColumnFrame.self) { fixedColumn = $0 }
      .gesture(
        DrawerPan(
          excluded: vault.drawer ? .null : fixedColumn,
          enabled: compact && (vault.drawer || vault.canOpenDrawer) && !settings,
          open: vault.drawer
        ) { distance, velocity in
          guard let distance else {
            drag = nil
            origin = nil
            return
          }
          if origin == nil {
            origin = reduceMotion ? start : (displayed.x.map { width + $0 } ?? start)
          }
          let next = min(width, max(0, (origin ?? start) + distance))
          guard let velocity else {
            drag = next
            return
          }
          origin = nil
          if Self.opens(position: next, velocity: velocity, width: width) {
            vault.openDrawer { drag = nil }
          } else {
            vault.drawer = false
            drag = nil
          }
        }
      )
      .onChange(of: geo.size) {
        origin = nil
        drag = nil
      }
      .onChange(of: vault.drawer) {
        if compact { UIAccessibility.post(notification: .screenChanged, argument: nil) }
      }
      .onChange(of: compactColumn) {
        if compact && compactColumn != .detail { compactColumn = .detail }
      }
      .onChange(of: compact) {
        origin = nil
        drag = nil
        displayed = DrawerFrame()
        compactColumn = .detail
        vault.drawer = false
      }
    }
    .disabled(vault.busy)
    .safeAreaInset(edge: .bottom) {
      if let title = vault.deleted, !vault.composing {
        HStack {
          Text(title + text(key: .deleted))
          Spacer()
          if let newest = vault.undoOptions.first {
            Button(text(key: .undo)) { vault.perform(.restore(newest.id)) }
          }
          Button {
            vault.deleted = nil
          } label: {
            commandLabel(.close, "close")
          }.labelStyle(.iconOnly)
        }.padding(Tokens.space4).background(.regularMaterial)
      }
    }
    .sheet(
      isPresented: $switching,
      onDismiss: {
        if importAfterDismiss {
          importAfterDismiss = false
          picking = true
        }
      }
    ) {
      NavigationStack {
        VaultChooser {
          importAfterDismiss = true
          switching = false
        }
        .navigationTitle(text(key: .vaults)).navigationBarTitleDisplayMode(.inline)
        .toolbar {
          ToolbarItem(placement: .cancellationAction) {
            Button {
              switching = false
            } label: {
              commandLabel(.close, "close")
            }
          }
          ToolbarItem(placement: .primaryAction) {
            Button {
              switching = false
              vault.close()
            } label: {
              commandLabel(.home, "layout-dashboard")
            }
          }
        }
      }.presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
    }
  }
}

struct DrawerDirection {
  let trailing: Bool

  func distance(_ translation: CGFloat) -> CGFloat { trailing ? -translation : translation }

  func isMovingLeft(open: Bool) -> Bool { open != trailing }

  func canStart(open: Bool, offset: CGFloat, left: CGFloat, right: CGFloat) -> Bool {
    isMovingLeft(open: open) ? offset >= right : offset <= left
  }
}

struct OutlinePanel: ViewModifier {
  @Environment(Vault.self) private var vault
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.colors) private var colors
  @Environment(\.horizontalSizeClass) private var sizeClass
  @AccessibilityFocusState private var focused: Bool
  @State private var displayed = DrawerFrame()
  @State private var origin: CGFloat?
  @State private var drag: CGFloat?
  let headings: [NoteHeading]
  let section: UInt32?
  @Binding var open: Bool
  @Binding var position: ScrollPosition

  func body(content: Content) -> some View {
    GeometryReader { geo in
      let width = min(geo.size.width * 0.86, Tokens.measure * 0.4)
      let fixed = !headings.isEmpty && sizeClass == .regular && geo.size.width >= Tokens.measure + width
      let start = open ? width : 0
      let distance = drag ?? start
      let fade = reduceMotion && drag == nil
      ZStack(alignment: .trailing) {
        content.padding(.trailing, fixed ? width : 0)
          .accessibilityHidden(!fixed && open)
        if !fixed {
          Color(rgba: colors.text).opacity(0.35 * distance / width).ignoresSafeArea()
            .onTapGesture { open = false }.accessibilityHidden(true)
        }
        if !headings.isEmpty {
          panel
          .frame(width: width)
          .background(Color(rgba: colors.surface).ignoresSafeArea())
          .overlay(alignment: .leading) { Divider() }
          .modifier(DrawerOffset(x: fade || fixed ? 0 : width - distance, frame: displayed))
          .opacity(!fixed && fade && !open ? 0 : 1)
          .allowsHitTesting(fixed || open)
          .accessibilityElement(children: .contain)
          .accessibilityHidden(!fixed && !open)
          .accessibilityAddTraits(!fixed && open ? .isModal : [])
          .accessibilityAction(.escape) { open = false }
        }
      }
      .animation(!fixed && drag == nil ? .smooth(duration: 0.28) : nil, value: distance)
      .gesture(
        DrawerPan(
          excluded: .null, enabled: !headings.isEmpty && !fixed && !vault.drawer && (open || vault.canOpenDrawer),
          open: open, trailing: true
        ) { delta, velocity in
          guard let delta else { drag = nil; origin = nil; return }
          if origin == nil {
            origin = reduceMotion ? start : (displayed.x.map { width - $0 } ?? start)
          }
          let next = min(width, max(0, (origin ?? start) + delta))
          if let velocity {
            open = SlidingDrawer.opens(position: next, velocity: velocity, width: width)
            drag = nil
            origin = nil
          } else {
            drag = next
          }
        })
      .onChange(of: geo.size) {
        drag = nil
        origin = nil
        displayed = DrawerFrame()
        open = false
      }
      .onChange(of: open) {
        if open {
          focused = true
          if fixed { open = false }
        } else if !fixed {
          UIAccessibility.post(notification: .screenChanged, argument: nil)
        }
      }
    }
  }

  private var panel: some View {
    VStack(alignment: .leading, spacing: 0) {
      Text(text(key: .outline)).bold().accessibilityAddTraits(.isHeader)
        .accessibilityFocused($focused)
        .padding(Tokens.space4)
      ScrollViewReader { reader in
        ScrollView {
          LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(headings.indices, id: \.self) { i in
              let heading = headings[i]
              let current = section == UInt32(i)
              Button {
                open = false
                position.scrollTo(id: UInt64(heading.position), anchor: .top)
              } label: {
                Text(heading.text).multilineTextAlignment(.leading).bold(current)
                  .padding(.leading, CGFloat(max(1, Int(heading.level)) - 1) * Tokens.space3)
                  .padding(.horizontal, Tokens.space4)
                  .frame(maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading)
                  .background(current ? Color(rgba: colors.selection) : .clear)
                  .contentShape(Rectangle())
              }.buttonStyle(.plain)
                .accessibilityAddTraits(current ? .isSelected : [])
                .id(i)
            }
          }
        }
        .onChange(of: open, initial: true) {
          if open, let section { reader.scrollTo(Int(section), anchor: .center) }
        }
      }
    }
  }
}

private struct DrawerPan: UIGestureRecognizerRepresentable {
  let excluded: CGRect
  let enabled: Bool
  let open: Bool
  var trailing = false
  let move: (CGFloat?, CGFloat?) -> Void

  func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

  func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
    let pan = UIPanGestureRecognizer()
    pan.maximumNumberOfTouches = 1
    pan.delegate = context.coordinator
    return pan
  }

  func updateUIGestureRecognizer(_ pan: UIPanGestureRecognizer, context: Context) {
    pan.isEnabled = enabled
    context.coordinator.direction = DrawerDirection(trailing: trailing)
    context.coordinator.open = open
    context.coordinator.excluded = excluded
  }

  func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
    let tracker = context.coordinator
    let distance = tracker.direction.distance(pan.location(in: nil).x - tracker.start)
    let time = ProcessInfo.processInfo.systemUptime
    if pan.state == .began { tracker.samples = [(tracker.began, 0)] }
    if pan.state == .changed || pan.state == .began {
      tracker.samples.removeAll { time - $0.time > 0.16 }
      tracker.samples.append((time, distance))
    }
    switch pan.state {
    case .began, .changed: move(distance, nil)
    case .ended:
      var velocity = tracker.direction.distance(pan.velocity(in: pan.view).x)
      if let first = tracker.samples.first, let last = tracker.samples.last {
        if time - last.time > 0.1 {
          velocity = 0
        } else if last.time - first.time > 0.06 {
          velocity = (last.x - first.x) / (last.time - first.time)
          if abs(last.x - first.x) >= 6, (last.x - first.x) * last.x < 0 {
            velocity = last.x > first.x ? max(velocity, 80) : min(velocity, -80)
          }
        }
      }
      move(distance, velocity)
    case .cancelled, .failed: move(nil, nil)
    default: break
    }
  }

  final class Coordinator: NSObject, UIGestureRecognizerDelegate {
    var direction = DrawerDirection(trailing: false)
    var open = false
    var excluded = CGRect.null
    private var allowedAtContact = false
    var began: TimeInterval = 0
    var start: CGFloat = 0
    var samples: [(time: TimeInterval, x: CGFloat)] = []

    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
      allowedAtContact = !excluded.contains(touch.location(in: nil)) && mayStart(at: touch.view)
      began = touch.timestamp
      start = touch.location(in: nil).x
      return true
    }

    func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
      guard let pan = gesture as? UIPanGestureRecognizer,
        ProcessInfo.processInfo.systemUptime - began < 0.4
      else { return false }
      let v = pan.velocity(in: pan.view)
      guard (direction.isMovingLeft(open: open) ? -v.x : v.x) > abs(v.y) * 1.2 else { return false }
      return allowedAtContact
    }

    private func mayStart(at origin: UIView?) -> Bool {
      var ancestor = origin
      while let view = ancestor {
        if view is UITextField { return false }
        if let text = view as? UITextView,
          text.markedTextRange != nil || text.selectedRange.length > 0
        {
          return false
        }
        if let scroll = view as? UIScrollView, scroll.isScrollEnabled {
          let left = -scroll.adjustedContentInset.left
          let right =
            scroll.contentSize.width - scroll.bounds.width + scroll.adjustedContentInset.right
          if !direction.canStart(open: open, offset: scroll.contentOffset.x, left: left, right: right) {
            return false
          }
        }
        ancestor = view.superview
      }
      return true
    }

    func gestureRecognizer(
      _ gesture: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool {
      other.view is UIScrollView
    }
  }
}

extension GeometryProxy {
  fileprivate var divider: CGRect? {
    if #available(iOS 27.1, *) {
      return reservedRegions(kind: .division).first { $0.frame.height > $0.frame.width }?.frame
    }
    return nil
  }
}
