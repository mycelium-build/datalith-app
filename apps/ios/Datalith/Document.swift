import SwiftUI

struct Document: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Environment(\.usesVerticalBar) var vertical
  @Environment(\.horizontalSizeClass) private var sizeClass
  @FocusState private var focused: Bool
  @State private var position = ScrollPosition(idType: UInt64.self)
  @State private var place = NotePosition()
  @State private var viewport = CGRect.zero
  @State private var readingRoom: CGFloat = 0
  private var searchSheet: Bool { vault.search.presented && sizeClass == .compact }
  @State private var refreshingBar = false
  @State private var finding = false
  @State private var confirming = false
  @State private var discardDraft = false
  @State private var exporting = false
  @State private var draftBytes = Data()
  @Bindable var page: PagePlace

  let pickFolder: (() -> Void)?

  init(page: PagePlace = PagePlace(), pickFolder: (() -> Void)? = nil) {
    self.pickFolder = pickFolder
    self.page = page
  }

  var isList: Bool { vault.current?.icon == "todo" }
  private var showsEditorToolbar: Bool {
    vault.editing && (!isList || (!vault.taskEditing && !vault.busy))
  }

  var body: some View {
    Group {
      if !isList, let writer = vault.autosave {
        SourceEditor(
          document: writer, note: vault.current?.icon == "note",
          catalog: vault.catalog, path: vault.current?.path ?? "", vault: vault
        ).id(ObjectIdentifier(writer))
          .safeAreaInset(edge: .bottom, spacing: 0) {
            if vault.current?.icon == "base" {
              DefinitionStatus(writer: writer)
            } else if !writer.suggestions.isEmpty {
              ScrollView {
                VStack(spacing: 0) {
                  ForEach(writer.suggestions, id: \.path) { item in
                    Button {
                      if let view = writer.editor,
                        let coordinator = view.delegate as? SourceEditor.Coordinator
                      {
                        coordinator.accept(item, in: view)
                      }
                    } label: {
                      VStack(alignment: .leading) {
                        Text(item.label)
                        if let detail = item.detail {
                          Text(detail).font(.caption).foregroundStyle(.secondary)
                        }
                      }.frame(maxWidth: .infinity, minHeight: Tokens.rowIos, alignment: .leading)
                        .contentShape(Rectangle())
                    }.buttonStyle(.plain)
                  }
                }
              }.frame(height: CGFloat(min(3, writer.suggestions.count)) * Tokens.rowIos).background(
                Color(rgba: colors.surfaceBar))
            }
          }
          .frame(maxWidth: Tokens.measure)
          .padding(.horizontal, Tokens.space4)
          .frame(maxWidth: .infinity, maxHeight: .infinity)
          .accessibilityAction(named: text(key: .openDrawer)) { vault.openDrawer() }
      } else if let file = vault.current, file.icon == "base" {
        BaseReader(file: file).id(Data(file.path.utf8))
      } else if let file = vault.current {
        ScrollView {
          VStack(alignment: .leading, spacing: Tokens.space3) {
            if vault.olderCopy {
              Text(text(key: .olderCopy)).font(.caption).foregroundStyle(.secondary)
                .padding(.horizontal, Tokens.space6)
            }
            FileTitle(file: file, find: file.icon == "note" ? { finding = true } : nil)
              .padding(.horizontal, Tokens.space6)
              .accessibilityAction(named: text(key: .openDrawer)) { vault.openDrawer() }
            if isList {
              Checklist(options: $page.options, collapsed: $page.collapsed, position: $position)
                .disabled(vault.editing && !vault.taskEditing)
            } else if file.icon == "image" {
              VaultImage(file: file).id(vault.generation)
            } else {
              Reader(
                source: vault.source, position: $position,
                visible: !searchSheet && !vault.drawer
              ).padding(.horizontal, Tokens.space6)
            }
          }.frame(maxWidth: Tokens.measure, alignment: .leading).padding(.vertical, Tokens.space6)
            .padding(.bottom, readingRoom)
            .coordinateSpace(name: "reading")
        }.onScrollGeometryChange(for: CGFloat.self) { geo in
          let height = geo.containerSize.height - geo.contentInsets.top - geo.contentInsets.bottom
          return geo.contentSize.height - readingRoom > height
            ? max(height * 0.45, Tokens.rowIos + Tokens.space6) : 0
        } action: { _, room in
          readingRoom = room
        }
        .onGeometryChange(for: CGRect.self) { proxy in
          proxy.frame(in: .global).inset(
            by: UIEdgeInsets(
              top: proxy.safeAreaInsets.top, left: 0, bottom: proxy.safeAreaInsets.bottom, right: 0)
          )
        } action: {
          viewport = $0
        }
        .onScrollGeometryChange(for: CGPoint.self) {
          CGPoint(x: $0.containerSize.width, y: $0.contentOffset.y + $0.contentInsets.top)
        } action: { before, after in
          place.scrollY = after.y
          // The first offset in a new container still belongs to the old layout.
          if before.x == after.x { place.remember(page, viewport: viewport) }
        }
        .onScrollPhaseChange { _, phase in
          if phase == .interacting { place.requestedY = nil }
        }
        .onPreferenceChange(BlockFrames.self) { frames in
          var transaction = Transaction()
          transaction.disablesAnimations = true
          transaction.scrollContentOffsetAdjustmentBehavior = .disabled
          withTransaction(transaction) {
            place.layout(frames, page: page, tasks: isList, viewport: viewport, scroll: &position)
          }
        }
        .scrollEdgeEffectStyle(.hard, for: .vertical).scrollPosition($position, anchor: .top)
        .frame(
          maxWidth: .infinity
        )
        .modifier(NoteFind(presented: $finding, position: $position))
        .onChange(of: vault.passage?.id) { if vault.passage != nil { page.options = TaskOptions() } }
        .onChange(of: page.options) { position.scrollTo(edge: .top) }
      } else {
        VStack(spacing: Tokens.space4) {
          if let path = Bundle.main.path(forResource: "datalith", ofType: "png"),
            let logo = UIImage(contentsOfFile: path)
          {
            Image(uiImage: logo).resizable().interpolation(.none)
              .frame(width: Tokens.space12, height: Tokens.space12)
              .accessibilityHidden(true)
          }
          if vault.readOnly {
            Text(text(key: .personalVault)).multilineTextAlignment(.center)
            if let pickFolder {
              Button(text(key: .openFolder), action: pickFolder)
                .tint(Color(rgba: colors.accent)).buttonStyle(.bordered)
            }
          } else {
            Text(text(key: .startWriting)).font(fonts.interface.font(27, bold: true))
          }
        }
        .padding(Tokens.space6)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityAction(named: text(key: .openDrawer)) { vault.openDrawer() }
      }
    }
    .focusedSceneValue(\.documentCommand, KeyboardAction(perform: performCommand))
    .themedSurface().font(fonts.interface.font())
    .navigationTitle(showsEditorToolbar && vault.newTitle == nil ? vault.current?.title ?? "" : "")
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      if let cell = vault.cell {
        if vertical, #available(iOS 27.1, *) {
          ToolbarItem(placement: .topBarLeading) { cancelCell(cell) }
            .axisBehavior(.verticalPreferred).visibilityPriority(.high)
          ToolbarItem(placement: .topBarTrailing) { saveCell(cell) }
            .axisBehavior(.verticalPreferred).visibilityPriority(.high)
        } else {
          if !cell.focused {
            ToolbarItem(placement: .cancellationAction) { cancelCell(cell) }
            ToolbarItem(placement: .confirmationAction) { saveCell(cell) }
          }
          ToolbarItemGroup(placement: .keyboard) {
            cancelCell(cell)
            Spacer()
            Text(cell.label)
            Spacer()
            saveCell(cell)
          }
        }
      } else if showsEditorToolbar {
        if vertical, #available(iOS 27.1, *) {
          ToolbarItem(placement: .topBarTrailing) {
            done
          }.axisBehavior(.verticalPreferred).visibilityPriority(.high)
        } else {
          if vault.newTitle == nil && !vault.history.isEmpty {
            ToolbarItem(placement: .topBarLeading) { travel(back: true) }
          }
          ToolbarItem(placement: .confirmationAction) { done }
        }
      } else if vault.adding {
        ToolbarItem(placement: .cancellationAction) {
          Button(action: cancel) { commandLabel(.cancel, "close") }
        }
        if vertical { ToolbarSpacer(.flexible, placement: .bottomBar) }
        ToolbarItem(placement: vertical ? .bottomBar : .confirmationAction) {
          Button(action: appendTask) { commandLabel(.add, "plus") }
            .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent)).foregroundStyle(Color(rgba: colors.textOnAccent))
        }
      } else if !finding && !refreshingBar {
        if vault.current != nil {
          ToolbarItemGroup(placement: vertical ? .topBarLeading : .bottomBar) {
            travel(back: true)
            travel(back: false)
          }
        }
        if vertical { ToolbarSpacer(.flexible, placement: .bottomBar) }
        ToolbarItem(placement: .bottomBar) {
          Button {
            if vault.search.presented { vault.closeSearch() } else { vault.search.presented = true }
          } label: {
            commandLabel(.search, "search")
          }
        }.visibilityPriority(.high)
        if isList {
          TaskMenus(options: $page.options)
        } else if vault.current != nil {
          ToolbarItem(placement: .bottomBar) { share }
        }
        if let file = vault.current, file.icon != "image", !vault.readOnly || file.icon == "base" {
          ToolbarSpacer(vertical ? .fixed : .flexible, placement: .bottomBar)
          ToolbarItem(placement: .bottomBar) {
            Button {
              if isList {
                vault.prepareEditor {
                  vault.taskDraft = TaskDraft()
                  focused = true
                }
              } else {
                vault.beginEditing(near: place.visible)
              }
            } label: {
              commandLabel(isList ? .add : .edit, isList ? "plus" : "pen")
            }
            .disabled(vault.readOnly)
            .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent)).foregroundStyle(Color(rgba: colors.textOnAccent))
          }.visibilityPriority(.high)
        }
      }
    }
    .toolbarVisibility(vault.composing && !vertical ? .automatic : .visible, for: .bottomBar)
    .preferDocumentActions()
    .tint(Color(rgba: colors.text))
    .disabled(vault.busy && vault.adding)
    .safeAreaInset(edge: vault.cell == nil ? .bottom : .top) {
      if let cell = vault.cell {
        CellFeedback(cell: cell)
      } else if vault.autosave?.isNewNote == true, let error = vault.error {
        HStack {
          Text(error)
          Spacer()
          Button { vault.error = nil } label: { commandLabel(.close, "close") }
        }.padding(Tokens.space4).background(Color(rgba: colors.surfaceBar))
      } else if vault.current?.icon == "base", let edit = vault.baseUndo, !vault.composing {
        HStack {
          Text(text(key: .changeSaved))
          Spacer()
          Button(text(key: .undo)) { vault.undoBase(edit) }
          Button { vault.baseUndo = nil } label: { commandLabel(.close, "close") }
        }.padding(Tokens.space4).background(Color(rgba: colors.surfaceBar))
      } else if isList, let deletion = vault.taskDeletion, !vault.composing {
        HStack {
          Text(text(key: .taskDeleted))
          Spacer()
          Button(text(key: .undo)) { vault.undoTask(deletion) }
          Button { vault.taskDeletion = nil } label: { commandLabel(.close, "close") }
        }.padding(Tokens.space4).background(Color(rgba: colors.surfaceBar))
      } else if vault.adding {
        @Bindable var vault = vault
        AddTaskField(value: $vault.taskText, submit: appendTask)
          .fixedSize(horizontal: false, vertical: true)
          .focused($focused)
          .onAppear { focused = true }
          .tint(Color(rgba: colors.accent))
          .padding(Tokens.space3)
          .overlay(
            Rectangle().strokeBorder(
              Color(rgba: focused ? colors.accent : colors.textMuted), lineWidth: Tokens.focusWidth
            ).allowsHitTesting(false)
          )
          .padding(Tokens.space4).background(Color(rgba: colors.surfaceBar))
      }
    }
    .onChange(of: vault.editing) { if vault.editing { finding = false } }
    .onChange(of: sizeClass) {
      if vault.composing { focused = true }
      // A split view can move the detail to another display without moving its toolbar.
      // Republish only the reading actions, keeping the document and its focus intact.
      if !vault.composing {
        refreshingBar = true
        DispatchQueue.main.async { refreshingBar = false }
      }
    }
    .alert(
      text(key: vault.autosave?.failure == .Conflict ? .conflict : .saveFailed),
      isPresented: Binding(
        get: {
          vault.conflict && vault.linkRequest == nil && !searchSheet && !vault.taskEditing && !vault.lostAccess
            && vault.relocationPaths.isEmpty && vault.conflictCopies.isEmpty
            && (vault.error == nil || vault.autosave?.isNewNote == true)
        },
        set: { vault.conflict = $0 })
    ) {
      Button(text(key: .keepCopy)) { vault.resolveConflict(keep: true) }
      Button(text(key: .reload), role: .destructive) { vault.resolveConflict(keep: false) }
      Button(text(key: .keepEditing), role: .cancel) {}
    }
    .alert(
      text(key: .copyFailed),
      isPresented: Binding(get: { vault.copyFailed }, set: { vault.copyFailed = $0 })
    ) {
      Button(text(key: .exportDraft)) {
        guard let writer = vault.autosave else { return }
        draftBytes = Data(writer.value.utf8)
        exporting = true
      }
      Button(text(key: .discard), role: .destructive) {
        guard let writer = vault.autosave else { return }
        draftBytes = Data(writer.value.utf8)
        discardDraft = true
      }
      Button(text(key: .keepEditing), role: .cancel) {}
    }
    .fileExporter(
      isPresented: $exporting, item: draftBytes,
      defaultFilename: vault.current.map { ($0.path as NSString).lastPathComponent }
    ) { result in
      switch result {
      case .success: vault.finishConflict(matching: draftBytes)
      case .failure: vault.copyFailed = true
      }
    }
    .alert(text(key: .discardChanges), isPresented: $discardDraft) {
      Button(text(key: .keepEditing), role: .cancel) {}
      Button(text(key: .discard), role: .destructive) {
        vault.finishConflict(matching: draftBytes)
      }
    }
    .alert(text(key: .discardChanges), isPresented: $confirming) {
      Button(text(key: .keepEditing), role: .cancel) { focused = true }
      Button(text(key: .discard), role: .destructive, action: discard)
    }
  }

  private func cancelCell(_ cell: CellDraft) -> some View {
    Button {
      if cell.changed { cell.discarding = true } else { vault.cancelCell() }
    } label: { commandLabel(.cancel, "close") }
  }

  private func saveCell(_ cell: CellDraft) -> some View {
    Button { vault.saveCell() } label: { commandLabel(.done, "check") }
      .tint(Color(rgba: colors.accent)).disabled(cell.validation != nil)
  }

  private func performCommand(_ key: TextKey) {
    switch key {
    case .edit:
      if vault.editing { finish() } else { vault.beginEditing(near: place.visible) }
    case .addTask:
      vault.prepareEditor {
        vault.taskDraft = TaskDraft()
        focused = true
      }
    case .findInNote where isList: page.options.search.toggle()
    case .findInNote where !vault.editing: finding = true
    default:
      if let view = vault.autosave?.editor, let coordinator = view.delegate as? SourceEditor.Coordinator {
        coordinator.perform(key, in: view)
      }
    }
  }

  private func finish() {
    if vault.newTitle != nil {
      vault.submitTitle()
    } else {
      if vault.current?.icon == "note", let view = vault.autosave?.editor,
        let coordinator = view.delegate as? SourceEditor.Coordinator
      {
        place.returning = coordinator.readingAnchor(view)
        place.scrollY = 0
        position = ScrollPosition(idType: UInt64.self)
      }
      vault.finishEditing()
    }
  }

  private var done: some View {
    Button(action: finish) {
      commandLabel(.done, "check")
    }
    .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent)).foregroundStyle(Color(rgba: colors.textOnAccent))
    .disabled(vault.busy)
  }

  @ViewBuilder private var share: some View {
    if let file = vault.current, let url = vault.shareURL(file) {
      ShareLink(item: url) { commandLabel(.share, "share") }
    } else {
      ShareLink(item: vault.source) { commandLabel(.share, "share") }
    }
  }

  private func travel(back: Bool) -> some View {
    let stack = back ? vault.history : vault.forward
    let recent = Array(stack.suffix(10).reversed())
    let sign = back ? -1 : 1
    let actions = ForEach(Array(recent.enumerated()), id: \.offset) { index, item in
      Button {
        vault.select(item, travel: sign * (index + 1))
      } label: {
        Label {
          Text(
            recent.contains { $0.title == item.title && $0.path != item.path }
              ? item.path : item.title)
        } icon: {
          Pixel(item.icon).image
        }
      }
    }
    return Menu {
      actions
    } label: {
      commandLabel(back ? .back : .forward, back ? "arrow-left" : "arrow-right")
    } primaryAction: {
      if let item = recent.first { vault.select(item, travel: sign) }
    }
    .disabled(vault.busy || recent.isEmpty)
    .menuOrder(.fixed)
    .accessibilityActions { actions }
  }

  private func cancel() {
    if vault.taskDraft?.hasInput == true { confirming = true } else { discard() }
  }

  private func discard() {
    vault.taskDraft = nil
    focused = false
  }

  private func appendTask() {
    vault.taskDraft?.submit()
    vault.saveSubmitted {
      let line = UInt64(vault.source.components(separatedBy: "\n").count - 2)
      page.options = TaskOptions()
      Task { @MainActor in
        await Task.yield()
        position.scrollTo(id: line, anchor: .bottom)
      }
    }
  }
}

