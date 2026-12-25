import SwiftUI

extension RecoveryCopy {
  var exportURL: URL { URL(filePath: backupPath) }
}

private struct FilePrompt {
  var kind: TextKey = .newNote
  var creating = false
  var name = ""
  var parent = ""
  var renaming: Entry?
  var moving: Entry?
}

private struct FileDialog: ViewModifier {
  @Environment(Vault.self) var vault
  @Binding var prompt: FilePrompt

  func body(content: Content) -> some View {
    content
      .sheet(item: $prompt.moving) { MoveSheet(entry: $0) }
      .alert(text(key: prompt.renaming == nil ? prompt.kind : .rename), isPresented: $prompt.creating) {
        TextField(text(key: .name), text: $prompt.name)
        Button(text(key: prompt.renaming == nil ? .create : .rename)) {
          if let renaming = prompt.renaming {
            vault.perform(.rename(renaming, prompt.name))
          } else {
            vault.perform(.create(prompt.kind, prompt.parent, prompt.name))
          }
        }.disabled(childName(kind: .newFolder, input: prompt.name) == nil)
        Button(text(key: .cancel), role: .cancel) {}
      }
  }
}

private struct FileCommands: View {
  @Environment(Vault.self) var vault
  let entry: Entry
  @Binding var prompt: FilePrompt

  var body: some View {
    let locked = vault.readOnly || vault.composing || vault.busy || vault.pendingCell != nil
    Group {
      Button {
        let name = entry.folder ? entry.title
          : ((entry.path as NSString).lastPathComponent as NSString).deletingPathExtension
        prompt = FilePrompt(creating: true, name: name, renaming: entry)
      } label: { commandLabel(.rename, "pen") }
      Button { prompt.moving = entry } label: { commandLabel(.moveTo, "folder") }
      Button { vault.perform(.duplicate(entry)) } label: { commandLabel(.duplicate, "copy") }
    }.disabled(locked)
    Button { UIPasteboard.general.string = entry.path } label: { commandLabel(.copyPath, "link") }
    if let link = vault.link(for: entry) {
      Button {
        UIPasteboard.general.string = link
        vault.copiedLink = UUID()
      } label: { commandLabel(.copyDatalithLink, "link") }
    }
    if let url = vault.shareURL(entry) {
      ShareLink(item: url) { commandLabel(.share, "share") }
    } else if entry == vault.current {
      ShareLink(item: vault.source) { commandLabel(.share, "share") }
    }
    Divider()
    Button {
      vault.perform(.delete(entry))
    } label: { DeleteLabel() }
      .disabled(locked)
  }
}

struct FileTitle: View {
  let file: Entry
  var singleLine = false
  var find: (() -> Void)?
  @State private var prompt = FilePrompt()

  var body: some View {
    Menu {
      if let find {
        Button(action: find) { commandLabel(.findInNote, "search") }
        Divider()
      }
      FileCommands(entry: file, prompt: $prompt)
    } label: {
      Heading(AttributedString(file.title), singleLine: singleLine)
        .underline(pattern: .dot, color: .secondary)
        .multilineTextAlignment(.leading)
    }
    .buttonStyle(.plain)
    .menuIndicator(.hidden)
    .menuOrder(.fixed)
    .accessibilityLabel(file.title)
    .accessibilityIdentifier("fileTitle")
    .modifier(FileDialog(prompt: $prompt))
  }
}

