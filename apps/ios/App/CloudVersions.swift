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
  @Binding var draft: NoteDraft?
  @Binding var saving: Bool
  let available: Bool
  let refresh: (Bool) -> Void
  @Environment(\.scenePhase) private var phase
  @State private var conflict: CloudConflict?
  @State private var asking = false
  @State private var deferred = false
  @State private var failure: String?
  @State private var check = 0

  private var active: Bool { available && phase == .active && !deferred }

  var body: some View {
    Color.clear.allowsHitTesting(false)
      .task(id: active) {
        if active { await observe() }
      }
      .onChange(of: draft == nil) { check += 1 }
      .onChange(of: draft?.error) { if draft?.error == nil { check += 1 } }
      .task(id: active ? check : 0) {
        guard active, check > 0, !asking, !saving, failure == nil else { return }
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
    let events = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))
    do {
      let observer = try await Task.detached { [entry, folder] in
        try folder.provider.observe(entry.path, changes: events.continuation)
      }.value
      guard !Task.isCancelled else { return }
      NSFileCoordinator.addFilePresenter(observer)
      defer { NSFileCoordinator.removeFilePresenter(observer) }
      check += 1
      for await _ in events.stream { check += 1 }
    } catch { failure = error.localizedDescription }
  }

  private func inspect() async {
    do {
      let pair = try await Task.detached { [folder, entry] in
        try folder.provider.conflict(entry.path)
      }.value
      guard !Task.isCancelled, available, !deferred, let pair else { return }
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
    } catch {
      if !Task.isCancelled { failure = error.localizedDescription }
    }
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