// A SwiftUI single-line TextField resigns on Return, even if focus is requested again.
private struct AddTaskField: UIViewRepresentable {
  @Environment(\.colors) private var colors
  @Binding var value: String
  let submit: () -> Void

  func makeCoordinator() -> Coordinator { Coordinator(self) }

  func makeUIView(context: Context) -> UITextField {
    let field = UITextField()
    field.placeholder = text(key: .addTask)
    field.adjustsFontForContentSizeCategory = true
    field.font = .preferredFont(forTextStyle: .body)
    field.delegate = context.coordinator
    field.addTarget(context.coordinator, action: #selector(Coordinator.changed), for: .editingChanged)
    field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    return field
  }

  func updateUIView(_ field: UITextField, context: Context) {
    field.textColor = UIColor(Color(rgba: colors.text))
    field.tintColor = UIColor(Color(rgba: colors.accent))
    context.coordinator.parent = self
    if field.text != value, !field.showsPrediction(in: field.text ?? "", over: value) {
      field.text = value
    }
  }

  final class Coordinator: NSObject, UITextFieldDelegate {
    var parent: AddTaskField
    init(_ parent: AddTaskField) { self.parent = parent }

    @objc func changed(_ field: UITextField) {
      let text = field.text ?? ""
      if !field.showsPrediction(in: text, over: parent.value) { parent.value = text }
    }

    func textFieldShouldReturn(_ field: UITextField) -> Bool {
      changed(field)
      parent.submit()
      field.text = parent.value
      return false
    }
  }
}

private struct VaultImage: View {
  @Environment(Vault.self) private var vault
  let file: Entry
  @State private var bitmap: UIImage?
  @State private var failed = false