struct Drawer: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Binding var switching: Bool
  @Binding var settings: Bool
  @Environment(\.dynamicTypeSize) private var typeSize
  @Environment(\.verticalSizeClass) private var heightClass
  @State private var prompt = FilePrompt()

  private func create(_ key: TextKey, at folder: String) {
    if key == .newNote {
      vault.perform(.create(key, folder, text(key: key)))
    } else {
      prompt = FilePrompt(kind: key, creating: true, parent: folder)
    }
  }

  @ViewBuilder private func actions(_ entry: Entry) -> some View {
    if !vault.readOnly && !vault.composing {
      let folder = entry.folder ? entry.path : entry.parent
      Button { create(.newNote, at: folder) } label: { commandLabel(.newNote, "note") }
      Button { create(.newFolder, at: folder) } label: { commandLabel(.newFolder, "folder-plus") }
      Divider()
    }
    FileCommands(entry: entry, prompt: $prompt)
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
                    minHeight: Tokens.rowIos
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
          if !vault.editing {
            Menu {
              ForEach([TextKey.newFolder, .newTasks, .newBase], id: \.self) { key in
                Button {
                  create(key, at: "")
                } label: {
                  Label {
                    Text(text(key: key))
                  } icon: {
                    Pixel(
                      key == .newFolder
                        ? "folder" : key == .newBase ? "base" : "todo"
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
            } primaryAction: {
              create(.newNote, at: "")
            }
            .menuOrder(.fixed).accessibilityLabel(text(key: .create))
            .disabled(vault.readOnly)
            .opacity(vault.readOnly ? Tokens.opacityDisabled : 1)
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
      .modifier(FileDialog(prompt: $prompt))
  }
}

private final class DrawerFrame {
  var x: CGFloat?
}

private struct DrawerOffset: AnimatableModifier {
  var x: CGFloat
  let width: CGFloat
  let frame: DrawerFrame
  var animatableData: CGFloat {
    get { x }
    set {
      x = newValue
      frame.x = x
    }
  }
  func body(content: Content) -> some View {
    // Test the animated position so the last frame also clears the leading safe area.
    content.offset(x: x).opacity(x <= -width ? 0 : 1)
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
  static func canStart(open: Bool, offset: CGFloat, left: CGFloat, right: CGFloat) -> Bool {
    open ? offset >= right : offset <= left
  }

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
  @State private var searchSheet = false
  @Environment(\.colors) private var colors
  @State private var settings = false
  @State private var switching = false
  @State private var importAfterDismiss = false
  @Environment(\.colorScheme) private var scheme
  @State private var themes = false
  @State private var keyboardPrompt = FilePrompt()

  private var commands: WorkspaceCommands? {
    guard !vault.busy, !switching, !settings, !themes, !picking, !keyboardPrompt.creating,
      vault.cell == nil, vault.pendingCell == nil, vault.taskDraft == nil,
      vault.newTitle == nil, !vault.conflict, !vault.search.presented else { return nil }
    return WorkspaceCommands(vault: vault) { key in
      vault.drawer = false
      switch key {
      case .openFolder: picking = true
      case .vaults: switching = true
      case .settings: settings = true
      case .themes: themes = true
      case .toggleAppearance: vault.preferences.setAppearance(scheme == .dark ? .light : .dark)
      case .search: vault.search.presented = true
      case .newNote: vault.perform(.create(key, "", text(key: key)))
      case .newFolder, .newBase, .newTasks: keyboardPrompt = FilePrompt(kind: key, creating: true)
      case .rename:
        guard let file = vault.current else { return }
        let name = ((file.path as NSString).lastPathComponent as NSString).deletingPathExtension
        keyboardPrompt = FilePrompt(creating: true, name: name, renaming: file)
      default: break
      }
    }
  }
  private var compact: Bool { sizeClass == .compact }

  private var columns: Binding<NavigationSplitViewVisibility> {
    Binding(
      get: { !compact && (showFiles || vault.search.presented) ? .all : .detailOnly },
      set: { value in
        // The split view also reports detailOnly while changing displays.
        if !compact && !vault.search.presented { showFiles = value != .detailOnly }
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
                Group {
                  if vault.search.presented {
                    Search(inSheet: false).toolbar(removing: .sidebarToggle)
                  } else {
                    Drawer(switching: $switching, settings: $settings)
                  }
                }
                  .disabled(vault.busy || vault.cell != nil || vault.adding || vault.newTitle != nil || settings)
                  .navigationSplitViewColumnWidth(
                    min: fold?.midX ?? Tokens.measure / 3, ideal: sidebar,
                    max: fold?.midX ?? Tokens.measure / 2
                  )
              }
            } detail: {
              NavigationStack {
                Document(page: vault.page) { picking = true }.id(ObjectIdentifier(vault.page))
                  .navigationBarBackButtonHidden(compact)
                  .navigationDestination(isPresented: $settings) { Settings() }
                  .navigationDestination(isPresented: $themes) { ThemeGallery(dark: scheme == .dark) }
              }
              .padding(.leading, !showFiles && !vault.search.presented ? fold?.maxX ?? 0 : 0)
              .navigationSplitViewColumnWidth(min: Tokens.measure / 2, ideal: Tokens.measure)
            }.navigationSplitViewStyle(.balanced)
          }
        }.accessibilityHidden(compact && vault.drawer)
        if compact {
          Color(rgba: colors.text).opacity(0.35 * position / width).ignoresSafeArea()
            .onTapGesture { vault.drawer = false }.accessibilityHidden(true)
          Group {
            if vault.name.isEmpty {
              VaultChooser { picking = true }
            } else {
              Drawer(switching: $switching, settings: $settings)
            }
          }
          .frame(width: width)
          .modifier(DrawerOffset(x: fade ? 0 : position - width, width: width, frame: displayed))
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
        displayed = DrawerFrame()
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
    .focusedSceneValue(\.workspaceCommands, commands)
    .modifier(FileDialog(prompt: $keyboardPrompt))
    .onChange(of: compact && vault.search.presented, initial: true) { _, show in
      searchSheet = show
    }
    .onChange(of: searchSheet) {
      if compact && !searchSheet && vault.search.presented { vault.closeSearch() }
    }
    .sheet(isPresented: $searchSheet) { Search(inSheet: true) }
    .disabled(vault.busy && !vault.adding && vault.autosave?.renamingTo == nil)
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
        }.padding(Tokens.space4).background(Color(rgba: colors.surfaceBar))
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
        .themedSurface()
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

private struct DrawerPan: UIGestureRecognizerRepresentable {
  let excluded: CGRect
  let enabled: Bool
  let open: Bool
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
    context.coordinator.open = open
    context.coordinator.excluded = excluded
  }

  func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
    let tracker = context.coordinator
    let distance = pan.location(in: nil).x - tracker.start
    let time = ProcessInfo.processInfo.systemUptime
    if pan.state == .began { tracker.samples = [(tracker.began, 0)] }
    if pan.state == .changed || pan.state == .began {
      tracker.samples.removeAll { time - $0.time > 0.16 }
      tracker.samples.append((time, distance))
    }
    switch pan.state {
    case .began, .changed: move(distance, nil)
    case .ended:
      var velocity = pan.velocity(in: pan.view).x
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
      guard (open ? -v.x : v.x) > abs(v.y) * 1.2 else { return false }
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
          if !SlidingDrawer.canStart(open: open, offset: scroll.contentOffset.x, left: left, right: right) {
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
