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
  private var started = false
  private let log = Logger(subsystem: "build.mycelium.datalith.native", category: "core")

  /// Where `prefs.json` lives: the App Group's, or for a parity walk run (debug builds) a fresh
  /// folder, so each walk step starts from no preferences whatever ran before.
  private static let dataDir: URL =
    ShellModel.walking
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
      if !ShellModel.walking { _ = try migratePrefs(dataDir: Self.dataDir.path, legacy: legacy()) }
    } catch {
      log.error("prefs migration: \(error.localizedDescription, privacy: .public)")
    }
    dispatch(.appStarted)
  }

  /// The note editor's widget while it is on screen: what it shows reaches its session before any
  /// action, see `dispatch`.
  weak var editor: EditorLink?

  /// Sends `action` to the core.
  ///
  /// The editor's widget reports what it shows first. It reports every change as it happens, but
  /// an action that saves, leaves or replaces the session (Read, ✓, Back, another note or link, a
  /// vault switch, Share, a pause) must never act on less than the text on screen: this is the
  /// one place every such action goes through.
  func dispatch(_ action: Action) {
    editor?.report()
    do {
      try app.dispatch(action: action)
    } catch {
      log.fault("core stopped: \(error.localizedDescription, privacy: .public)")
    }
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
  }
}

/// A late-bound reference for the sink, which exists before the store and the core it feeds.
private final class Box<Value: AnyObject>: @unchecked Sendable {
  weak var value: Value?
}
