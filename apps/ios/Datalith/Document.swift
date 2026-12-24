import SwiftUI

struct Document: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Environment(\.usesVerticalBar) var vertical
  @Environment(\.horizontalSizeClass) private var sizeClass
  // Keep submitted lines in the recovery draft until the file contains them.
  @State private var submitted = ""
  private var draft: String { String(vault.taskText.dropFirst(submitted.count)) }
  @FocusState private var focused: Bool
  @State private var position = ScrollPosition(idType: UInt64.self)
  @State private var place = NotePosition()
  @State private var viewport = CGRect.zero
  @State private var readingRoom: CGFloat = 0
  @State private var searching = false
  @State private var confirming = false
  @State private var discardDraft = false
  @State private var exporting = false
  @State private var draftBytes = Data()
  @State private var options = TaskOptions()
  var isList: Bool { vault.current?.icon == "todo" }
  private var showsEditorToolbar: Bool {
    vault.editing && (!isList || (!vault.taskEditing && !vault.busy))
  }

  var body: some View {
    Group {
      if let title = vault.newTitle {
        NewTitle(initial: title) { if let file = vault.current { submitTitle(file) } }
      } else if !isList, let writer = vault.autosave {
        SourceEditor(
          document: writer, note: vault.current?.icon == "note",
          catalog: vault.catalog, path: vault.current?.path ?? ""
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
                .regularMaterial)
            }
          }
          .frame(maxWidth: Tokens.measure)
          .padding(.horizontal, Tokens.space4)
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
            Heading(AttributedString(file.title))
              .padding(.horizontal, Tokens.space6)
              .accessibilityAction(named: text(key: .openDrawer)) { vault.openDrawer() }
            if isList {
              Checklist(options: $options, position: $position)
                .disabled(vault.editing && !vault.taskEditing)
            } else if file.icon == "image" {
              VaultImage(file: file).id(vault.generation)
            } else {
              Reader(
                source: vault.source, place: place, position: $position,
                visible: !searching && !vault.drawer
              ).padding(.horizontal, Tokens.space6)
            }
          }.frame(maxWidth: Tokens.measure, alignment: .leading).padding(.vertical, Tokens.space6)
            .padding(.bottom, readingRoom)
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
        .onScrollGeometryChange(for: CGFloat.self) {
          $0.contentOffset.y + $0.contentInsets.top
        } action: { _, y in
          place.scrollY = y
        }
        .onPreferenceChange(BlockFrames.self) { frames in
          place.update(frames, viewport: viewport, scroll: &position)
        }
        .scrollEdgeEffectStyle(.hard, for: .vertical).scrollPosition($position, anchor: .top)
        .frame(
          maxWidth: .infinity
        )
        .onChange(of: vault.passage?.id) { if vault.passage != nil { options = TaskOptions() } }
        .onChange(of: options) { position.scrollTo(edge: .top) }
      } else {
        Text(text(key: vault.entries.isEmpty ? .emptyVault : .choose)).frame(
          maxWidth: .infinity, maxHeight: .infinity
        )
        .accessibilityAction(named: text(key: .openDrawer)) { vault.openDrawer() }
      }
    }
    .background(Color(rgba: colors.surfaceBar)).font(fonts.interface.font())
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
            .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent))
        }
      } else {
        if vault.current != nil {
          ToolbarItemGroup(placement: vertical ? .topBarLeading : .bottomBar) {
            travel(back: true)
            travel(back: false)
          }
        }
        if vertical { ToolbarSpacer(.flexible, placement: .bottomBar) }
        ToolbarItem(placement: .bottomBar) {
          Button {
            searching = true
          } label: {
            commandLabel(.search, "search")
          }
        }.visibilityPriority(.high)
        if isList {
          TaskMenus(options: $options)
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
            .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent))
          }.visibilityPriority(.high)
        }
      }
    }
    .toolbarVisibility(vault.composing && !vertical ? .automatic : .visible, for: .bottomBar)
    .preferDocumentActions()
    .tint(Color(rgba: colors.text))
    .disabled(vault.busy && vault.adding)
    .sheet(isPresented: $searching) { Search() }
    .safeAreaInset(edge: vault.cell == nil ? .bottom : .top) {
      if let cell = vault.cell {
        CellFeedback(cell: cell)
      } else if vault.current?.icon == "base", let edit = vault.baseUndo, !vault.composing {
        HStack {
          Text(text(key: .changeSaved))
          Spacer()
          Button(text(key: .undo)) { vault.undoBase(edit) }
          Button { vault.baseUndo = nil } label: { commandLabel(.close, "close") }
        }.padding(Tokens.space4).background(.regularMaterial)
      } else if isList, let deletion = vault.taskDeletion, !vault.composing {
        HStack {
          Text(text(key: .taskDeleted))
          Spacer()
          Button(text(key: .undo)) { vault.undoTask(deletion) }
          Button { vault.taskDeletion = nil } label: { commandLabel(.close, "close") }
        }.padding(Tokens.space4).background(.regularMaterial)
      } else if vault.adding {
        AddTaskField(value: Binding(get: { draft }, set: { vault.taskText = submitted + $0 }),
                     submit: appendTask)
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
    .onChange(of: sizeClass) {
      if vault.composing { focused = true }
    }
    .alert(
      text(key: .conflict),
      isPresented: Binding(get: { vault.conflict && !searching && !vault.taskEditing }, set: { vault.conflict = $0 })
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

  private var done: some View {
    Button {
      if vault.newTitle != nil, let file = vault.current {
        submitTitle(file)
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
    } label: {
      commandLabel(.done, "check")
    }
    .buttonStyle(.glassProminent).tint(Color(rgba: colors.accent))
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
    .disabled(recent.isEmpty)
    .menuOrder(.fixed)
    .accessibilityActions { actions }
  }

  private func submitTitle(_ file: Entry) {
    guard let value = vault.newTitle, !vault.busy else { return }
    if value == file.title || value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
      vault.newTitle = nil
      vault.beginEditing()
    } else {
      vault.perform(.rename(file, value.lowercased().hasSuffix(".md") ? value : value + ".md"))
    }
  }

  private func cancel() {
    if !draft.isEmpty { confirming = true } else { discard() }
  }

  private func discard() {
    vault.taskDraft = nil
    focused = false
  }

  private func appendTask() {
    let line = draft.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !line.isEmpty else { vault.taskText = submitted; return }
    submitted += line + "\n"
    vault.taskText = submitted
    if !vault.busy { saveSubmitted() }
  }

  private func saveSubmitted() {
    let input = submitted
    vault.save(retryAddition: true, failure: { submitted = "" }, {
      addTask(source: $0, input: input)
    }) {
      let line = UInt64(vault.source.components(separatedBy: "\n").count - 2)
      options = TaskOptions()
      vault.taskText = String(vault.taskText.dropFirst(input.count))
      submitted = String(submitted.dropFirst(input.count))
      Task { @MainActor in
        if !submitted.isEmpty && !vault.busy { saveSubmitted() }
        await Task.yield()
        position.scrollTo(id: line, anchor: .bottom)
      }
    }
  }
}

// A SwiftUI single-line TextField resigns on Return, even if focus is requested again.
private struct AddTaskField: UIViewRepresentable {
  @Binding var value: String
  let submit: () -> Void

  func makeCoordinator() -> Coordinator { Coordinator(self) }

  func makeUIView(context: Context) -> UITextField {
    let field = UITextField()
    field.placeholder = text(key: .addTask)
    field.inlinePredictionType = .no
    field.adjustsFontForContentSizeCategory = true
    field.font = .preferredFont(forTextStyle: .body)
    field.delegate = context.coordinator
    field.addTarget(context.coordinator, action: #selector(Coordinator.changed), for: .editingChanged)
    field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    return field
  }

  func updateUIView(_ field: UITextField, context: Context) {
    context.coordinator.parent = self
    if field.text != value { field.text = value }
  }

  final class Coordinator: NSObject, UITextFieldDelegate {
    var parent: AddTaskField
    init(_ parent: AddTaskField) { self.parent = parent }

    @objc func changed(_ field: UITextField) { parent.value = field.text ?? "" }

    func textFieldShouldReturn(_ field: UITextField) -> Bool {
      changed(field)
      parent.submit()
      field.text = parent.value
      return false
    }
  }
}

private struct NewTitle: View {
  @Environment(Vault.self) var vault
  @Environment(\.colors) var colors
  @FocusState private var focused: Bool
  @Environment(Typography.self) private var fonts
  @Environment(\.displayScale) private var scale
  @ScaledMetric(relativeTo: .body) private var bodyPoints: CGFloat = 17
  @State private var width: CGFloat = 0
  @State private var selection: TextSelection?
  let initial: String
  let submit: () -> Void

  var body: some View {
    TextField(
      text(key: .title), text: Binding(get: { vault.newTitle ?? "" }, set: { vault.newTitle = $0 }),
      selection: $selection
    )
    .font(
      Font(
        Heading.fittedFont(
          fonts, serif: fonts.serifTitle, scale: scale, bodyPoints: bodyPoints,
          chunks: Heading.words(AttributedString(initial)), width: width))
    )
    .onGeometryChange(for: CGFloat.self) {
      $0.size.width
    } action: {
      width = $0
    }
    .tint(Color(rgba: colors.accent)).focused($focused)
    .submitLabel(.next).onSubmit(submit)
    .padding(Tokens.space6).frame(
      maxWidth: Tokens.measure, maxHeight: .infinity, alignment: .topLeading
    )
    .task {
      focused = true
      await Task.yield()
      selection = TextSelection(range: initial.startIndex..<initial.endIndex)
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
  @Environment(Vault.self) private var vault
  @Bindable var cell: CellDraft

  var body: some View {
    VStack {
      if let error = cell.validation {
        Label { Text(error) } icon: { Pixel("triangle-alert") }
          .padding(Tokens.space2).frame(maxWidth: .infinity).background(.regularMaterial)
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
          .frame(maxWidth: .infinity, alignment: .leading).background(.regularMaterial)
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
      if views.graphOnly {
        message = text(key: .graphNotAvailable)
      } else if let info = request.info(), views.indices.contains(Int(info.selected)) {
        let view = views[Int(info.selected)]
        message = view.name + " · " + showingText(shown: UInt64(info.count), total: info.total)
      } else {
        message = request.issue()?.explanation
      }
    }
  }
}
