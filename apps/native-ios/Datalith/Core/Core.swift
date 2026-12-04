import Foundation
import OSLog
import UIKit

/// The process's one core (architecture §5): the `App`, its store and the platform services. The
/// effects it asks for go to the presenter the window sets, in order; they wait for it at launch.
@MainActor final class Core {
  static let shared = Core()

  let app: App
  let store: CoreStore
  let platform: IosPlatform

  /// Who performs the effects that present something: the app's window.
  weak var presenter: EffectPresenter? {
    didSet { flush() }
  }

  private var waiting: [Effect] = []
  /// The actions of legacy screens' toasts, by toast id, run when the toast's action is used.
  private var legacyActions: [UInt64: () -> Void] = [:]
  private var seenToasts: Set<UInt64> = []
  private var started = false
  private let log = Logger(subsystem: "build.mycelium.datalith.native", category: "core")

  /// Where `prefs.json` lives: the App Group's, or for a parity walk run (debug builds) a fresh
  /// folder, so each walk step starts from no preferences whatever ran before.
  private static let dataDir: URL =
    AppModel.walking
    ? FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    : SharedVaults.dataDirectory

  private init() {
    let dataDir = Self.dataDir
    let cacheDir = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("core", isDirectory: true)
    try? FileManager.default.createDirectory(at: dataDir, withIntermediateDirectories: true)
    try? FileManager.default.createDirectory(at: cacheDir, withIntermediateDirectories: true)
    platform = IosPlatform()
    let config = AppConfig(
      dataDir: dataDir.path, cacheDir: cacheDir.path, platform: .ios, layout: .compact,
      systemDark: UITraitCollection.current.userInterfaceStyle == .dark,
      locale: Locale.current.identifier(.bcp47))
    let core = Box<Core>()
    let sink = CoreSink(
      deliver: { update in MainActor.assumeIsolated { core.value?.deliver(update) } },
      route: { effects in MainActor.assumeIsolated { core.value?.perform(effects) } })
    do {
      app = try App(config: config, platform: platform, sink: sink)
    } catch {
      // The core's threads could not start: nothing in the app works without them.
      fatalError("core: \(error)")
    }
    store = CoreStore(app.snapshot())
    core.value = self
  }

  /// Hands the old preferences over once, then starts the core (`AppStarted`).
  func start(legacy: @autoclosure () -> LegacyPrefs) {
    guard !started else { return }
    started = true
    do {
      if !AppModel.walking { _ = try migratePrefs(dataDir: Self.dataDir.path, legacy: legacy()) }
    } catch {
      log.error("prefs migration: \(error.localizedDescription, privacy: .public)")
    }
    dispatch(.appStarted)
  }

  /// The note editor's widget while it is on screen: what it shows reaches its session before any
  /// action, see `dispatch`.
  weak var editor: EditorLink?

  /// Sends `action` to the core, and runs a legacy toast's own action when it is used.
  ///
  /// The editor's widget reports what it shows first. It reports every change as it happens, but
  /// an action that saves, leaves or replaces the session (Read, ✓, Back, another note or link, a
  /// vault switch, Share, a pause) must never act on less than the text on screen: this is the
  /// one place every such action goes through.
  func dispatch(_ action: Action) {
    editor?.report()
    if case .toastAction(let id) = action { legacyActions.removeValue(forKey: id)?() }
    do {
      try app.dispatch(action: action)
    } catch {
      log.fault("core stopped: \(error.localizedDescription, privacy: .public)")
    }
  }

  /// A toast of a screen not moved to the core yet (the legacy bridge, until X1): it joins the
  /// core's stack, which times and announces it. `run` is its action's code, labelled `label`.
  /// An action that acts on a vault names its `session` (`ShellView.vaultSession`): the core ends the
  /// toast when that vault goes, and `run` checks it again where it writes.
  func legacyToast(
    _ kind: ToastKind, _ text: String, label: String? = nil, session: UInt64? = nil,
    run: (() -> Void)? = nil
  ) {
    do {
      let id = try app.legacyToast(kind: kind, text: text, action: label, session: session)
      if label != nil, let run { legacyActions[id] = run }
    } catch {
      log.fault("core stopped: \(error.localizedDescription, privacy: .public)")
    }
  }

  /// The old namespace's vault over the session `generation` the shell shows, while it is open.
  func legacyVault(_ generation: UInt64) -> Vault? {
    app.legacyIosVault(generation: generation)
  }

  private func perform(_ effects: [Effect]) {
    waiting.append(contentsOf: effects)
    flush()
  }

  private func flush() {
    guard let presenter else { return }
    let effects = waiting
    waiting.removeAll()
    for effect in effects { EffectRouter.perform(effect, presenter: presenter) }
  }

  private func deliver(_ update: Update) {
    store.apply(update)
    if let shell = update.shell { toastsChanged(shell.toasts) }
    if let theme = update.theme {
      // The share extension draws its bar in the app's colours, even while the app is suspended.
      let background = theme.colors.background
      ShareBarTheme(light: background, dark: background,
                    preference: theme.followsSystem ? "system" : theme.dark ? "dark" : "light").publish()
    }
  }

  /// Drops the actions of legacy toasts that have shown and gone.
  private func toastsChanged(_ toasts: [Toast]) {
    let live = Set(toasts.map(\.id))
    seenToasts.formUnion(live)
    for id in seenToasts.subtracting(live) {
      seenToasts.remove(id)
      legacyActions.removeValue(forKey: id)
    }
  }
}

/// A late-bound reference for the sink, which exists before the store and the core it feeds.
private final class Box<Value: AnyObject>: @unchecked Sendable {
  weak var value: Value?
}
