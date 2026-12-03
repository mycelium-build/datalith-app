import SwiftUI
import UIKit

// The registry of Effect (architecture §2.5, §12.7): every effect the core asks of the iOS shell.
// A new effect fails this build until it is routed here.

/// The effects that present something: the view that hosts the app implements them natively.
@MainActor protocol EffectPresenter: AnyObject {
  func pickFolder()
  func pickThemeFile()
  func share(title: String, text: String, file: String?)
  func focusEditor(keyboard: Bool)
  /// A Safari view over the app.
  func openInApp(_ url: URL)
  /// The screens not moved to the core yet follow a rename, a move or a delete (`to` nil).
  func pathChanged(from: String, to: String?)
  /// Saves the document's text and answers `Action.documentFlushed`.
  func flushDocument()
}

@MainActor enum EffectRouter {
  static func perform(_ effect: Effect, presenter: EffectPresenter) {
    switch effect {
    case .pickFolder:
      presenter.pickFolder()
    case .pickThemeFile:
      presenter.pickThemeFile()
    case let .share(title, text, file):
      presenter.share(title: title, text: text, file: file)
    case let .copyText(text):
      UIPasteboard.general.string = text
    case let .openUrl(url, inApp):
      guard let url = URL(string: url) else { return }
      if inApp {
        presenter.openInApp(url)
      } else {
        UIApplication.shared.open(url)
      }
    case let .focusEditor(keyboard):
      presenter.focusEditor(keyboard: keyboard)
    case .dismissKeyboard:
      UIApplication.shared.sendAction(
        #selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    case let .announce(text):
      UIAccessibility.post(notification: .announcement, argument: text)
    case let .pathChanged(from, to):
      presenter.pathChanged(from: from, to: to)
    case .flushDocument:
      presenter.flushDocument()
    case .leaveApp:
      // iOS has no system Back (capability SystemBack, §12.6), so the core never asks to leave.
      return
    }
  }
}