  var body: some View {
    Group {
      if let bitmap {
        Image(uiImage: bitmap).resizable().scaledToFit().accessibilityLabel(file.title)
      } else if failed || vault.indexState == .error {
        Text(text(key: .imageUnavailable))
      } else {
        ProgressView()
      }
    }.frame(maxWidth: .infinity)
      .task(id: vault.catalog.map(ObjectIdentifier.init)) {
        guard let catalog = vault.catalog else { return }
        let image = await NoteImage.load(.local(path: file.path), catalog: catalog)
        guard !Task.isCancelled else { return }
        bitmap = image
        failed = image == nil
      }
  }
}

private struct CellFeedback: View {
  @Environment(\.colors) private var colors
  @Environment(Vault.self) private var vault
  @Bindable var cell: CellDraft

  var body: some View {
    VStack {
      if let error = cell.validation {
        Label { Text(error) } icon: { Pixel("triangle-alert") }
          .padding(Tokens.space2).frame(maxWidth: .infinity).background(Color(rgba: colors.surfaceBar))
      }
    }
    .alert(text(key: .conflict), isPresented: $cell.conflict) {
      Button(text(key: .keepCopy)) { vault.keepCellCopy(open: true) }
      Button(text(key: .reload)) { vault.keepCellCopy(open: false) }
      Button(text(key: .keepEditing), role: .cancel) {}
    }
    .alert(text(key: .discardChanges), isPresented: $cell.discarding) {
      Button(text(key: .discard), role: .destructive) { vault.cancelCell() }
      Button(text(key: .keepEditing), role: .cancel) {}
    }
  }
}

private struct DefinitionStatus: View {
  @Environment(\.colors) private var colors
  let writer: Autosave
  @Environment(Vault.self) private var vault
  @State private var message: String?

