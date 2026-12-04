import Foundation
import Observation

/// The core's state as SwiftUI reads it (architecture §5): one observed property per slice, so a
/// view that reads `sidebar` is not invalidated when `shell` changes.
///
/// Seeded with `App.snapshot()` before `AppStarted`, so every slice has a value from the first
/// frame. Updates arrive on the main queue in the order the core emitted them.
@MainActor @Observable final class CoreStore {
  var shell: ShellView
  var sidebar: SidebarView
  var document: DocumentView
  var bars: BarsView
  /// The keyboard bar: the only slice that changes while a note is typed.
  var keyboard: KeyboardBarView
  var search: SearchView
  var settings: SettingsView
  var theme: ThemeView
  var lifecycle: LifecycleView

  init(_ initial: Update) {
    // A snapshot fills every slice (App.snapshot).
    shell = initial.shell!
    sidebar = initial.sidebar!
    document = initial.document!
    bars = initial.bars!
    keyboard = initial.keyboard!
    search = initial.search!
    settings = initial.settings!
    theme = initial.theme!
    lifecycle = initial.lifecycle!
  }

  func apply(_ update: Update) {
    if let shell = update.shell { self.shell = shell }
    if let sidebar = update.sidebar { self.sidebar = sidebar }
    if let document = update.document { self.document = document }
    if let bars = update.bars { self.bars = bars }
    if let keyboard = update.keyboard { self.keyboard = keyboard }
    if let search = update.search { self.search = search }
    if let settings = update.settings { self.settings = settings }
    if let theme = update.theme { self.theme = theme }
    if let lifecycle = update.lifecycle { self.lifecycle = lifecycle }
  }
}

/// Where the core delivers state and effects, on its own thread: both hop to the main queue, FIFO,
/// so the order is kept (§5).
final class CoreSink: ShellSink, @unchecked Sendable {
  private let deliver: @Sendable (Update) -> Void
  private let route: @Sendable ([Effect]) -> Void

  init(deliver: @escaping @Sendable (Update) -> Void, route: @escaping @Sendable ([Effect]) -> Void) {
    self.deliver = deliver
    self.route = route
  }

  func update(update: Update) {
    let deliver = deliver
    DispatchQueue.main.async { deliver(update) }
  }

  func effects(effects: [Effect]) {
    let route = route
    DispatchQueue.main.async { route(effects) }
  }
}
