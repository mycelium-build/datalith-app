import SwiftUI

struct VersionChoices: View {
  var writing = true
  let keepBoth: () -> Void
  let useOther: () -> Void
  var later: () -> Void = {}

  var body: some View {
    Button("Keep Both", action: keepBoth)
    Button("Use the Other Version", role: .destructive, action: useOther)
    Button(writing ? "Keep Writing" : "Not Now", role: .cancel, action: later)
  }
}

struct FileEditorBusy: PreferenceKey {
  static let defaultValue = false
  static func reduce(value: inout Bool, nextValue: () -> Bool) {
    value = value || nextValue()
  }
}

/// One observer for the selected file. Dismissing a conflict lasts until that file is reopened.
struct CloudVersions: View {
  let folder: OpenFolder
  let entry: Entry
  let navigation: ReaderNavigation
  @Binding var draft: NoteDraft?
  @Binding var saving: Bool
  let composingTask: Bool
  let available: Bool
  let refresh: (Bool) -> Void
  @Environment(\.scenePhase) private var phase
  @State private var conflict: CloudConflict?
  @State private var asking = false
  @State private var deferred = false
  @State private var failure: String?
  @State private var check = 0
  @State private var notice = VersionObserver.Event.versions
  @State private var choices = ConflictChoices<NSFileVersion>()

  private var active: Bool { available && phase == .active && !deferred }

  var body: some View {
    Color.clear.allowsHitTesting(false)
      .task(id: active) {
        if active { await observe() }
      }
      .onChange(of: composingTask) { if !composingTask { check += 1 } }
      .onChange(of: draft == nil) { check += 1 }
      .onChange(of: draft?.error) { if draft?.error == nil { check += 1 } }
      .task(id: active ? check : 0) {
        guard active, check > 0, !saving, failure == nil else { return }
        await inspect()
      }
      .alert("“\(entry.title)” changed elsewhere", isPresented: $asking, presenting: conflict) { pair in
        VersionChoices(writing: draft != nil, keepBoth: { choose(pair, keepBoth: true) },
          useOther: { choose(pair, keepBoth: false) }, later: { deferred = true })
      } message: { pair in
        Text(message(pair))
      }
      .alert("Couldn’t Save", isPresented: Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })) {
        Button("Try Again") {
          failure = nil
          check += 1
        }
        Button("Cancel", role: .cancel) { deferred = true }
      } message: { Text(failure ?? "") }
  }

  private func observe() async {
    let events = AsyncStream<VersionObserver.Event>.makeStream()
    do {
      let observer = try await Task.detached { [entry, folder] in
        try folder.provider.observe(entry.path, changes: events.continuation)
      }.value
      guard !Task.isCancelled else { return }
      NSFileCoordinator.addFilePresenter(observer)
      defer { NSFileCoordinator.removeFilePresenter(observer) }
      if check > 0 { notice = .change }
      check += 1
      for await event in events.stream {
        switch event {
        case .gain: notice = .gain
        case .change:
          if case .versions = notice { notice = .change }
        case .versions: notice = .versions
        case .lost(let version):
          notice = event
          choices.lost(version)
          if asking && conflict?.version == version { asking = false; conflict = nil }
        }
        check += 1
      }
    } catch { failure = error.localizedDescription }
  }

  private func inspect() async {
    do {
      let pending = try await notice.inspect(entry, in: folder, reader: navigation) {
        draft != nil || saving || !active
      }
      guard !Task.isCancelled, active, !saving else { return }
      notice = .versions
      let next = choices.next(in: pending, presenting: asking ? conflict : nil)
      if asking {
        if let next, conflict?.sameVersion(as: next) == true { return }
        asking = false
        conflict = nil
        if next != nil { check += 1 }
        return
      }
      guard !composingTask, let pair = next else { return }
      await present(pair)
    } catch {
      if !Task.isCancelled { failure = error.localizedDescription }
    }
  }

  private func present(_ pair: CloudConflict) async {
    if pair.current == pair.other {
      choose(pair, keepBoth: true)
      return
    }
    if let draft {
      guard await draft.settleForConflict(), !Task.isCancelled else { return }
      guard pair.matches(draft: draft.source) else {
        check += 1
        return
      }
    }
    conflict = pair
    asking = true
  }

  private func choose(_ pair: CloudConflict, keepBoth: Bool) {
    asking = false
    guard pair.current == pair.other || pair.matches(draft: draft?.source) else {
      check += 1
      return
    }
    saving = true
    Task {
      defer {
        saving = false
        check += 1
      }
      do {
        try await Task.detached { [folder, entry] in
          try folder.provider.resolve(pair, path: entry.path, keepBoth: keepBoth, vault: folder.vault)
        }.value
        choices.resolved(pair)
        if pair.current != pair.other {
          refresh(!keepBoth && pair.matches(draft: draft?.source))
        }
      } catch VaultError.Conflict {
        return
      } catch {
        failure = (error as? VaultError)?.message ?? error.localizedDescription
      }
    }
  }

  private func message(_ pair: CloudConflict) -> String {
    let question = draft == nil
      ? "Another device also changed this note. Which version do you want to keep?"
      : "Another device changed this note while you were writing. Which version do you want to keep?"
    let (here, other) = pair.passages
    let origin = CloudConflict.source(pair.version)
    return [question, [pair.currentSource, here].filter { !$0.isEmpty }.joined(separator: "\n"),
      [origin, other].filter { !$0.isEmpty }.joined(separator: "\n")].joined(separator: "\n\n")
  }
}

struct ConflictChoices<Version: Equatable> {
  typealias Pair = FileConflict<Version>
  private var settled: [Pair] = []

  mutating func resolved(_ pair: Pair) {
    if pair.modified != nil { settled.append(pair) }
  }

  mutating func lost(_ version: Version) {
    settled.removeAll { $0.version == version }
  }

  mutating func next(in pending: [Pair], presenting: Pair?) -> Pair? {
    // A successful resolution can precede both the loss notification and the updated list.
    settled.removeAll { previous in !pending.contains(where: previous.sameVersion) }
    let open = pending.filter { pair in !settled.contains(where: pair.sameVersion) }
    if let presenting, open.contains(where: presenting.sameVersion) { return presenting }
    return open.first
  }
}

extension VersionObserver.Event {
  @MainActor func inspect(_ entry: Entry, in folder: OpenFolder, reader: ReaderNavigation,
    editing: () -> Bool) async throws -> [CloudConflict] {
    let versions = try await pending {
      try await Task.detached { try folder.provider.conflicts(entry.path) }.value
    }
    guard case .change = self, versions.isEmpty, !editing() else { return versions }
    // A provider can notify the presenter before its coordinated read sees the new bytes.
    try await Task.sleep(for: .milliseconds(250))
    guard let previous = reader.document?.fileText, reader.document?.entry == entry else { return versions }
    let updated = try? await Task.detached { try OpenDocument(entry: entry, folder: folder) }.value
    if !Task.isCancelled, !editing(), let updated, reader.document?.entry == entry,
      reader.document?.fileText?.utf8.elementsEqual(previous.utf8) == true,
      let text = updated.fileText, !text.utf8.elementsEqual(previous.utf8) {
      reader.update(updated)
    }
    return versions
  }
}