  var body: some View {
    let draft = writer.value
    let input = NoteRequest(path: vault.current?.path ?? "", source: draft,
                            index: vault.catalog, generation: vault.generation)
    VStack(alignment: .leading) {
      if let message {
        Text(message).font(.caption).lineLimit(3).padding(Tokens.space2)
          .frame(maxWidth: .infinity, alignment: .leading).background(Color(rgba: colors.surfaceBar))
      }
    }
    .task(id: input) {
      try? await Task.sleep(for: .milliseconds(180))
      guard !Task.isCancelled else { return }
      let issue = await Task.detached { validateBase(source: draft) }.value
      guard !Task.isCancelled else { return }
      if let issue {
        message = issue.explanation
        return
      }
      guard let index = input.index else { message = text(key: .noCatalog); return }
      guard let request = await index.readableBase(source: draft, selectedName: nil) else { return }
      defer { request.cancel() }
      let views = request.views()
      if let info = request.info(), views.indices.contains(Int(info.selected)) {
        let view = views[Int(info.selected)]
        message = view.name + " · " + showingText(shown: UInt64(info.count), total: info.total)
      } else {
        message = request.issue()?.explanation
      }
    }
  }
}

private struct BasePosition: ViewModifier {
  let page: PagePlace
  let view: String?
  let column: Int?
  let position: Binding<ScrollPosition>?
  @State private var local = ScrollPosition()
  @State private var restored = false

  func body(content: Content) -> some View {
    let scroll = position ?? $local
    content.scrollPosition(scroll)
      .onScrollGeometryChange(for: CGPoint.self) { geometry in
        CGPoint(x: geometry.contentOffset.x + geometry.contentInsets.leading,
                y: geometry.contentOffset.y + geometry.contentInsets.top)
      } action: { _, point in
        if !restored {
          restored = true
          if let saved = page.baseOffsets[view]?[column], saved != point {
            scroll.wrappedValue.scrollTo(point: saved)
            return
          }
        }
        page.baseOffsets[view, default: [:]][column] = point
      }
  }
}

extension View {
  func rememberPosition(_ page: PagePlace, view: String?, column: Int? = nil,
                        position: Binding<ScrollPosition>? = nil) -> some View {
    modifier(BasePosition(page: page, view: view, column: column, position: position))
  }
}
