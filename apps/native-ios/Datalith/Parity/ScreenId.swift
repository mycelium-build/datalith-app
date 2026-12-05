import SwiftUI

// The registry of ScreenId (architecture §12.7): how each screen arranges its content and the
// surfaces the core lists for it. A new screen fails this build until it is arranged here.

/// What a screen shows: the core's view of it.
enum ScreenContent {
  /// The sidebar; `opening` while the drawer shows it, `allowsTap` false while a pan moves it.
  case sidebar(SidebarView, opening: Bool, allowsTap: () -> Bool)
  case noVault(ShellRoute)
  /// The content of the file the core shows (`DocumentView`), with what the shell lends it.
  case document(DocumentView, DocumentFrame)
  /// The search panel; `allowsTap` false while a pan moves the content.
  case search(SearchView, allowsTap: () -> Bool)
  /// A page of Settings, from the core's `SettingsView`.
  case settings(SettingsPage)
}

struct ScreenHost: View {
  let screen: ScreenId
  let content: ScreenContent
  let dispatch: (Action) -> Void

  var body: some View {
    switch screen {
    case .sidebar:
      if case .sidebar(let view, let opening, let allowsTap) = content {
        Sidebar(view: view, opening: opening, allowsTap: allowsTap, dispatch: dispatch)
      }
    case .noVault:
      if case .noVault(.noVault(let title, let actions)) = content {
        NoVaultScreen(title: title, actions: actions, dispatch: dispatch)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .empty:
      if case .document(let view, _) = content, case .empty(let hint) = view.body {
        EmptyContent(hint: hint)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .noteReading:
      // The text view carries the screen's key itself.
      if case .document(let view, let frame) = content, case .noteReading(let reader) = view.body {
        NoteReader(view: view, reader: reader, frame: frame, dispatch: dispatch)
      }
    case .noteEditing:
      // The text view of this editing session; a new generation is a new text view.
      if case .document(let view, let frame) = content, case .noteEditing(let start) = view.body {
        NoteEditor(start: start, anchorY: frame.anchorY).id(start.generation)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .baseDefinition:
      // A Base's YAML in the same editor, on the core's session (S6).
      if case .document(let view, let frame) = content, case .baseDefinition(let start) = view.body {
        NoteEditor(start: start, anchorY: frame.anchorY).id(start.generation)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .baseTable, .baseList, .baseCards, .baseKanban, .baseGraph:
      if case .document(let view, let frame) = content, case .base(let base) = view.body {
        BaseScreen(view: view, base: base, frame: frame, dispatch: dispatch)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .image:
      // The image viewer is the old screen's until S9.
      if case .document(_, let frame) = content {
        frame.image()
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .todo:
      if case .document(let view, let frame) = content, case .todo(let todo) = view.body {
        TodoListView(view: view, todo: todo, frame: frame, dispatch: dispatch)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .search:
      if case .search(let view, let allowsTap) = content {
        SearchPanel(view: view, dispatch: dispatch, allowsTap: allowsTap)
          .accessibilityElement(children: .contain).accessibilityIdentifier(screen.key)
      }
    case .settingsRoot, .settingsTheme, .settingsFonts, .settingsLicences:
      // The page carries its screen's key itself.
      if case .settings(let page) = content { SettingsPageView(page: page, dispatch: dispatch) }
    }
  }
}

extension ScreenId {
  /// The screen's stable key from the catalog: its accessibility identifier.
  var key: String { Self.keys[self] ?? "" }

  private static let keys: [ScreenId: String] = Dictionary(
    uniqueKeysWithValues: catalog(locale: "en").screens.map { ($0.id, $0.key) })
}

/// The first run: the logo, the title and the one action, Open folder.
struct NoVaultScreen: View {
  let title: String
  let actions: SurfaceView
  let dispatch: (Action) -> Void

  var body: some View {
    VStack(spacing: 16) {
      Image(Logo.assetName).resizable().interpolation(.none).frame(width: 64, height: 64)
        .accessibilityHidden(true)
      Text(title).themeFont(.headings, .title2, size: 22).multilineTextAlignment(.center)
        .foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
      SurfaceHost(surface: actions, dispatch: dispatch)
        .padding(.vertical, 4)
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(Theme.border))
    }
    .padding(16).frame(maxWidth: 360)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Theme.canvas.ignoresSafeArea())
  }
}
